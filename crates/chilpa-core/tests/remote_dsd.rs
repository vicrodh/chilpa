//! A DSD track on a server plays as the same file on disk does, byte for
//! byte: DoP, native and converted to PCM.
//!
//! The server here is a socket on this machine that answers `Range` and
//! types every file `audio/x-dsd`, as a media server on the LAN does,
//! refusing a range past the end of a file as it does too, and the opener
//! names no extension: the file's own first bytes say which container it
//! is. Nothing leaves the machine.

use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::{DeviceCaps, Policy};
use chilpa_audio::sink::{AudioSink, SinkError};
use chilpa_core::queue_playback::{play_queue_told, Controls, DsdMode, SharedQueue};
use chilpa_core::remote::{Described, Located, RemoteOpener};
use chilpa_dsd::{Container, DsdInfo, DsdSource};
use chilpa_models::{RemoteEntry, SourceId};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const RATE: u32 = 2_822_400;

/// A byte for each place of a track, so that a part of it lost, repeated or
/// moved does not compare equal to the track.
fn pattern(place: usize) -> u8 {
    ((place * 7 + 3) % 251) as u8
}

/// A two channel DSF of `samples` one-bit samples, in blocks of 4096.
fn dsf(samples: u64) -> Vec<u8> {
    let block = 4096u32;
    let per_channel = ((samples / 8) as usize).div_ceil(block as usize) * block as usize;
    let data_len = per_channel * 2;
    let data_chunk = 12 + data_len as u64;
    let mut out = Vec::new();
    out.extend_from_slice(b"DSD ");
    out.extend_from_slice(&28u64.to_le_bytes());
    out.extend_from_slice(&(28 + 52 + data_chunk).to_le_bytes());
    out.extend_from_slice(&0u64.to_le_bytes());
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&52u64.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    out.extend_from_slice(&samples.to_le_bytes());
    out.extend_from_slice(&block.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_chunk.to_le_bytes());
    out.extend((0..data_len).map(pattern));
    out
}

/// A DSDIFF chunk: id, big-endian size, payload, and the pad byte an odd
/// size takes.
fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = id.to_vec();
    out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A two channel DSDIFF with `bytes` bytes of each channel.
fn dff(bytes: usize) -> Vec<u8> {
    let mut prop = b"SND ".to_vec();
    prop.extend(chunk(b"FS  ", &RATE.to_be_bytes()));
    let mut channels = 2u16.to_be_bytes().to_vec();
    channels.extend_from_slice(b"SLFTSRGT");
    prop.extend(chunk(b"CHNL", &channels));
    prop.extend(chunk(b"CMPR", b"DSD \x0enot compressed"));
    let samples: Vec<u8> = (0..bytes * 2).map(pattern).collect();
    let mut form = b"DSD ".to_vec();
    form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
    form.extend(chunk(b"PROP", &prop));
    form.extend(chunk(b"DSD ", &samples));
    chunk(b"FRM8", &form)
}

/// Serves each file at `/audio/<name>`, by `Range`, typed `audio/x-dsd`.
fn serve(files: HashMap<String, Vec<u8>>) -> String {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://127.0.0.1:{}/audio/", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for peer in listener.incoming() {
            let Ok(mut peer) = peer else { break };
            let mut reader = BufReader::new(peer.try_clone().unwrap());
            let (mut name, mut range) = (String::new(), None);
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(path) = line.strip_prefix("GET /audio/") {
                    name = path.split(' ').next().unwrap().to_string();
                }
                if let Some(v) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    let (a, b) = v.trim().split_once('-').unwrap();
                    range = Some((a.parse::<usize>().unwrap(), b.parse::<usize>().ok()));
                }
            }
            let file = &files[&name];
            // A range that runs past the end is refused, not cut short, as
            // a media server on the LAN does.
            if range.is_some_and(|(_, b)| b.is_some_and(|b| b >= file.len())) {
                let _ = peer.write_all(b"HTTP/1.1 416 Requested Range Not Satisfiable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                continue;
            }
            let (a, b) = range.map_or((0, file.len() - 1), |(a, b)| (a, b.unwrap_or(file.len() - 1)));
            let mut reply = format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Type: audio/x-dsd\r\nContent-Range: bytes {a}-{b}/{}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                file.len(),
                b + 1 - a
            )
            .into_bytes();
            reply.extend_from_slice(&file[a..=b]);
            let _ = peer.write_all(&reply);
        }
    });
    base
}

