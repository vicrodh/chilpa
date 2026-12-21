//! Linux: a card's identity out of `/proc/asound` and sysfs, and a sound
//! server's node mapped to its card through the properties `pactl` lists.

use super::{pure_key, routable, stack_of, Inventory};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::time::{Duration, Instant};

/// What the machine says about its cards and its sound server's sinks.
pub(super) trait Machine {
    /// `/proc/asound/cards`.
    fn cards(&self) -> Option<String>;
    /// The card's USB vendor:product, `/proc/asound/card<N>/usbid`.
    fn usb_id(&self, card: u32) -> Option<String>;
    /// The USB device's serial, where it gives one.
    fn serial(&self, card: u32) -> Option<String>;
    /// `pactl list sinks`, in the C locale.
    fn sinks(&self) -> Option<String>;
}

/// This machine.
pub(super) struct System;

impl Machine for System {
    fn cards(&self) -> Option<String> {
        small(&chilpa_dirs::sound_cards().join("cards"), 16 * 1024)
    }

    fn usb_id(&self, card: u32) -> Option<String> {
        small(&chilpa_dirs::sound_cards().join(format!("card{card}")).join("usbid"), 64)
    }

    fn serial(&self, card: u32) -> Option<String> {
        // The card's `device` is the USB interface; its parent is the USB
        // device, which carries `serial` when the maker wrote one.
        let interface = std::fs::canonicalize(chilpa_dirs::sound_devices().join(format!("card{card}")).join("device")).ok()?;
        small(&interface.parent()?.join("serial"), 256)
    }

    fn sinks(&self) -> Option<String> {
        pactl_sinks()
    }
}

/// A small file, read up to `most` bytes.
fn small(path: &std::path::Path, most: u64) -> Option<String> {
    let mut text = String::new();
    std::fs::File::open(path).ok()?.take(most).read_to_string(&mut text).ok()?;
    Some(text)
}

/// How long `pactl` may take, and how much of its answer is kept: the same
/// bounds the sound server's own listing keeps (`chilpa-pipewire`, `run_for`
/// and `MOST_BYTES`).
const PATIENCE: Duration = Duration::from_secs(2);
const MOST_BYTES: u64 = 1 << 20;

/// `pactl list sinks` in the C locale, whose field names are what is read.
/// Killed past [`PATIENCE`]; read while it runs, so a long answer does not
/// wait on a full pipe.
fn pactl_sinks() -> Option<String> {
    let mut child = std::process::Command::new("pactl")
        .args(["list", "sinks"])
        .env("LC_ALL", "C")
        .env("LANGUAGE", "C")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        (&mut stdout).take(MOST_BYTES).read_to_end(&mut bytes).ok()?;
        let _ = std::io::copy(&mut stdout, &mut std::io::sink());
        Some(String::from_utf8_lossy(&bytes).into_owned())
    });
    let deadline = Instant::now() + PATIENCE;
    let finished = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.success(),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break false;
            }
        }
    };
    let text = reader.join().ok().flatten();
    text.filter(|_| finished)
}

/// One card as the machine names it.
struct Card {
    index: u32,
    id: String,
    usb: Option<String>,
    serial: Option<String>,
}

/// The cards of `/proc/asound/cards`: " 1 [ZH3            ]: USB-Audio - ...".
fn card_ids(text: &str) -> Vec<(u32, String)> {
    text.lines()
        .filter_map(|line| {
            let (number, rest) = line.trim_start().split_once(' ')?;
            let index = number.parse().ok()?;
            let id = rest.trim_start().strip_prefix('[')?.split_once(']')?.0.trim();
            (!id.is_empty()).then(|| (index, id.to_string()))
        })
        .collect()
}

/// `152a:889b`, and nothing else.
fn usb_id(text: &str) -> Option<String> {
    let text = text.trim();
    let (vendor, product) = text.split_once(':')?;
    let hex = |part: &str| part.len() == 4 && part.bytes().all(|b| b.is_ascii_hexdigit());
    (hex(vendor) && hex(product)).then(|| text.to_ascii_lowercase())
}

/// A serial as a key can carry it: printable, without the key's own
/// separators, and short.
fn serial(text: &str) -> Option<String> {
    let serial: String = text.trim().chars().filter(|c| c.is_ascii_graphic() && !matches!(c, ';' | ',' | '=')).take(64).collect();
    (!serial.is_empty()).then_some(serial)
}

fn cards(machine: &impl Machine) -> Vec<Card> {
    card_ids(&machine.cards().unwrap_or_default())
        .into_iter()
        .map(|(index, id)| {
            let usb = machine.usb_id(index).as_deref().and_then(usb_id);
            let serial = usb.as_ref().and_then(|_| machine.serial(index)).as_deref().and_then(serial);
            Card { index, id, usb, serial }
        })
        .collect()
}

