//! Per-device output profile and option key allowlist.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Exclusive access toggle key stored in settings and device profiles.
pub const OPTION_EXCLUSIVE: &str = "audio.exclusive";

/// Sound-server card reservation toggle key.
pub const OPTION_RESERVE: &str = "audio.reserve";

/// PipeWire graph sample-rate forcing toggle key.
pub const OPTION_FORCE_RATE: &str = "audio.forceRate";

/// DSD output mode key (`native`, `dop`, `pcm`).
pub const OPTION_DSD_MODE: &str = "audio.dsdMode";

/// The exact set of per-device audio option keys a profile may store.
pub const ALLOWED_OPTION_KEYS: &[&str] = &[
    OPTION_EXCLUSIVE,
    OPTION_RESERVE,
    OPTION_FORCE_RATE,
    OPTION_DSD_MODE,
];

/// What a device plays with when nothing was saved for it: shared with
/// other programs, at the sound server's own rate, its card left to the
/// sound server, and DSD converted to PCM, which every device plays.
/// Exclusive access, a forced rate or native DSD chosen for one DAC can
/// fail on another device.
pub const SAFE_OPTIONS: [(&str, &str); 4] = [
    (OPTION_EXCLUSIVE, "false"),
    (OPTION_RESERVE, "false"),
    (OPTION_FORCE_RATE, "false"),
    (OPTION_DSD_MODE, "pcm"),
];

/// The options to put in force when the router moves to a device: the
/// ones saved for it, and the safe value of each option it has none for.
/// A device with no profile gets [`SAFE_OPTIONS`] whole, never the options
/// of the device it moves from.
pub fn options_for_route(saved: Option<&BTreeMap<String, String>>) -> BTreeMap<String, String> {
    let mut options: BTreeMap<String, String> =
        SAFE_OPTIONS.iter().map(|(key, value)| ((*key).to_string(), (*value).to_string())).collect();
    if let Some(saved) = saved {
        options.extend(sanitize_options(saved.clone()));
    }
    options
}

/// Returns whether `key` is one of the supported per-device audio option keys.
pub fn is_allowed_option_key(key: &str) -> bool {
    ALLOWED_OPTION_KEYS.contains(&key)
}

/// Keeps only supported per-device audio option keys from `options`.
pub fn sanitize_options(options: BTreeMap<String, String>) -> BTreeMap<String, String> {
    options
        .into_iter()
        .filter(|(key, _)| is_allowed_option_key(key))
        .collect()
}

/// Extracts the bare device key after the stack prefix in `<stack>:<id>`.
pub fn device_key_from_output_id(output_id: &str) -> Option<&str> {
    let (stack, key) = output_id.split_once(':')?;
    if stack.is_empty() || key.is_empty() {
        return None;
    }
    Some(key)
}

/// Remembered routing configuration for a single audio output device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Profile {
    /// Stable device key (the part after the stack, e.g. PipeWire `node.name`,
    /// CoreAudio UID, WASAPI endpoint GUID, or ALSA card name).
    pub device_key: String,
    /// Full `<stack>:<id>` output identifier as stored in `Settings::output`.
    pub output_id: String,
    /// Per-device audio options restricted to [`ALLOWED_OPTION_KEYS`].
    #[serde(default)]
    pub options: BTreeMap<String, String>,
}

impl Profile {
    /// Creates a profile and strips any unsupported option keys.
    pub fn new(
        device_key: impl Into<String>,
        output_id: impl Into<String>,
        options: BTreeMap<String, String>,
    ) -> Self {
        Self {
            device_key: device_key.into(),
            output_id: output_id.into(),
            options: sanitize_options(options),
        }
    }

    /// Sets one per-device option if `key` is allowed; ignores unknown keys.
    pub fn set_option(&mut self, key: impl Into<String>, value: impl Into<String>) -> bool {
        let key = key.into();
        if !is_allowed_option_key(&key) {
            return false;
        }
        self.options.insert(key, value.into());
        true
    }

    /// The profile of an output as it is chosen now: its device and the
    /// options in force, each read with `read`. An option `read` has no
    /// value for is left out, and routing to the device later puts its safe
    /// value in force ([`options_for_route`]). `None` for an id that names
    /// no stack or no device.
    pub fn from_choice(output_id: &str, read: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let device_key = device_key_from_output_id(output_id)?;
        let options = ALLOWED_OPTION_KEYS
            .iter()
            .filter_map(|key| read(key).map(|value| ((*key).to_string(), value)))
            .collect();
        Some(Self::new(device_key, output_id, options))
    }

    /// Builder-style helper to attach an allowed per-device option.
    pub fn with_option(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.set_option(key, value);
        self
    }