struct Lab(String);

/// Each track's end as its source hears it: name, frames, rate and why.
static REPORTS: Mutex<Vec<(String, u64, u32, String)>> = Mutex::new(Vec::new());

struct Recorded(String);

impl chilpa_core::playback_events::Observer for Recorded {
    fn update(&self, frames: u64, rate: u32, _: &'static str, ended: Option<&'static str>) {
        if let Some(reason) = ended {
            REPORTS.lock().unwrap().push((self.0.clone(), frames, rate, reason.into()));
        }
    }
}

impl RemoteOpener for Lab {
    fn locate(&self, entry: &RemoteEntry) -> Result<Located, String> {
        Ok(Located {
            normalization: None,
            playback: Some(Arc::new(Recorded(entry.external_id.clone()))),
            media: chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url: format!("{}{}", self.0, entry.external_id), headers: Vec::new() }),
            extension: None, mime: None,
            server: "Lab".into(),
        })
    }
    fn describe(&self, entry: &RemoteEntry) -> Described {
        Described { tags: chilpa_tags::Tags { title: Some(entry.external_id.clone()), ..Default::default() }, ..Default::default() }
    }
}

struct Capture(StreamFormat, Arc<Mutex<Vec<u8>>>);

impl AudioSink for Capture {
    fn format(&self) -> StreamFormat {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) -> Result<usize, SinkError> {
        self.1.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len() / self.0.frame_bytes())
    }
    fn close(&mut self) -> Result<(), SinkError> {
        Ok(())
    }
}

/// Everything a device given `format` at `rate` receives of `track`, and
/// what the track said of itself as it started.
fn render(track: PathBuf, mode: DsdMode, format: SampleFormat, rate: u32) -> (Vec<u8>, Option<DsdInfo>) {
    let controls = Controls::new();
    controls.dsd_mode.set(mode);
    controls.direct_dsd.set(true);
    let caps = DeviceCaps { sample_rates: vec![rate], formats: vec![format], channels: vec![2], probed: true };
    let kept = Arc::new(Mutex::new(Vec::new()));
    let (mut told, mut passed) = (None, Vec::new());
    play_queue_told(
        &SharedQueue::new(vec![track.clone()]),
        &caps,
        Policy::AllowAnything,
        &controls,
        |opened| Ok(Capture(opened, kept.clone())),
        &mut |_, _, _, about| told = about.dsd.clone(),
        &mut |_, _| {},
        &mut |_, _, why, _| passed.push(why.to_string()),
    )
    .unwrap();
    assert!(passed.is_empty(), "{track:?} {mode:?}: {passed:?}");
    let bytes = kept.lock().unwrap().clone();
    (bytes, told)
}