/// A card id without the `_1` the kernel adds to the second card with the
/// same name. Dropped only where a serial tells the units apart: without
/// one, two identical cards stay two devices by their ids.
fn base_id(id: &str) -> &str {
    match id.rsplit_once('_') {
        Some((base, number)) if !base.is_empty() && !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()) => base,
        _ => id,
    }
}

/// The key of one playback device of a card.
fn card_key(card: &Card, device: u32) -> String {
    let id = if card.serial.is_some() { base_id(&card.id) } else { card.id.as_str() };
    let mut key = format!("hw:CARD={id},DEV={device}");
    if let Some(usb) = &card.usb {
        key.push_str(";usb=");
        key.push_str(usb);
    }
    if let Some(serial) = &card.serial {
        key.push_str(";serial=");
        key.push_str(serial);
    }
    key
}

/// What a sink's properties say about its card.
#[derive(Default)]
struct Sink {
    card: Option<u32>,
    device: Option<u32>,
}

/// `key = "value"` on a property line, for exactly that key.
fn property<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    Some(line.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim().trim_matches('"'))
}

/// Each sink of `pactl list sinks` by its name.
fn sinks(text: &str) -> BTreeMap<String, Sink> {
    let mut found = BTreeMap::new();
    let mut name: Option<String> = None;
    let mut sink = Sink::default();
    for line in text.lines().map(str::trim) {
        if line.starts_with("Sink #") {
            if let Some(name) = name.take() {
                found.insert(name, std::mem::take(&mut sink));
            }
            sink = Sink::default();
        } else if let Some(value) = line.strip_prefix("Name:") {
            name = Some(value.trim().to_string());
        } else if let Some(value) = property(line, "alsa.card").or_else(|| property(line, "api.alsa.pcm.card")) {
            sink.card = sink.card.or(value.parse().ok());
        } else if let Some(value) = property(line, "alsa.device").or_else(|| property(line, "api.alsa.pcm.device")) {
            sink.device = sink.device.or(value.parse().ok());
        }
    }
    if let Some(name) = name {
        found.insert(name, sink);
    }
    found
}

/// The device a node reaches: its card's, or the node itself for one that
/// is no card (a wireless or network sink). `None` while its card is not
/// listed.
fn node_key(name: &str, sink: &Sink, cards: &[Card]) -> Option<String> {
    match sink.card {
        Some(index) => cards.iter().find(|card| card.index == index).map(|card| card_key(card, sink.device.unwrap_or(0))),
        None => Some(format!("node:{name}")),
    }
}

/// A server's node name out of its output id.
fn node_of(output: &str) -> Option<&str> {
    matches!(stack_of(output), "pipewire" | "pulse").then(|| output.split_once(':').map(|(_, name)| name)).flatten()
}

/// `alsa:hw:1,0` and `alsaplug:plughw:1,0`: card and device.
fn card_and_device(output: &str) -> Option<(u32, u32)> {
    let (_, path) = output.split_once(':')?;
    let numbers = path.strip_prefix("hw:").or_else(|| path.strip_prefix("plughw:"))?;
    let (card, device) = numbers.split_once(',')?;
    Some((card.parse().ok()?, device.parse().ok()?))
}

/// `alsapcm:sysdefault:CARD=1`: the card, by number or by id, and its first device.
/// `None` for another form; `Some(None)` for a card not listed.
fn sysdefault_card<'a>(output: &str, cards: &'a [Card]) -> Option<Option<&'a Card>> {
    let name = output.split_once(':')?.1.strip_prefix("sysdefault:CARD=")?;
    let name = name.split(',').next()?;
    let card = match name.parse::<u32>() {
        Ok(index) => cards.iter().find(|card| card.index == index),
        Err(_) => cards.iter().find(|card| card.id == name),
    };
    Some(card)
}

