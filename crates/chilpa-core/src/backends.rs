//! Every stack this build knows, and how an output is found inside one.
//!
//! The list is assembled here and not in a platform crate because that is
//! what changes per platform: on Linux it is ALSA and the servers on top of
//! it, on Windows it will be WASAPI, and the crate that knows about a card
//! has no business knowing what else the machine might offer.
//!
//! What crosses out of here is an identifier that names its own stack
//! (`alsa:hw:1,0`), so that a remembered output read back from the settings
//! still says which stack it belonged to. In QBZ a device that disappeared
//! left the window showing "System default" while the preference still
//! pointed at the old bare id, and nothing could tell which.

use chilpa_audio::backend::{BackendInfo, BackendKind, BackendOutput, OutputBackend};

// What the window needs to draw a stack picker, handed on from here.
//
// The facade is not allowed to reach into `chilpa-audio` (ADR-001), and that
// is not an obstacle to work around: the moment it could, `StreamFormat`,
// `DeviceCaps` and `SinkError` would start crossing the same border, and the
// window would end up shaped like the engine. What it needs is the answer to
// "which stacks are there and what do they promise", and that is a question
// for whoever assembles them.
pub use chilpa_audio::backend::{BackendInfo as Stack, BackendKind as StackKind, Fidelity};

/// Every stack, present or not, in the order the window offers them.
///
/// The ones that are not on this machine are in here too, carrying the
/// reason: a picker that silently drops what it could not find teaches
/// nobody anything, and the reason is usually one package away.
pub fn all() -> Vec<Box<dyn OutputBackend>> {
    let mut stacks: Vec<Box<dyn OutputBackend>> = Vec::new();
    #[cfg(target_os = "linux")]
    {
        stacks.push(Box::new(chilpa_alsa::System));
        stacks.push(Box::new(chilpa_alsa::Alsa));
        stacks.push(Box::new(chilpa_alsa::AlsaPlug));
        stacks.push(Box::new(chilpa_alsa::AlsaPcm));
        stacks.push(Box::new(chilpa_pipewire::PipeWire));
        stacks.push(Box::new(chilpa_pulse::Pulse));
        stacks.push(Box::new(chilpa_jack::Jack));
    }
    #[cfg(target_os = "macos")]
    stacks.push(Box::new(chilpa_coreaudio::CoreAudio));
    #[cfg(target_os = "windows")]
    {
        stacks.push(Box::new(chilpa_wasapi::Wasapi));
        stacks.push(Box::new(chilpa_asio::Asio));
    }
    stacks.push(Box::new(chilpa_audio::capture::FileBackend::new(super::capture_path())));
    stacks
}

/// Whether a card is asked of the sound server before it is opened: the
/// Linux desktop's reservation protocol, so PipeWire or PulseAudio let go
/// of it. There is no such protocol, and nothing to ask, elsewhere.
pub fn set_reserving(on: bool) {
    #[cfg(target_os = "linux")]
    chilpa_alsa::reserve::set_asking(on);
    #[cfg(not(target_os = "linux"))]
    let _ = on;
}

/// Whether PipeWire's graph is set to each track's rate while Chilpa has a
/// sink alone. PipeWire is Linux's; there is no graph to set elsewhere.
pub fn set_forcing_rate(on: bool) {
    #[cfg(target_os = "linux")]
    chilpa_pipewire::set_forcing_rate(on);
    #[cfg(not(target_os = "linux"))]
    let _ = on;
}

/// Whether the output is locked: a stream that shares PipeWire's graph then
/// moves it to each track's rate too. PipeWire is Linux's; there is no graph
/// to move elsewhere.
pub fn set_output_locked(on: bool) {
    #[cfg(target_os = "linux")]
    chilpa_pipewire::set_output_locked(on);
    #[cfg(not(target_os = "linux"))]
    let _ = on;
}

/// Opens `bare` on `stack`. The system default is opened through PipeWire's
/// crate, which moves the graph to the track's rate when PipeWire is the
/// server, the stream is not asked for alone, and the graph follows the
/// track.
pub(crate) fn open_on(
    stack: &dyn OutputBackend,
    bare: &str,
    format: chilpa_audio::format::StreamFormat,
    exclusive: bool,
) -> Result<Box<dyn chilpa_audio::sink::AudioSink + Send>, chilpa_audio::sink::SinkError> {
    #[cfg(target_os = "linux")]
    if stack.kind() == BackendKind::System {
        let open = || stack.open(bare, format, exclusive);
        return chilpa_pipewire::open_default(format, exclusive, open);
    }
    stack.open(bare, format, exclusive)
}

