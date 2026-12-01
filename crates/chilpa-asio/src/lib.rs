//! ASIO drivers as outputs.
//!
//! A DAC maker's ASIO driver is the one road on Windows to native one-bit
//! audio: WASAPI carries it only as DoP. Each driver is a DLL, and most ship
//! for 32 bits only, so Chilpa never loads one itself: a `chilpa-asio-host`
//! process of the driver's width holds it, started beside this executable,
//! and the music goes to it over a pipe. Nothing of the driver ships with
//! Chilpa; its maker's installer puts it on the machine.
//!
//! The caps are measured by the host, once per driver per session. What
//! `caps` gives is the PCM the driver takes untouched; one-bit audio is
//! answered by `untouched_caps`, which the core asks for an exclusive route
//! only, so DSD goes native only where the user asked for the device alone.

#![cfg(target_os = "windows")]

mod drivers;
mod sink;

use chilpa_asio_host::asio;
use chilpa_asio_host::protocol::{Caps, Order, Report};
use chilpa_audio::backend::{BackendInfo, BackendKind, BackendOutput, Fidelity, OutputBackend};
use chilpa_audio::format::{SampleFormat, StreamFormat};
use chilpa_audio::negotiate::DeviceCaps;
use chilpa_audio::sink::{AudioSink, SinkError};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Duration;

/// How long a probe may take: loading a driver can be slow.
const PROBE_LIMIT: Duration = Duration::from_secs(10);

/// What each driver said it plays, asked once per session.
static PROBED: Mutex<Option<HashMap<String, Caps>>> = Mutex::new(None);

/// The host that loads drivers of that width, beside this executable.
fn host_for(width: drivers::Width) -> Option<PathBuf> {
    chilpa_dirs::executable_helper(match width {
        drivers::Width::Bits32 => "chilpa-asio-host32.exe",
        drivers::Width::Bits64 => "chilpa-asio-host64.exe",
    })
}

fn no_host() -> SinkError {
    SinkError::Backend(chilpa_i18n::t("the ASIO host program is missing beside Chilpa"))
}

fn probe(clsid: &str) -> Result<Caps, SinkError> {
    if let Some(caps) = PROBED.lock().ok().and_then(|p| p.as_ref().and_then(|p| p.get(clsid).cloned())) {
        return Ok(caps);
    }
    let driver = drivers::find(clsid).ok_or_else(|| SinkError::Backend(chilpa_i18n::t("this ASIO driver is not installed any more")))?;
    let host = host_for(driver.width).ok_or_else(no_host)?;
    let mut child = sink::spawn(&host)?;
    let (Some(mut stdin), Some(mut stdout)) = (child.stdin.take(), child.stdout.take()) else {
        sink::end(&mut child, sink::END_LIMIT);
        return Err(SinkError::Closed);
    };
    if let Err(e) = (Order::Probe { clsid: clsid.to_string() }).write_to(&mut stdin) {
        sink::end(&mut child, sink::END_LIMIT);
        return Err(SinkError::Backend(e.to_string()));
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(Report::read_from(&mut stdout));
    });
    let answer = rx.recv_timeout(PROBE_LIMIT);
    drop(stdin);
    // A driver whose unload hangs does not hang the player: our own child
    // is ended by its handle past the limit.
    sink::end(&mut child, if answer.is_ok() { sink::END_LIMIT } else { Duration::ZERO });
    let caps = match answer {
        Ok(Ok(Some(Report::Caps(caps)))) => caps,
        Ok(Ok(Some(Report::Failed(why)))) => {
            return Err(SinkError::Backend(chilpa_i18n::t_args("the ASIO driver \"{}\" would not answer: {}", &[&driver.name, &why])));
        }
        Err(_) => return Err(SinkError::Timeout(PROBE_LIMIT)),
        _ => return Err(SinkError::Backend(chilpa_i18n::t("the ASIO host stopped before it answered"))),
    };
    if let Ok(mut probed) = PROBED.lock() {
        probed.get_or_insert_with(HashMap::new).insert(clsid.to_string(), caps.clone());
    }
    Ok(caps)
}

fn forget(clsid: &str) {
    if let Ok(mut probed) = PROBED.lock() {
        if let Some(probed) = probed.as_mut() {
            probed.remove(clsid);
        }
    }
}

/// The PCM words that reach a driver of that sample type unchanged.
fn pcm_formats(sample_type: i32) -> Vec<SampleFormat> {
    match sample_type {
        asio::INT32_LSB => vec![SampleFormat::S32, SampleFormat::S24In32],
        asio::INT24_LSB => vec![SampleFormat::S24Packed],
        asio::INT16_LSB => vec![SampleFormat::S16],
        asio::FLOAT32_LSB => vec![SampleFormat::F32],
        _ => Vec::new(),
    }
}

fn channels(outputs: u16) -> Vec<u16> {
    if outputs >= 2 { (2..=outputs.min(8)).collect() } else { vec![outputs.max(1)] }
}

/// What the driver plays as PCM.
pub fn pcm_caps(caps: &Caps) -> DeviceCaps {
    DeviceCaps {
        sample_rates: caps.pcm_rates.clone(),
        formats: pcm_formats(caps.pcm_type),
        channels: channels(caps.outputs),
        probed: true,
    }
}

