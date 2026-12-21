//! Which physical device an output reaches.
//!
//! An output id names one way to a device, and a device has several: one
//! DAC is `alsa:hw:1,0`, `alsaplug:plughw:1,0`, `alsapcm:sysdefault:CARD=1`
//! and a sound server's node, listed as `pipewire:` and `pulse:` under one
//! name. The card number in the first three is the kernel's order of
//! arrival, and another card takes it after an unplug. So a device is keyed
//! by what survives that: the card's id, as QBZ names a card
//! (`hw:CARD=<id>,DEV=<n>`), and for USB its vendor:product and serial. A
//! server's node is mapped to its card through the node's own properties.
//! Elsewhere the id already names the device: a CoreAudio UID, a WASAPI
//! endpoint id, an ASIO driver.
//!
//! What it costs (ADR-018), on the listing's thread and never the window's:
//! a few small reads under `/proc/asound` and `/sys/class/sound` per
//! listing, and one `pactl list sinks`, with a time and byte limit, only
//! when a node shows up that was not in the listing before.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;

#[cfg(target_os = "linux")]
mod linux;

/// The prefix of a key that names a path, not a device: what an output gets
/// when the machine has not said which device it reaches. It is replaced by
/// the device's key the first time a listing tells it (`Router`).
pub const PROVISIONAL: &str = "path:";

/// Whether a key stands for a path whose device is not known yet.
pub fn is_provisional(key: &str) -> bool {
    key.starts_with(PROVISIONAL)
}

/// The stack of an output id: what comes before the first colon.
pub fn stack_of(output: &str) -> &str {
    output.split_once(':').map_or("", |(stack, _)| stack)
}

/// Whether an output reaches a device a profile can be kept for: it names a
/// stack and a device, and it is not the file capture.
pub fn routable(output: &str) -> bool {
    matches!(output.split_once(':'), Some((stack, id)) if !stack.is_empty() && !id.is_empty() && stack != "file")
}

/// Stacks whose ids carry a card number or a server's node: their device
/// is known only from what the machine says.
const MACHINE_STACKS: [&str; 5] = ["alsa", "alsaplug", "alsapcm", "pipewire", "pulse"];

/// Stacks that are a sound server answering: one that lists nothing has not
/// answered, which says nothing about its devices.
const SERVER_STACKS: [&str; 3] = ["pipewire", "pulse", "jack"];

/// Whether `stack` is a sound server's.
pub fn is_server_stack(stack: &str) -> bool {
    SERVER_STACKS.contains(&stack)
}

/// The key of an output that needs nothing from the machine: the id itself
/// where it names the device, a provisional key where only the machine can
/// say which device it is. `None` for an output no profile is kept for.
pub fn pure_key(output: &str) -> Option<String> {
    if !routable(output) {
        return None;
    }
    if MACHINE_STACKS.contains(&stack_of(output)) {
        return Some(format!("{PROVISIONAL}{output}"));
    }
    Some(output.to_string())
}

/// The devices one listing reaches, each with its paths, in the listing's
/// order (the system default first).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inventory {
    /// Each listed output and the device it reaches.
    paths: Vec<(String, String)>,
    /// Whether every listed output could be told its device. An inventory
    /// that could not is not judged: a device it leaves out may be there.
    complete: bool,
}

impl Default for Inventory {
    fn default() -> Self {
        Self { paths: Vec::new(), complete: true }
    }
}

impl Inventory {
    /// The paths as told, and whether every listed output was.
    pub fn from_paths(paths: Vec<(String, String)>, complete: bool) -> Self {
        Self { paths, complete }
    }