pub(super) fn identify<'a>(
    outputs: impl IntoIterator<Item = &'a str>,
    nodes: &mut BTreeMap<String, String>,
    machine: &impl Machine,
) -> Inventory {
    let outputs: Vec<&str> = outputs.into_iter().filter(|output| routable(output)).collect();
    let wants_cards = outputs.iter().any(|output| matches!(stack_of(output), "alsa" | "alsaplug" | "alsapcm" | "pipewire" | "pulse"));
    let cards = if wants_cards { cards(machine) } else { Vec::new() };
    // A node is asked about once while it stays listed; one that left and
    // came back is asked again.
    let listed: BTreeSet<&str> = outputs.iter().filter_map(|output| node_of(output)).collect();
    nodes.retain(|name, _| listed.contains(name.as_str()));
    let mut complete = true;
    let unknown: Vec<&str> = listed.iter().copied().filter(|name| !nodes.contains_key(*name)).collect();
    if !unknown.is_empty() {
        let found = machine.sinks().map(|text| sinks(&text));
        for name in unknown {
            match found.as_ref().and_then(|found| found.get(name)).and_then(|sink| node_key(name, sink, &cards)) {
                Some(key) => {
                    nodes.insert(name.to_string(), key);
                }
                None => complete = false,
            }
        }
    }
    let mut paths = Vec::with_capacity(outputs.len());
    for output in outputs {
        let key = match stack_of(output) {
            // Another form (`alsa:default`) names no card: it is its own device.
            "alsa" | "alsaplug" => match card_and_device(output) {
                Some((index, device)) => cards.iter().find(|card| card.index == index).map(|card| card_key(card, device)),
                None => Some(output.to_string()),
            },
            "alsapcm" => match sysdefault_card(output, &cards) {
                Some(card) => card.map(|card| card_key(card, 0)),
                None => Some(output.to_string()),
            },
            "pipewire" | "pulse" => node_of(output).and_then(|name| nodes.get(name).cloned()),
            _ => pure_key(output),
        };
        match key {
            Some(key) => paths.push((output.to_string(), key)),
            None => complete = false,
        }
    }
    Inventory::from_paths(paths, complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// A machine as a test describes it.
    #[derive(Default)]
    struct Fixture {
        cards: String,
        usb: BTreeMap<u32, String>,
        serial: BTreeMap<u32, String>,
        sinks: Option<String>,
        asked: Cell<usize>,
    }

    impl Machine for Fixture {
        fn cards(&self) -> Option<String> {
            Some(self.cards.clone())
        }
        fn usb_id(&self, card: u32) -> Option<String> {
            self.usb.get(&card).cloned()
        }
        fn serial(&self, card: u32) -> Option<String> {
            self.serial.get(&card).cloned()
        }
        fn sinks(&self) -> Option<String> {
            self.asked.set(self.asked.get() + 1);
            self.sinks.clone()
        }
    }

    const DAC_USB: &str = "1234:5678";
    const HEADSET_USB: &str = "0d8c:0014";

    fn sink(number: u32, name: &str, card: Option<u32>) -> String {
        let alsa = card.map(|card| format!("\t\talsa.card = \"{card}\"\n\t\talsa.card_name = \"Card {card}\"\n\t\talsa.device = \"0\"\n")).unwrap_or_default();
        format!("Sink #{number}\n\tState: SUSPENDED\n\tName: {name}\n\tDescription: {name}\n\tProperties:\n{alsa}\t\tnode.name = \"{name}\"\n")
    }

    /// The speakers as card 0, and a USB DAC as card 1 with its node.
    fn with_dac() -> Fixture {
        Fixture {
            cards: " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n                      HDA Intel PCH at 0x1 irq 1\n 1 [DAC            ]: USB-Audio - USB DAC\n                      Maker USB DAC at usb-1, high speed\n".into(),
            usb: [(1, format!("{DAC_USB}\n"))].into(),
            sinks: Some(sink(57, "alsa_output.usb-Maker_USB_DAC-00.analog-stereo", Some(1)) + &sink(58, "alsa_output.pci-0000_00_1f.3.analog-stereo", Some(0)) + &sink(60, "bluez_output.00_11_22_33_44_55.1", None)),
            ..Fixture::default()
        }
    }

    #[test]
    fn one_dac_seen_through_five_paths_is_one_device() {
        let machine = with_dac();
        let mut nodes = BTreeMap::new();
        let inventory = identify(
            [
                "system:default",
                "alsa:hw:0,0",
                "alsa:hw:1,0",
                "alsaplug:plughw:1,0",
                "alsapcm:sysdefault:CARD=1",
                "pipewire:alsa_output.usb-Maker_USB_DAC-00.analog-stereo",
                "pulse:alsa_output.usb-Maker_USB_DAC-00.analog-stereo",
                "pipewire:bluez_output.00_11_22_33_44_55.1",
                "file:capture",
            ],
            &mut nodes,
            &machine,
        );
        assert!(inventory.is_complete());
        let dac = inventory.key_of("alsa:hw:1,0").unwrap().to_string();
        assert_eq!(dac, format!("hw:CARD=DAC,DEV=0;usb={DAC_USB}"));
        for path in ["alsaplug:plughw:1,0", "alsapcm:sysdefault:CARD=1", "pipewire:alsa_output.usb-Maker_USB_DAC-00.analog-stereo", "pulse:alsa_output.usb-Maker_USB_DAC-00.analog-stereo"] {
            assert_eq!(inventory.key_of(path), Some(dac.as_str()), "{path} is another device");
        }
        assert_eq!(inventory.key_of("alsa:hw:0,0"), Some("hw:CARD=PCH,DEV=0"));
        assert_eq!(inventory.key_of("pipewire:bluez_output.00_11_22_33_44_55.1"), Some("node:bluez_output.00_11_22_33_44_55.1"));
        assert_eq!(inventory.key_of("file:capture"), None);
        assert_eq!(inventory.keys().len(), 4, "system default, speakers, DAC and the wireless sink");
    }

    #[test]
    fn a_card_renumbered_after_an_unplug_is_not_taken_for_the_dac() {
        let mut nodes = BTreeMap::new();
        let before = identify(["alsa:hw:1,0"], &mut nodes, &with_dac());
        // The DAC left, and a headset took card 1.
        let headset = Fixture {
            cards: " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n 1 [Headset        ]: USB-Audio - USB Headset\n".into(),
            usb: [(1, HEADSET_USB.to_string())].into(),
            ..Fixture::default()
        };
        let after = identify(["alsa:hw:1,0"], &mut nodes, &headset);
        assert_ne!(before.key_of("alsa:hw:1,0"), after.key_of("alsa:hw:1,0"), "the headset was taken for the DAC");
        // The DAC back as card 2 is the DAC.
        let back = Fixture {
            cards: " 0 [PCH            ]: HDA-Intel - HDA Intel PCH\n 1 [Headset        ]: USB-Audio - USB Headset\n 2 [DAC            ]: USB-Audio - USB DAC\n".into(),
            usb: [(1, HEADSET_USB.to_string()), (2, DAC_USB.to_string())].into(),
            ..Fixture::default()
        };
        let returned = identify(["alsa:hw:2,0"], &mut nodes, &back);
        assert_eq!(before.key_of("alsa:hw:1,0"), returned.key_of("alsa:hw:2,0"));
    }

    #[test]
    fn two_units_of_one_model_are_told_apart_by_serial_or_by_their_ids() {
        let mut nodes = BTreeMap::new();
        let cards = " 1 [DAC            ]: USB-Audio - USB DAC\n 2 [DAC_1          ]: USB-Audio - USB DAC\n";
        let usb: BTreeMap<u32, String> = [(1, DAC_USB.to_string()), (2, DAC_USB.to_string())].into();
        let without = Fixture { cards: cards.into(), usb: usb.clone(), ..Fixture::default() };
        let inventory = identify(["alsa:hw:1,0", "alsa:hw:2,0"], &mut nodes, &without);
        assert_eq!(inventory.keys().len(), 2, "two units became one device");
        // With serials, the kernel's order of arrival no longer matters.
        let with = |first: &str, second: &str| Fixture {
            cards: cards.into(),
            usb: usb.clone(),
            serial: [(1, first.to_string()), (2, second.to_string())].into(),
            ..Fixture::default()
        };
        let one = identify(["alsa:hw:1,0", "alsa:hw:2,0"], &mut nodes, &with("A1", "B2"));
        let swapped = identify(["alsa:hw:1,0", "alsa:hw:2,0"], &mut nodes, &with("B2", "A1"));
        assert_eq!(one.key_of("alsa:hw:1,0"), swapped.key_of("alsa:hw:2,0"));
        assert_eq!(one.key_of("alsa:hw:1,0"), Some("hw:CARD=DAC,DEV=0;usb=1234:5678;serial=A1"));
    }

    #[test]
    fn the_server_is_asked_about_a_node_once_while_it_stays_listed() {
        let machine = with_dac();
        let mut nodes = BTreeMap::new();
        let node = "pipewire:alsa_output.usb-Maker_USB_DAC-00.analog-stereo";
        identify(["alsa:hw:1,0", node], &mut nodes, &machine);
        identify(["alsa:hw:1,0", node], &mut nodes, &machine);
        assert_eq!(machine.asked.get(), 1, "a node already known was asked about again");
        // Gone, as when a card is taken from the server, and back.
        let inventory = identify(["alsa:hw:1,0"], &mut nodes, &machine);
        assert!(inventory.contains("hw:CARD=DAC,DEV=0;usb=1234:5678"), "the DAC left with its node");
        identify(["alsa:hw:1,0", node], &mut nodes, &machine);
        assert_eq!(machine.asked.get(), 2);
    }

    #[test]
    fn a_node_the_server_does_not_describe_leaves_the_listing_unjudged() {
        let machine = Fixture { sinks: None, ..with_dac() };
        let mut nodes = BTreeMap::new();
        let inventory = identify(["alsa:hw:1,0", "pipewire:alsa_output.usb-Maker_USB_DAC-00.analog-stereo"], &mut nodes, &machine);
        assert!(!inventory.is_complete());
        // A card number the machine no longer lists, between two readings.
        let inventory = identify(["alsa:hw:7,0"], &mut nodes, &with_dac());
        assert!(!inventory.is_complete());
    }
}