/// The one with that kind, if this build has it.
pub fn of(kind: BackendKind) -> Option<Box<dyn OutputBackend>> {
    among(all(), kind)
}

/// The one with that kind out of `stacks`.
fn among(stacks: Vec<Box<dyn OutputBackend>>, kind: BackendKind) -> Option<Box<dyn OutputBackend>> {
    stacks.into_iter().find(|b| b.kind() == kind)
}

/// What each stack says about itself.
pub fn described() -> Vec<BackendInfo> {
    all().iter().map(|b| b.info()).collect()
}

/// The outputs of one stack, with identifiers that name it.
pub fn outputs_of(kind: BackendKind) -> Vec<BackendOutput> {
    let Some(stack) = of(kind) else { return Vec::new() };
    outputs_from(stack.as_ref())
}

/// The outputs of that stack, with identifiers that name it.
pub(crate) fn outputs_from(stack: &dyn OutputBackend) -> Vec<BackendOutput> {
    let kind = stack.kind();
    stack
        .outputs()
        .into_iter()
        .map(|o| BackendOutput { id: BackendOutput::full_id(kind, &o.id), ..o })
        .collect()
}

/// The output to start on while the stacks have not been listed yet and
/// nothing is remembered. Named without asking any stack anything, on
/// every platform: this is read on the window's thread, and the listing
/// left that thread precisely so no stack is ever asked there.
///
/// On Linux it is wherever the system is already sending sound: the system
/// stack is always there and always offers that one output, so it is also
/// what listing everything puts first. Elsewhere there is nothing to name:
/// a Mac and Windows name their outputs by identifiers the operating system
/// hands out, and finding the first one means asking it. `None` there, and
/// whoever asked waits for the listing, briefly. That arm is not compiled
/// on the Linux machine this is built on (ADR-010).
pub fn standing_output() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        Some(BackendOutput::full_id(BackendKind::System, chilpa_alsa::SYSTEM_DEFAULT))
    }
    #[cfg(not(target_os = "linux"))]
    {
        None
    }
}

/// The most outputs a play tries through ALSA's plug when everything before
/// them failed.
pub(crate) const MOST_PLUG_ROUTES: usize = 8;

/// The sound server's own default sink, over the PulseAudio protocol: no
/// name is the server's default, whatever it is called.
const SERVER_DEFAULT: &str = "pulse:";

/// PipeWire through ALSA's own plugin, for a server without that protocol.
const ALSA_PIPEWIRE: &str = "alsapcm:pipewire";

/// Where a play on the system default goes when that output will not open,
/// in the order tried, each with what to call it.
///
/// Only the system default has any, chosen or started on by itself: it names
/// wherever the system plays, and these are other roads there. A fresh
/// install must play, and `default` fails for reasons that are the
/// machine's and not the listener's: ALSA's PipeWire plugin refusing to load
/// beside another `libpipewire`, a `default` aimed at a card the server
/// holds. A card or a server's sink somebody chose keeps the answer it gave:
/// playing somewhere else would hide that it is gone.
///
/// The server first, over its own protocol and without ALSA's configuration
/// in the way; PipeWire through ALSA for a server without that protocol;
/// then the cards through ALSA's plug, which converts anything and is what
/// plays when no server runs. None of them can be bit-perfect, and the play
/// says where it went.
pub fn standing_fallbacks(device: &str) -> Vec<(String, String)> {
    #[cfg(target_os = "linux")]
    {
        if standing_output().as_deref() != Some(device) {
            return Vec::new();
        }
        let mut routes = vec![
            (SERVER_DEFAULT.to_string(), chilpa_i18n::t("the sound server")),
            (ALSA_PIPEWIRE.to_string(), "PipeWire".to_string()),
        ];
        let cards = outputs_of(BackendKind::AlsaPlug).into_iter().map(|o| (o.id, o.label)).collect();
        routes.extend(plug_routes(cards));
        routes
    }
    // Elsewhere nothing is started on by itself: the first output comes from
    // the listing (`standing_output`), so there is nothing to fall back from.
    #[cfg(not(target_os = "linux"))]
    {
        let _ = device;
        Vec::new()
    }
}

