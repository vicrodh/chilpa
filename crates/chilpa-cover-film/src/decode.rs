//! The decoder, and the loop that hands over what it gives.
use crate::{Pace, Step};
use chilpa_motion_covers::tape::Tape;
use chilpa_motion_covers::wire::{send, Layout};
use cros_codecs::codec::h264::parser::{Nalu, Parser};
use cros_codecs::bitstream_utils::NalIterator;
use cros_codecs::decoder::stateless::h264::H264;
use cros_codecs::decoder::stateless::{DecodeError, DynStatelessVideoDecoder, StatelessDecoder, StatelessVideoDecoder};
use cros_codecs::decoder::{BlockingMode, DecodedHandle, DecoderEvent};
use cros_codecs::video_frame::{ReadMapping, VideoFrame, WriteMapping};
use cros_codecs::{Fourcc, Resolution};
use libva::{Display, Surface, UsageHint};
use rustix::event::{poll, PollFd, PollFlags};
use std::collections::VecDeque;
use std::fs::File;
use std::io::Read;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::UnixStream;
use std::rc::Rc;
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

/// Tries for one unit before giving the video up.
const TRIES: usize = 64;
/// Turns in which a video may show nothing. A decoder may keep the pictures
/// of a very short one until it meets them again.
const BLANK_TURNS: u64 = 3;
/// `VA_RT_FORMAT_YUV420`: eight bits, one tint for every four lights.
const SAMPLED: u32 = 1;

/// Memory the driver gives for one picture. Each has its own, and the last
/// one to let go of it frees it: the application may keep what it draws.
#[derive(Debug)]
struct Memory {
    coded: Resolution,
    seen: Resolution,
    given: OnceLock<(Layout, OwnedFd)>,
}

impl VideoFrame for Memory {
    type MemDescriptor = ();
    type NativeHandle = Surface<()>;

    fn fourcc(&self) -> Fourcc {
        Fourcc::from(b"NV12")
    }
    fn resolution(&self) -> Resolution {
        self.seen
    }
    // It is never read here: only the card touches it.
    fn get_plane_size(&self) -> Vec<usize> {
        Vec::new()
    }
    fn get_plane_pitch(&self) -> Vec<usize> {
        Vec::new()
    }
    fn map<'a>(&'a self) -> Result<Box<dyn ReadMapping<'a> + 'a>, String> {
        Err("not readable".into())
    }
    fn map_mut<'a>(&'a mut self) -> Result<Box<dyn WriteMapping<'a> + 'a>, String> {
        Err("not writable".into())
    }

    fn to_native_handle(&self, display: &Rc<Display>) -> Result<Surface<()>, String> {
        let hint = Some(UsageHint::USAGE_HINT_DECODER | UsageHint::USAGE_HINT_EXPORT);
        let (width, height) = (self.coded.width, self.coded.height);
        let made = display.create_surfaces(SAMPLED, Some(u32::from_le_bytes(*b"NV12")), width, height, hint, vec![()]);
        let surface = made.map_err(|error| error.to_string())?.pop().ok_or("no surface")?;
        let mut out = surface.export_prime().map_err(|error| error.to_string())?;
        let ([layer], 1) = (out.layers.as_slice(), out.objects.len()) else { return Err("more than one piece of memory".into()) };
        if layer.num_planes != 2 {
            return Err("not two planes".into());
        }
        let (offsets, pitches) = ([layer.offset[0], layer.offset[1]], [layer.pitch[0], layer.pitch[1]]);
        let memory = out.objects.remove(0);
        // Which colors they are is known by who sends it.
        let layout =
            Layout { width: self.seen.width, height: self.seen.height, modifier: memory.drm_format_modifier, offsets, pitches, modern: true, full: false };
        let _ = self.given.set((layout, memory.fd));
        Ok(surface)
    }
}

type Decoder = DynStatelessVideoDecoder<Memory>;

struct Playing {
    line: UnixStream,
    began: Instant,
    pace: Pace,
    modern: Option<bool>,
    full: bool,
    size: Option<(Resolution, Resolution)>,
    /// Decoded, and in the order they are shown.
    ready: VecDeque<(u64, Arc<Memory>)>,
    /// The application drew the last one and waits for another.
    asked: bool,
    shown: bool,
}

