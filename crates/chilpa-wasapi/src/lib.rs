//! WASAPI: the outputs a Windows machine has, in the mode that keeps the
//! samples.
//!
//! Windows offers two ways to reach a device and they are not variations of
//! each other. **Shared** mode hands the samples to the system mixer, which
//! resamples everything to one rate so that a notification can play over the
//! music; **exclusive** mode gives the device to one program and passes the
//! samples through. A player that says bit-perfect and opens in shared mode
//! is saying something untrue, and there is no setting that makes it true.
//!
//! So this stack reports what it can do in exclusive mode, and it measures
//! rather than assumes: `IsFormatSupported` asks the driver whether a format
//! would open, without opening it and without taking the device from anyone.
//! That is the one question in this whole project that Windows answers more
//! honestly than anybody else.
//!
//! Playing is `play.rs`: exclusive, with the device to itself, or shared,
//! through Windows' mixer. An exclusive stream that will not open says why;
//! it is never opened shared under its name.

// Everything here exists only on Windows. The crate is a workspace member,
// so `cargo check --workspace` builds it everywhere, and a platform crate
// that only compiles on its platform is the shape ADR-010 asks for.
#![cfg(target_os = "windows")]

mod one_bit;
mod play;
mod read;

use chilpa_audio::backend::{BackendInfo, BackendKind, BackendOutput, Fidelity, Knob, OutputBackend};
use chilpa_audio::format::StreamFormat;
use chilpa_audio::negotiate::DeviceCaps;
use chilpa_audio::sink::{AudioSink, SinkError};

/// Windows' own audio.
pub struct Wasapi;

impl OutputBackend for Wasapi {
    fn inspect(&self, id: &str) -> chilpa_audio::evidence::Inspection {
        use chilpa_audio::evidence::*;
        let mut doc = Inspection::unavailable("wasapi",id,String::new());
        doc.identity.strong = true;
        doc.render_available = false;
        doc.method = "wasapi_exclusive_is_format_supported".into();
        match read::cases(id) {
            Ok(cases) => {
                doc.state = State::Available;
                doc.formats = cases.into_iter().take(256).map(|f| FormatRange {
                    encoding:"pcm".into(),rate_min:f.sample_rate_hz as f64,rate_max:f.sample_rate_hz as f64,
                    useful_bits:f.sample_format.valid_bits() as u16,container_bits:(f.sample_format.bytes()*8) as u16,
                    channels:f.channels,stream:id.into(),scope:Scope::DriverAcceptance
                }).collect();
            }
            Err(_) => doc.state = State::Failed,
        }
        doc
    }
    fn kind(&self) -> BackendKind {
        BackendKind::Wasapi
    }

    fn info(&self) -> BackendInfo {
        match read::any_output() {
            Ok(true) => BackendInfo {
                kind: BackendKind::Wasapi,
                present: true,
                missing: String::new(),
                provider: String::new(),
                // Exact only with the output alone. Shared, Windows' mixer
                // takes the stream and converts it to the rate it runs at,
                // so exclusive mode is a real switch here, as on a Mac.
                fidelity: Fidelity::Depends,
                caveat: chilpa_i18n::t(
                    "With exclusive mode on, the device is Chilpa's alone while a track plays and \
                     nothing else on the machine can use it. With it off, Windows mixes Chilpa with \
                     everything else and converts it to the rate its mixer runs at.",
                ),
            },
            Ok(false) => BackendInfo::missing(
                BackendKind::Wasapi,
                chilpa_i18n::t("Windows reports no playback device"),
            ),
            Err(code) => BackendInfo::missing(
                BackendKind::Wasapi,
                chilpa_i18n::t_args("Windows audio would not answer ({})", &[&code.to_string()]),
            ),
        }
    }