/// The plug outputs worth trying, at most [`MOST_PLUG_ROUTES`]: every card's
/// first device before any card's second, so one card with many HDMI ports
/// cannot use up the attempts before the card that plays.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
fn plug_routes(outputs: Vec<(String, String)>) -> Vec<(String, String)> {
    let card = |id: &str| id.rsplit_once(':').and_then(|(_, at)| at.split_once(',')).map(|(card, _)| card.to_string());
    let mut seen = std::collections::HashSet::new();
    let (first, rest): (Vec<_>, Vec<_>) = outputs.into_iter().partition(|(id, _)| seen.insert(card(id)));
    first.into_iter().chain(rest).take(MOST_PLUG_ROUTES).collect()
}

/// Whether an identifier is one of the server roads the system default
/// falls back to: no stack lists them as an output, and they are no less
/// there for it.
pub fn is_server_route(device: &str) -> bool {
    matches!(device, SERVER_DEFAULT | ALSA_PIPEWIRE)
}

/// The stack an identifier names, and what that stack calls the output.
///
/// `None` when the identifier names no stack this build has, which is what a
/// settings file written by a newer Chilpa, or on another machine, looks
/// like. It is not an error and it is not silently turned into something
/// else: whoever asked decides what to do about it.
pub fn resolve(full_id: &str) -> Option<(Box<dyn OutputBackend>, String)> {
    let (kind, id) = BackendOutput::split(full_id)?;
    of(kind).map(|stack| (stack, id.to_string()))
}

/// Something short that changes when the machine's outputs change.
///
/// Every stack that can answer cheaply is asked and the answers are joined.
/// The ones that cannot say nothing, and on Linux that is the right shape
/// rather than a gap: PipeWire, PulseAudio and JACK hand out what the cards
/// offer, so ALSA seeing a card arrive is their event too, and none of them
/// gets asked over a socket on a timer.
///
/// It is meant to be compared against the last one, not read. What it
/// contains is nobody's business and it is not shown to anyone.
pub fn generation() -> String {
    all()
        .iter()
        .map(|stack| stack.generation())
        .filter(|g| !g.is_empty())
        .collect::<Vec<_>>()
        .join("\u{1f}")
}

