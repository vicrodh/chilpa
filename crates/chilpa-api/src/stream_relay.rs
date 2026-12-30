//! The plugin host as `chilpa-stream-relay` needs it: the relay itself, and
//! what it reads and answers, are that crate's.

pub(crate) use chilpa_stream_relay::{forced, Relay, CHANNEL};

use crate::natives::Natives;
use chilpa_plugin::native::NativeError;
use serde_json::Value;
use std::sync::Arc;
use std::time::Duration;

impl chilpa_stream_relay::Plugins for Natives {
    fn reaches_loopback(&self) -> bool {
        Natives::reaches_loopback(self)
    }

    fn companion_port(&self, plugin: &str) -> Option<u16> {
        Natives::companion_port(self, plugin)
    }

    fn reads_streams(&self, plugin: &str) -> bool {
        Natives::reads_streams(self, plugin)
    }

    fn ask(self: &Arc<Self>, plugin: &str, method: &str, params: Value, within: Duration) -> Result<Value, NativeError> {
        self.call_raw(plugin, method, params, within)
    }
}

/// The address the engine is handed for one a plugin resolved: the same,
/// unless the plugin serves it where Chilpa cannot connect.
pub(crate) fn playable(natives: &Arc<Natives>, plugin: &str, url: &str) -> Result<String, String> {
    chilpa_stream_relay::playable(&natives.relay, natives, plugin, url)
}

#[cfg(all(test, any(target_os = "linux", target_os = "macos")))]
mod tests;