    /// The outputs as listed, each keyed by [`pure_key`]: where the machine
    /// is not asked, as on a platform whose ids name their devices, or for a
    /// listing a test made.
    pub fn of_ids<'a>(outputs: impl IntoIterator<Item = &'a str>) -> Self {
        let paths = outputs.into_iter().filter_map(|output| Some((output.to_string(), pure_key(output)?))).collect();
        Self { paths, complete: true }
    }

    /// Whether every listed output was told its device.
    pub fn is_complete(&self) -> bool {
        self.complete
    }

    /// The devices present.
    pub fn keys(&self) -> BTreeSet<String> {
        self.paths.iter().map(|(_, key)| key.clone()).collect()
    }

    /// Whether the device is reached by at least one listed output.
    pub fn contains(&self, device: &str) -> bool {
        self.paths.iter().any(|(_, key)| key == device)
    }

    /// The device a listed output reaches.
    pub fn key_of(&self, output: &str) -> Option<&str> {
        self.paths.iter().find(|(path, _)| path == output).map(|(_, key)| key.as_str())
    }

    /// The output to open the device by: `preferred` if it is listed and
    /// reaches it, or another of its paths in the same stack (a card that
    /// came back with another number). `None` when its stack lists none.
    pub fn path_for(&self, device: &str, preferred: &str) -> Option<&str> {
        let paths = || self.paths.iter().filter(|(_, key)| key == device).map(|(path, _)| path.as_str());
        paths()
            .find(|path| *path == preferred)
            .or_else(|| paths().find(|path| stack_of(path) == stack_of(preferred)))
    }

    /// The first listed output that reaches another device: where a play
    /// goes when the device in use leaves.
    pub fn first_other(&self, device: &str) -> Option<&str> {
        self.paths.iter().find(|(_, key)| key != device).map(|(path, _)| path.as_str())
    }

    /// Whether the stack listed anything at all.
    pub fn stack_answered(&self, stack: &str) -> bool {
        self.paths.iter().any(|(path, _)| stack_of(path) == stack)
    }
}

/// Tells each listed output its device, keeping what a server's nodes were
/// found to be while they stay listed, so the server is asked only about a
/// node it did not list before.
#[derive(Debug, Default)]
pub struct Identifier {
    /// A node's name, and the device it reaches.
    #[cfg_attr(not(target_os = "linux"), allow(dead_code))]
    nodes: Mutex<BTreeMap<String, String>>,
}

impl Identifier {
    /// The inventory of the outputs one listing offers.
    pub fn identify<'a>(&self, outputs: impl IntoIterator<Item = &'a str>) -> Inventory {
        #[cfg(target_os = "linux")]
        {
            let mut nodes = self.nodes.lock().unwrap_or_else(|e| e.into_inner());
            linux::identify(outputs, &mut nodes, &linux::System)
        }
        #[cfg(not(target_os = "linux"))]
        {
            Inventory::of_ids(outputs)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_that_names_its_device_is_its_key_and_a_card_path_waits_for_the_machine() {
        assert_eq!(pure_key("coreaudio:uid:DAC-1").as_deref(), Some("coreaudio:uid:DAC-1"));
        assert_eq!(pure_key("wasapi:{0.0.0}.{abc}").as_deref(), Some("wasapi:{0.0.0}.{abc}"));
        assert_eq!(pure_key("alsa:hw:1,0").as_deref(), Some("path:alsa:hw:1,0"));
        assert_eq!(pure_key("pipewire:alsa_output.usb-x").as_deref(), Some("path:pipewire:alsa_output.usb-x"));
        assert_eq!(pure_key("file:capture"), None);
        assert_eq!(pure_key("nostack"), None);
        assert_eq!(pure_key(""), None);
    }

    #[test]
    fn a_device_is_opened_by_its_own_path_or_another_in_the_same_stack() {
        let inventory = Inventory::from_paths(
            vec![
                ("system:default".into(), "system:default".into()),
                ("alsa:hw:2,0".into(), "dac".into()),
                ("pipewire:dac-node".into(), "dac".into()),
                ("alsa:hw:0,0".into(), "speakers".into()),
            ],
            true,
        );
        assert_eq!(inventory.path_for("dac", "pipewire:dac-node"), Some("pipewire:dac-node"));
        // The card came back as card 2: the same stack names it.
        assert_eq!(inventory.path_for("dac", "alsa:hw:1,0"), Some("alsa:hw:2,0"));
        assert_eq!(inventory.path_for("dac", "pulse:dac-node"), None, "a stack that lists none of its paths");
        assert_eq!(inventory.first_other("dac"), Some("system:default"));
        assert_eq!(inventory.keys().len(), 3);
        assert!(inventory.stack_answered("pipewire") && !inventory.stack_answered("pulse"));
    }
}