    /// Returns a copy with unsupported option keys removed.
    pub(crate) fn sanitized(mut self) -> Self {
        self.options = sanitize_options(self.options);
        self
    }

    /// Returns whether this profile carries non-empty device and output identifiers.
    pub(crate) fn is_valid(&self) -> bool {
        !self.device_key.trim().is_empty() && !self.output_id.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_option_keys_are_kept_and_unknown_keys_are_dropped() {
        let mut raw = BTreeMap::new();
        raw.insert(OPTION_EXCLUSIVE.into(), "true".into());
        raw.insert(OPTION_RESERVE.into(), "true".into());
        raw.insert(OPTION_FORCE_RATE.into(), "false".into());
        raw.insert(OPTION_DSD_MODE.into(), "native".into());
        raw.insert("audio.lockDevice".into(), "true".into());
        raw.insert("audio.unknown".into(), "42".into());

        let profile = Profile::new("dac-usb", "alsa:hw:1,0", raw);
        assert_eq!(profile.options.len(), 4);
        assert_eq!(profile.options.get(OPTION_EXCLUSIVE).map(String::as_str), Some("true"));
        assert_eq!(profile.options.get(OPTION_RESERVE).map(String::as_str), Some("true"));
        assert_eq!(profile.options.get(OPTION_FORCE_RATE).map(String::as_str), Some("false"));
        assert_eq!(profile.options.get(OPTION_DSD_MODE).map(String::as_str), Some("native"));
        assert!(!profile.options.contains_key("audio.lockDevice"));
        assert!(!profile.options.contains_key("audio.unknown"));
    }

    #[test]
    fn set_option_rejects_unknown_keys() {
        let mut profile = Profile::new("dac-usb", "pipewire:alsa_output.usb-dac", BTreeMap::new());
        assert!(profile.set_option(OPTION_FORCE_RATE, "true"));
        assert!(!profile.set_option("audio.invented", "1"));
        assert_eq!(profile.options.len(), 1);
        assert_eq!(profile.options.get(OPTION_FORCE_RATE).map(String::as_str), Some("true"));
    }

    #[test]
    fn a_choice_carries_the_options_in_force_and_nothing_unset() {
        let settings: BTreeMap<&str, &str> =
            [(OPTION_EXCLUSIVE, "true"), (OPTION_DSD_MODE, "native"), ("audio.lockDevice", "true")].into();
        let read = |key: &str| settings.get(key).map(|value| (*value).to_string());
        let profile = Profile::from_choice("alsa:hw:1,0", read).unwrap();
        assert_eq!(profile.device_key, "hw:1,0");
        assert_eq!(profile.output_id, "alsa:hw:1,0");
        let options: Vec<(&str, &str)> = profile.options.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(options, [(OPTION_DSD_MODE, "native"), (OPTION_EXCLUSIVE, "true")]);
        assert!(Profile::from_choice("no-stack", read).is_none());
    }

    #[test]
    fn a_route_to_a_device_with_no_profile_puts_safe_options_in_force() {
        let safe: Vec<(&str, &str)> = SAFE_OPTIONS.to_vec();
        let none = options_for_route(None);
        let none: Vec<(&str, &str)> = none.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        assert_eq!(none.len(), ALLOWED_OPTION_KEYS.len(), "an option was left as the last device had it");
        for pair in &safe {
            assert!(none.contains(pair), "{pair:?} is not in force");
        }
        // A saved option wins, and one never saved gets its safe value.
        let saved: BTreeMap<String, String> =
            [(OPTION_EXCLUSIVE.to_string(), "true".to_string()), ("audio.unknown".to_string(), "1".to_string())].into();
        let routed = options_for_route(Some(&saved));
        assert_eq!(routed.get(OPTION_EXCLUSIVE).map(String::as_str), Some("true"));
        assert_eq!(routed.get(OPTION_FORCE_RATE).map(String::as_str), Some("false"));
        assert_eq!(routed.get(OPTION_DSD_MODE).map(String::as_str), Some("pcm"));
        assert!(!routed.contains_key("audio.unknown"));
    }

    #[test]
    fn device_key_is_split_after_the_stack_prefix() {
        assert_eq!(
            device_key_from_output_id("pipewire:alsa_output.usb-dac"),
            Some("alsa_output.usb-dac")
        );
        assert_eq!(device_key_from_output_id("coreaudio:uid:USB-DAC-01"), Some("uid:USB-DAC-01"));
        assert_eq!(device_key_from_output_id("wasapi:{0.0.0.00000000}.{abc}"), Some("{0.0.0.00000000}.{abc}"));
        assert_eq!(device_key_from_output_id("no-colon"), None);
        assert_eq!(device_key_from_output_id("pipewire:"), None);
        assert_eq!(device_key_from_output_id(":missing-stack"), None);
    }
}