/// What the driver plays as native one-bit audio, in the core's frames: the
/// DSD rate over 32, four bytes a channel. Only for a driver whose one-bit
/// sample type the host carries; stereo only, as the core's native route is.
pub fn dsd_caps(caps: &Caps) -> Option<DeviceCaps> {
    if !matches!(caps.dsd_type, asio::DSD_INT8_MSB1 | asio::DSD_INT8_LSB1) || caps.dsd_rates.is_empty() || caps.outputs < 2 {
        return None;
    }
    Some(DeviceCaps {
        sample_rates: caps.dsd_rates.iter().map(|rate| rate / 32).collect(),
        formats: vec![SampleFormat::DsdU32Be],
        channels: vec![2],
        probed: true,
    })
}

/// ASIO drivers, each held by a host process.
pub struct Asio;

impl OutputBackend for Asio {
    fn kind(&self) -> BackendKind {
        BackendKind::Asio
    }

    fn info(&self) -> BackendInfo {
        if drivers::all().is_empty() {
            return BackendInfo::missing(
                BackendKind::Asio,
                chilpa_i18n::t("No ASIO driver is installed. A DAC's maker publishes its own; with it, one-bit audio can reach the DAC natively."),
            );
        }
        BackendInfo {
            kind: BackendKind::Asio,
            present: true,
            missing: String::new(),
            provider: String::new(),
            fidelity: Fidelity::Exact,
            caveat: chilpa_i18n::t(
                "The DAC maker's own driver, holding the device for Chilpa alone. With exclusive mode on and DSD set to native, one-bit audio reaches the DAC as it is.",
            ),
        }
    }

    fn outputs(&self) -> Vec<BackendOutput> {
        drivers::all()
            .into_iter()
            .map(|driver| BackendOutput {
                detail: match driver.width {
                    drivers::Width::Bits32 => chilpa_i18n::t("ASIO driver, 32-bit"),
                    drivers::Width::Bits64 => chilpa_i18n::t("ASIO driver"),
                },
                label: driver.name,
                bit_perfect: true,
                id: driver.clsid,
            })
            .collect()
    }

    fn caps(&self, id: &str) -> Result<DeviceCaps, SinkError> {
        probe(id).map(|caps| pcm_caps(&caps))
    }

    fn untouched_caps(&self, id: &str) -> Option<DeviceCaps> {
        probe(id).ok().and_then(|caps| dsd_caps(&caps))
    }

    fn open(&self, id: &str, format: StreamFormat, _exclusive: bool) -> Result<Box<dyn AudioSink + Send>, SinkError> {
        // A driver always holds its device alone; there is no shared road.
        let driver = drivers::find(id).ok_or_else(|| SinkError::Backend(chilpa_i18n::t("this ASIO driver is not installed any more")))?;
        let host = host_for(driver.width).ok_or_else(no_host)?;
        sink::AsioSink::open(&host, id, format)
            .map(|s| Box::new(s) as Box<dyn AudioSink + Send>)
            .inspect_err(|_| forget(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the Macaron's driver answered on 2026-11-28.
    fn bravo() -> Caps {
        Caps {
            name: "BRAVO-HD".into(),
            outputs: 2,
            pcm_type: asio::INT24_LSB,
            pcm_rates: vec![44_100, 48_000, 88_200, 96_000, 176_400, 192_000, 352_800, 384_000],
            dsd_type: asio::DSD_INT8_MSB1,
            dsd_rates: vec![2_822_400, 5_644_800, 11_289_600],
        }
    }

    #[test]
    fn one_bit_audio_is_offered_in_the_core_s_frames() {
        let dsd = dsd_caps(&bravo()).expect("the driver plays DSD");
        assert_eq!(dsd.sample_rates, vec![88_200, 176_400, 352_800], "DSD64 to DSD256 over 32");
        assert_eq!(dsd.formats, vec![SampleFormat::DsdU32Be]);
        assert!(dsd.accepts(&StreamFormat::new(SampleFormat::DsdU32Be, 88_200, 2)));
        assert!(!dsd.accepts(&StreamFormat::new(SampleFormat::DsdU32Be, 705_600, 2)), "DSD512 was not offered");
    }

    #[test]
    fn pcm_and_one_bit_audio_never_share_a_list() {
        let pcm = pcm_caps(&bravo());
        assert_eq!(pcm.formats, vec![SampleFormat::S24Packed]);
        assert!(!pcm.formats.iter().any(|f| f.is_dsd()), "PCM caps that listed DSD would let a PCM track open as DSD");
        assert!(!pcm.accepts(&StreamFormat::new(SampleFormat::S32, 44_100, 2)), "a 24-bit driver is not handed 32 bits");
    }

    #[test]
    fn a_driver_without_a_one_bit_type_the_host_carries_offers_none() {
        let mut caps = bravo();
        caps.dsd_type = asio::INT24_LSB;
        assert_eq!(dsd_caps(&caps), None, "still in PCM terms: no native route");
        caps.dsd_type = asio::DSD_INT8_NER8;
        assert_eq!(dsd_caps(&caps), None);
        let mut none = bravo();
        none.dsd_rates.clear();
        assert_eq!(dsd_caps(&none), None);
    }
}
