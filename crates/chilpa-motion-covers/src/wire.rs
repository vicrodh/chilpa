//! What the program that decodes a video and the application say to each
//! other over a socket. A picture never crosses it: it stays in the card's
//! memory, and what is sent is a descriptor of it and how it is laid out.
//! One byte comes back for each picture that was drawn.
use crate::MAX_VIDEO_EDGE;
use rustix::net::{recvmsg, sendmsg, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer, SendAncillaryMessage, SendFlags};
use std::io::{Error, ErrorKind, IoSlice, IoSliceMut, Result};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, AsRawFd, BorrowedFd, OwnedFd};

const MARK: u32 = u32::from_le_bytes(*b"CFM1");
const LONG: usize = 44;

/// Where a picture is and how to read it: a plane of light, and one of
/// color at half the size, in one piece of memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    /// The part that is seen.
    pub width: u32,
    pub height: u32,
    /// How the card arranged the memory.
    pub modifier: u64,
    pub offsets: [u32; 2],
    pub pitches: [u32; 2],
    /// Colors as high definition codes them, not as older video does.
    pub modern: bool,
    /// Every value is used, not those between 16 and 235.
    pub full: bool,
}

/// A picture of a video, in the memory of the card.
#[derive(Debug)]
pub struct Picture {
    pub layout: Layout,
    pub memory: OwnedFd,
}

/// As the window takes it.
impl Picture {
    /// The descriptor, which stays this picture's.
    pub fn memory(&self) -> i32 {
        self.memory.as_raw_fd()
    }
    /// The size, the two halves of the modifier with the high one first, the
    /// offsets and the pitches.
    pub fn shape(&self) -> [i32; 8] {
        let of = &self.layout;
        [of.width, of.height, (of.modifier >> 32) as u32, of.modifier as u32, of.offsets[0], of.offsets[1], of.pitches[0], of.pitches[1]]
            .map(|word| word as i32)
    }
    pub fn modern(&self) -> bool {
        self.layout.modern
    }
    pub fn full(&self) -> bool {
        self.layout.full
    }
}

impl Layout {
    fn bytes(&self) -> [u8; LONG] {
        let words = [MARK, self.width, self.height, self.modifier as u32, (self.modifier >> 32) as u32, self.offsets[0], self.offsets[1],
            self.pitches[0], self.pitches[1], self.modern.into(), self.full.into()];
        let mut out = [0; LONG];
        for (to, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(words) {
            *to = word.to_le_bytes();
        }
        out
    }

    /// `None` unless it is of a picture that can be, whole, in `length` bytes.
    fn read(bytes: &[u8; LONG], length: u64) -> Option<Self> {
        let four = |at: usize| u32::from_le_bytes(bytes.as_chunks::<4>().0[at]);
        let layout = Self {
            width: four(1),
            height: four(2),
            modifier: u64::from(four(3)) | u64::from(four(4)) << 32,
            offsets: [four(5), four(6)],
            pitches: [four(7), four(8)],
            modern: four(9) != 0,
            full: four(10) != 0,
        };
        let seen = |edge: u32| (2..=MAX_VIDEO_EDGE).contains(&edge);
        let wide = layout.width.next_multiple_of(2);
        let fits = |plane: usize, lines: u32| {
            layout.pitches[plane] >= wide && u64::from(layout.offsets[plane]) + u64::from(layout.pitches[plane]) * u64::from(lines) <= length
        };
        (four(0) == MARK && seen(layout.width) && seen(layout.height) && fits(0, layout.height) && fits(1, layout.height.div_ceil(2))).then_some(layout)
    }
}

/// Hands over a picture. An error means that nobody listens any more.
pub fn send(to: impl AsFd, layout: &Layout, memory: BorrowedFd) -> Result<()> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut beside = SendAncillaryBuffer::new(&mut space);
    let memory = [memory];
    beside.push(SendAncillaryMessage::ScmRights(&memory));
    match sendmsg(to, &[IoSlice::new(&layout.bytes())], &mut beside, SendFlags::NOSIGNAL)? {
        LONG => Ok(()),
        _ => Err(Error::from(ErrorKind::WriteZero)),
    }
}

/// Waits for the next picture; `None` when there are no more, or when what
/// came is not one.
pub fn receive(from: impl AsFd) -> Option<Picture> {
    let mut bytes = [0u8; LONG];
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut beside = RecvAncillaryBuffer::new(&mut space);
    let came = loop {
        match recvmsg(&from, &mut [IoSliceMut::new(&mut bytes)], &mut beside, RecvFlags::CMSG_CLOEXEC) {
            Err(rustix::io::Errno::INTR) => {}
            came => break came.ok()?,
        }
    };
    let memory = beside.drain().find_map(|message| match message {
        RecvAncillaryMessage::ScmRights(mut all) => all.next(),
        _ => None,
    })?;
    if came.bytes != LONG {
        return None;
    }
    let length = rustix::fs::seek(&memory, rustix::fs::SeekFrom::End(0)).ok()?;
    Some(Picture { layout: Layout::read(&bytes, length)?, memory })
}