/// The first output worth starting on, when nothing is remembered.
///
/// The card before the server: somebody who installed a player that says
/// "bit-perfect" on the box did not install it to be resampled. If there is
/// no card, whatever the system is using, which always works.
pub fn first_choice() -> Option<String> {
    for kind in [BackendKind::Alsa, BackendKind::System] {
        if let Some(first) = outputs_of(kind).into_iter().next() {
            return Some(first.id);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_card_is_tried_before_any_card_s_second_device() {
        let outputs = |ids: &[&str]| ids.iter().map(|id| (id.to_string(), String::new())).collect::<Vec<_>>();
        let tried: Vec<String> = plug_routes(outputs(&[
            "alsaplug:plughw:0,3", "alsaplug:plughw:0,7", "alsaplug:plughw:0,8", "alsaplug:plughw:0,9",
            "alsaplug:plughw:0,10", "alsaplug:plughw:1,0",
        ])).into_iter().map(|(id, _)| id).collect();
        assert_eq!(tried[..2], ["alsaplug:plughw:0,3".to_string(), "alsaplug:plughw:1,0".to_string()]);
        let many: Vec<String> = (0..20).map(|n| format!("alsaplug:plughw:0,{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert_eq!(plug_routes(outputs(&many)).len(), MOST_PLUG_ROUTES);
    }

    #[test]
    fn the_server_roads_are_known_and_nothing_else_is() {
        assert!(is_server_route("pulse:"));
        assert!(is_server_route("alsapcm:pipewire"));
        assert!(!is_server_route("pulse:alsa_output.usb"));
        assert!(!is_server_route("system:default"));
        assert!(!is_server_route("alsapcm:sysdefault:CARD=1"));
    }

    /// A stack that fails the test if it is asked anything but which one it
    /// is.
    struct Nosy(BackendKind);

    impl OutputBackend for Nosy {
        fn kind(&self) -> BackendKind {
            self.0
        }
        fn info(&self) -> BackendInfo {
            panic!("{:?} was asked for its info just to be told apart", self.0)
        }
        fn outputs(&self) -> Vec<BackendOutput> {
            panic!("{:?} was asked for its outputs", self.0)
        }
        fn caps(&self, _: &str) -> Result<chilpa_audio::negotiate::DeviceCaps, chilpa_audio::sink::SinkError> {
            panic!("{:?} was measured", self.0)
        }
        fn open(
            &self,
            _: &str,
            _: chilpa_audio::format::StreamFormat,
            _: bool,
        ) -> Result<Box<dyn chilpa_audio::sink::AudioSink + Send>, chilpa_audio::sink::SinkError> {
            panic!("{:?} was opened", self.0)
        }
    }

    #[test]
    fn finding_a_stack_asks_the_ones_before_it_nothing() {
        // JACK sits before the file stack. Asking it for its info meant
        // opening a client, and closing one can hang forever under
        // PipeWire's JACK library -- which is how playing to a file left the
        // player thread stuck for six hours.
        let stacks: Vec<Box<dyn OutputBackend>> =
            vec![Box::new(Nosy(BackendKind::Jack)), Box::new(Nosy(BackendKind::File))];
        let found = among(stacks, BackendKind::File).expect("it is in the list");
        assert_eq!(found.kind(), BackendKind::File);
    }

    #[test]
    fn every_stack_is_the_kind_it_says_it_is() {
        for stack in all() {
            assert_eq!(stack.kind(), stack.info().kind);
        }
    }

    #[test]
    fn every_stack_that_is_here_answers_for_itself() {
        for info in described() {
            if info.present {
                assert!(info.missing.is_empty(), "{:?} is here and says something is missing", info.kind);
            } else {
                assert!(!info.missing.is_empty(), "{:?} is not here and does not say why", info.kind);
            }
        }
    }

    #[test]
    fn an_identifier_goes_out_and_comes_back_to_the_stack_it_came_from() {
        for info in described() {
            for output in outputs_of(info.kind) {
                let (stack, bare) = resolve(&output.id).expect("it resolves");
                assert_eq!(stack.info().kind, info.kind, "{}", output.id);
                assert!(!bare.is_empty(), "{}", output.id);
            }
        }
    }

    #[test]
    fn an_identifier_from_a_stack_this_build_lacks_is_not_turned_into_another() {
        // What a settings file from a newer Chilpa looks like. Quietly
        // reading it as the system default is how somebody ends up
        // resampled without being told.
        assert!(resolve("oss:dsp0").is_none());
        assert!(resolve("hw:1,0").is_none(), "a bare id names no stack");
    }

    #[test]
    fn only_a_stack_that_can_be_exact_lets_a_verdict_say_so() {
        // The bug this closes, caught by playing a track: the delivery only
        // knows what Chilpa did to the samples, and handing them to a server
        // that resamples leaves every transform empty. So the window said
        // "bit-perfect" in green over PulseAudio, which mixes every program
        // together and resamples the result -- the exact claim this project
        // exists to stop making.
        for info in described() {
            for output in outputs_of(info.kind) {
                use chilpa_audio::backend::Fidelity;
                let alone = super::super::path_is_exact(&output.id, true);
                let shared = super::super::path_is_exact(&output.id, false);
                match info.fidelity {
                    // Nothing is between, however it was asked for.
                    Fidelity::Exact => assert!(alone && shared, "{}", output.id),
                    // The whole of what "it depends" depends on.
                    Fidelity::Depends => assert!(
                        alone && !shared,
                        "{} says the same either way, so it does not depend on anything",
                        output.id
                    ),
                    Fidelity::Never => assert!(!alone && !shared, "{}", output.id),
                }
                let never = info.fidelity == Fidelity::Never;
                assert!(
                    !(never && output.bit_perfect),
                    "{} is marked bit-perfect on a stack that never is",
                    output.id
                );
            }
        }
    }

    #[test]
    fn an_output_nobody_has_heard_of_is_never_called_exact() {
        // The safe answer to "did the samples survive" is never yes when
        // nothing is known about the road.
        for alone in [true, false] {
            assert!(!super::super::path_is_exact("oss:dsp0", alone));
            assert!(!super::super::path_is_exact("hw:1,0", alone));
            assert!(!super::super::path_is_exact("", alone));
        }
    }

    #[test]
    fn the_first_choice_is_a_real_output_of_a_stack_that_is_here() {
        if let Some(id) = first_choice() {
            assert!(resolve(&id).is_some(), "{id}");
        }
    }
}