    fn outputs(&self) -> Vec<BackendOutput> {
        let default = read::default_output().ok().flatten();
        let mut outputs: Vec<(bool, BackendOutput)> = read::outputs()
            .unwrap_or_default()
            .into_iter()
            .map(|device| {
                let is_default = Some(&device.id) == default.as_ref();
                (
                    is_default,
                    BackendOutput {
                        detail: device.detail(),
                        label: device.name,
                        // Every output here can be reached in exclusive
                        // mode, which is what "direct" means on Windows; the
                        // verdict of a track says whether it was (shared is
                        // never exact). Whether a given format opens is a
                        // different question, and `caps` asks the driver.
                        bit_perfect: true,
                        id: device.id,
                    },
                )
            })
            .collect();
        // What the machine is already using first: somebody opening the list
        // is most likely looking for the one they are hearing.
        outputs.sort_by_key(|(is_default, _)| !is_default);
        outputs.into_iter().map(|(_, o)| o).collect()
    }

    /// What the driver says it would open, in exclusive mode.
    ///
    /// Really measured, and this is the platform where that costs least:
    /// `IsFormatSupported` is a question, not an opening, so it can be asked
    /// while somebody else is playing.
    ///
    /// When nothing answers for exclusive mode -- another program holds the
    /// device to itself -- what shared mode takes is said instead, as
    /// assumed and not measured: Windows converts any of it to its mixer.
    fn caps(&self, id: &str) -> Result<DeviceCaps, SinkError> {
        read::caps(id).map(|caps| if caps.formats.is_empty() { read::shared_caps() } else { caps }).map_err(|code| {
            SinkError::Backend(chilpa_i18n::t_args(
                "Windows would not say what \"{}\" accepts ({})",
                &[id, &code.to_string()],
            ))
        })
    }

    /// One-bit audio in PCM words goes to a device shown to be on USB
    /// (`one_bit::carries_dop`) and whose exclusive mode takes 24 bits at the
    /// carrier's rate; the core asks this for an exclusive route alone. A
    /// device nobody can ask carries nothing. The answer is logged with its
    /// reason: refused, the track is converted and nothing else says why.
    fn untouched_caps(&self, id: &str) -> Option<DeviceCaps> {
        let buses = read::buses(id);
        let allowed = one_bit::carries_dop(&buses);
        let caps = if allowed { read::cases(id).ok().and_then(|cases| read::dop_caps(&cases)) } else { None };
        let takes = |rate: u32| caps.as_ref().is_some_and(|caps| caps.sample_rates.contains(&rate));
        chilpa_audio::diagnostics::trace(
            "output",
            "dop_checked",
            format_args!(
                "buses={} allowed={allowed} word={:?} dsd64={} dsd128={} dsd256={}",
                if buses.is_empty() { "unknown".to_string() } else { buses.join(">") },
                caps.as_ref().and_then(|caps| caps.formats.first()),
                takes(176_400), takes(352_800), takes(705_600),
            ),
        );
        caps
    }

    fn volume(&self, id: &str) -> Option<Knob> {
        read::volume(id).ok().flatten()
    }

    fn open(
        &self,
        id: &str,
        format: StreamFormat,
        exclusive: bool,
    ) -> Result<Box<dyn AudioSink + Send>, SinkError> {
        play::WasapiSink::open(id, format, exclusive).map(|s| Box::new(s) as Box<dyn AudioSink + Send>)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An output Windows cannot answer for carries no DoP: the core then
    /// converts the track to PCM, where DoP sent blind would be loud noise.
    /// Runs without a device: no endpoint has this id.
    #[test]
    fn an_output_windows_cannot_ask_carries_no_dop() {
        assert!(Wasapi.untouched_caps("{0.0.0.00000000}.{00000000-0000-0000-0000-000000000000}").is_none());
        assert!(Wasapi.untouched_caps("").is_none());
    }

    /// Reads the device tree only; nothing opens and nothing sounds.
    #[test]
    #[ignore = "reads this machine's outputs"]
    fn every_output_names_the_bus_of_its_device() {
        for output in read::outputs().expect("Windows lists its outputs") {
            let bus = read::bus(&output.id);
            assert!(
                bus.as_deref().is_some_and(|bus| !bus.is_empty() && bus != "SWD"),
                "{} hangs from {bus:?}",
                output.name
            );
            println!("{} -> {}", output.name, bus.unwrap_or_default());
        }
    }
}