#[test]
fn a_server_s_dsd_track_reaches_the_device_as_the_file_does() {
    // The third is named as a file would be: it is still a server's. The
    // fourth is longer than the first window, and its last one would run
    // past the end if it were not cut to it.
    let tracks = [
        ("one.dsd", "dsf", dsf(u64::from(RATE) / 10 + 4000)),
        ("two.dsd", "dff", dff(35_001)),
        ("three.dsf", "dsf", dsf(u64::from(RATE) / 10)),
        ("four.dsd", "dsf", dsf(u64::from(RATE) * 3 / 4)),
    ];
    let base = serve(tracks.iter().map(|(name, _, bytes)| (name.to_string(), bytes.clone())).collect());
    chilpa_core::remote::install(Arc::new(Lab(base)));
    for (name, extension, bytes) in &tracks {
        let file = std::env::temp_dir().join(format!("chilpa-remote-dsd-{}-{name}.{extension}", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let entry = PathBuf::from(RemoteEntry::new(SourceId::new("example-server", "one"), *name).to_entry());
        for (mode, format, rate) in [
            (DsdMode::Dop, SampleFormat::S24In32, 176_400),
            (DsdMode::Native, SampleFormat::DsdU32Be, 88_200),
            (DsdMode::Pcm, SampleFormat::S24In32, 88_200),
        ] {
            let (remote, said) = render(entry.clone(), mode, format, rate);
            let heard: Vec<_> = REPORTS.lock().unwrap().drain(..).filter(|report| report.0 == *name).collect();
            let (local, expected) = render(file.clone(), mode, format, rate);
            assert_eq!(
                heard,
                [(name.to_string(), (local.len() / 8) as u64, rate, "finished".to_string())],
                "{name} {mode:?}: its source hears it played whole, once"
            );
            assert!(!local.is_empty(), "{name} {mode:?}");
            assert!(remote == local, "{name} {mode:?}: {} bytes from the server, {} from the file", remote.len(), local.len());
            assert_eq!(said, expected, "{name} {mode:?}: it says what DSD it is, as the file does");
            assert_eq!(said.as_ref().map(|info| info.dsd_rate_hz), Some(RATE), "{name} {mode:?}");
        }
        std::fs::remove_file(file).unwrap();
    }
}

/// Every block of a DSD track, from where the reader stands to its end.
fn rest(reader: &mut dyn DsdSource) -> Vec<Vec<Vec<u8>>> {
    std::iter::from_fn(|| reader.next_block().unwrap()).collect()
}

#[test]
fn a_server_s_dsd_track_reads_and_seeks_across_windows_as_the_file_does() {
    let tracks = [("long.dsd", dsf(u64::from(RATE) * 5 / 2)), ("long-dff.dsd", dff(900_000))];
    let base = serve(tracks.iter().map(|(name, bytes)| (name.to_string(), bytes.clone())).collect());
    for (name, bytes) in &tracks {
        let file = std::env::temp_dir().join(format!("chilpa-remote-dsd-windows-{}-{name}", std::process::id()));
        std::fs::write(&file, bytes).unwrap();
        let remote = || {
            let mut media = chilpa_stream::Ranged::open(chilpa_core::RangedRequest { url: format!("{base}{name}"), headers: Vec::new() }).unwrap();
            assert!(media.len() > 3 << 19, "{name}: longer than the first two windows");
            Container::of(&mut media).unwrap().expect("a DSD container").read(Box::new(media)).unwrap()
        };
        let local = || {
            let mut media = std::fs::File::open(&file).unwrap();
            Container::of(&mut media).unwrap().expect("a DSD container").read(Box::new(media)).unwrap()
        };
        let (mut from_server, mut from_file) = (remote(), local());
        assert_eq!(from_server.info(), from_file.info(), "{name}");
        let samples = from_file.info().samples;
        assert!(rest(from_server.as_mut()) == rest(from_file.as_mut()), "{name}: read whole");
        for at in [samples / 3, samples * 9 / 10, samples - 1, 0] {
            let (mut from_server, mut from_file) = (remote(), local());
            let landed = from_server.seek(at).unwrap();
            assert_eq!(landed, from_file.seek(at).unwrap(), "{name}: a seek to {at} lands where it does in the file");
            assert!(rest(from_server.as_mut()) == rest(from_file.as_mut()), "{name}: read on from {at}");
        }
        std::fs::remove_file(file).unwrap();
    }
}

#[test]
fn a_downloaded_dsd_copy_is_whole_only_when_every_declared_byte_is_there() {
    let check = |name: &str, bytes: &[u8]| {
        let path = std::env::temp_dir().join(format!("chilpa-remote-dsd-copy-{}-{name}", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        let said = chilpa_core::remote::validate_copy(std::fs::File::open(&path).unwrap(), None, || false);
        std::fs::remove_file(path).unwrap();
        said
    };
    let (whole_dsf, whole_dff) = (dsf(u64::from(RATE) / 10), dff(20_000));
    assert_eq!(check("whole.dsf", &whole_dsf), Ok("dsf".to_string()));
    assert_eq!(check("whole.dff", &whole_dff), Ok("dff".to_string()));
    // Every block of audio there, and the end the header declares missing.
    let mut longer_dsf = whole_dsf.clone();
    longer_dsf[12..20].copy_from_slice(&(whole_dsf.len() as u64 + 100).to_le_bytes());
    assert!(check("tail.dsf", &longer_dsf).is_err(), "a DSF shorter than its header says is not a copy");
    let mut longer_dff = whole_dff.clone();
    longer_dff[4..12].copy_from_slice(&(whole_dff.len() as u64 - 12 + 100).to_be_bytes());
    assert!(check("tail.dff", &longer_dff).is_err(), "a DSDIFF shorter than its header says is not a copy");
    assert!(check("short.dsf", &whole_dsf[..whole_dsf.len() - 5000]).is_err(), "a cut DSF is not a copy");
    assert!(check("short.dff", &whole_dff[..whole_dff.len() - 5000]).is_err(), "a cut DSDIFF is not a copy");
}