pub fn play() -> Option<()> {
    let node = std::env::args_os().nth(1)?;
    let video = File::from(std::io::stdin().as_fd().try_clone_to_owned().ok()?);
    let line = UnixStream::from(std::io::stdout().as_fd().try_clone_to_owned().ok()?);
    // A driver that prints would be writing to the application.
    rustix::stdio::dup2_stdout(File::options().write(true).open("/dev/null").ok()?).ok()?;
    let length = video.metadata().ok()?.len();
    let mut tape = Tape::open(video, length)?;
    let display = Display::open_drm_display(node).ok()?;
    let mut decoder: Decoder = StatelessDecoder::<H264, _>::new_vaapi(display, BlockingMode::Blocking).ok()?.into_trait_object();
    let (modern, full) = colors(tape.setup());
    let mut playing =
        Playing { line, began: Instant::now(), pace: Pace::default(), modern, full, size: None, ready: VecDeque::new(), asked: true, shown: false };
    let mut unit = Vec::new();
    for turn in 0u64.. {
        for one in 0..tape.len() {
            if !tape.read(one, &mut unit) {
                return None;
            }
            playing.decode(&mut decoder, turn * tape.lasts() + tape.shown(one), &unit)?;
            playing.hand_over(1)?;
        }
        if !playing.shown && turn + 1 >= BLANK_TURNS {
            return None;
        }
    }
    Some(())
}

/// Which colors the video says it has: whether as high definition codes them,
/// when it says, and whether every value is used.
fn colors(setup: &[u8]) -> (Option<bool>, bool) {
    let mut parser = Parser::default();
    for unit in NalIterator::<Nalu>::new(setup) {
        let Ok(unit) = Nalu::next(&mut std::io::Cursor::new(&unit)) else { continue };
        let Ok(described) = parser.parse_sps(&unit) else { continue };
        let said = &described.vui_parameters;
        if !described.vui_parameters_present_flag || !said.video_signal_type_present_flag {
            return (None, false);
        }
        let modern = match said.matrix_coefficients {
            1 if said.colour_description_present_flag => Some(true),
            4..=7 if said.colour_description_present_flag => Some(false),
            _ => None,
        };
        return (modern, said.video_full_range_flag);
    }
    (None, false)
}

impl Playing {
    fn decode(&mut self, decoder: &mut Decoder, due: u64, unit: &[u8]) -> Option<()> {
        let (mut left, mut tries) = (unit, 0);
        // Zeros after the last unit are filling, and no unit of their own.
        while left.iter().any(|byte| *byte != 0) {
            let size = self.size;
            let mut memory = || size.map(|(coded, seen)| Memory { coded, seen, given: OnceLock::new() });
            match decoder.decode(due, left, &mut memory) {
                Ok(0) => return None,
                Ok(read) => left = left.get(read..)?,
                Err(DecodeError::CheckEvents | DecodeError::NotEnoughOutputBuffers(_)) if tries < TRIES => tries += 1,
                Err(_) => return None,
            }
            self.collect(decoder)?;
        }
        Some(())
    }

    fn collect(&mut self, decoder: &mut Decoder) -> Option<()> {
        while let Some(event) = decoder.next_event() {
            match event {
                DecoderEvent::FormatChanged => {
                    let about = decoder.stream_info()?;
                    self.size = Some((about.coded_resolution, about.display_resolution));
                }
                DecoderEvent::FrameReady(picture) => {
                    picture.sync().ok()?;
                    self.ready.push_back((picture.timestamp(), picture.video_frame()));
                }
            }
        }
        Some(())
    }

    /// Waits until a picture is due; `None` as soon as nobody listens.
    fn wait(&self, long: Duration) -> Option<()> {
        let until = Instant::now() + long;
        loop {
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Some(());
            }
            // Asked for nothing, it still says that the other end is gone.
            let mut line = [PollFd::new(&self.line, PollFlags::empty())];
            match poll(&mut line, Some(&left.try_into().ok()?)) {
                Ok(0) | Err(rustix::io::Errno::INTR) => {}
                _ => return None,
            }
        }
    }

    /// Hands over what is ready but the last `but`: how long one lasts is
    /// known from the one after it.
    fn hand_over(&mut self, but: usize) -> Option<()> {
        while self.ready.len() > but {
            let (due, picture) = self.ready.pop_front()?;
            let lasts = self.ready.front().map_or(0, |(next, _)| next.saturating_sub(due));
            // It waits here for as long as the window does not draw.
            if !self.asked {
                self.line.read_exact(&mut [0]).ok()?;
                self.asked = true;
            }
            let now = self.began.elapsed().as_micros() as u64;
            let Step::Show(wait) = self.pace.step(now, due, lasts) else { continue };
            self.wait(Duration::from_micros(wait))?;
            let (layout, memory) = picture.given.get()?;
            let modern = self.modern.unwrap_or(layout.height >= 720);
            send(&self.line, &Layout { modern, full: self.full, ..*layout }, memory.as_fd()).ok()?;
            (self.asked, self.shown) = (false, true);
        }
        Some(())
    }
}
