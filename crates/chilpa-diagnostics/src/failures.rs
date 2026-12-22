//! Why something asked of a plugin failed, for the diagnostics: the code and
//! the plugin's own words, cleaned before they are kept.
use crate::{foreign, plugins::{failed, Failure}};
use chilpa_plugin::{native::NativeError, PluginError, Reply};
use std::time::{Duration, Instant};

/// Asks, and notes the failure if there is one.
pub fn asked<T>(id: &str, operation: &str, ask: impl FnOnce() -> Result<T, NativeError>) -> Result<T, NativeError> {
    let started = Instant::now();
    let answer = ask();
    if let Err(error) = &answer { native(id, operation, error, started.elapsed()); }
    answer
}

fn native(id: &str, operation: &str, error: &NativeError, elapsed: Duration) {
    let number;
    let (code, reason, kind) = match error {
        NativeError::Rpc { code, message, data } => {
            foreign::heard(message);
            number = code.to_string();
            (number.as_str(), message.as_str(), data.as_ref().and_then(|data| data["kind"].as_str()).unwrap_or(""))
        }
        NativeError::Timeout => ("timeout", "", ""),
        NativeError::Closed => ("closed", "", ""),
        NativeError::Busy => ("busy", "", ""),
    };
    failed(id, &Failure { operation, code, reason, kind, elapsed, ..Default::default() });
}

/// The same for what went through the registry, whatever runs the plugin.
pub fn answered(id: &str, operation: &str, answer: &Result<Reply, PluginError>, started: Instant) {
    let text;
    let (code, reason) = match answer {
        Ok(Reply::Ok(_)) => return,
        Ok(Reply::Error(reason)) => { foreign::heard(reason); ("error", reason.as_str()) }
        // An operation a plugin does not have is no failure of it.
        Err(PluginError::MissingExport(_)) => return,
        Err(error) => {
            if let PluginError::Crashed(said) = error { foreign::heard(said); }
            text = error.to_string();
            ("crashed", text.as_str())
        }
    };
    failed(id, &Failure { operation, code, reason, elapsed: started.elapsed(), ..Default::default() });
}

/// What a plugin said in an answer that is no error, such as why one of its
/// rows cannot be played, when it is about to be shown as one.
pub fn said(words: &str) { foreign::heard(words); }

/// Something that failed before the plugin could answer, in Chilpa's words:
/// what a plugin said is no part of them but what was heard of it.
pub fn told(id: &str, operation: &str, code: &str, reason: &str) {
    failed(id, &Failure { operation, code, own_reason: reason, ..Default::default() });
}
