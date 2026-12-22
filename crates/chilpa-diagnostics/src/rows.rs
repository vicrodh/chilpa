//! One row of the diagnostics document, cleaned by what its value is.
use crate::redaction;
use serde_json::{json, Value};

const LONGEST: usize = 4096;

fn typed(label: &str, saved: &str, runtime: &str, clean: fn(&str) -> String) -> Value {
    let short = |text: &str| clean(text).chars().take(LONGEST).collect::<String>();
    json!({"label": chilpa_i18n::t(label), "saved": short(saved), "runtime": if runtime.is_empty() { chilpa_i18n::t("Not reported") } else { short(runtime) }, "status": "info"})
}

/// A value of any kind. `comparable` when both say the same thing, so that a
/// difference between them means something.
pub fn row(label: &str, saved: &str, runtime: &str, comparable: bool) -> Value {
    let mut value = typed(label, saved, runtime, redaction::clean);
    if comparable && !runtime.is_empty() && !saved.is_empty() { value["status"] = json!(if saved == runtime { "match" } else { "different" }); }
    value
}

/// The version of a library, whose numbers are no address.
pub fn version_row(label: &str, runtime: &str) -> Value {
    let mut value = typed(label, "", runtime, redaction::version);
    value["format"] = json!("version");
    value
}

/// The device something plays on.
pub fn device_row(label: &str, saved: &str, runtime: &str) -> Value {
    let mut value = typed(label, saved, runtime, redaction::device);
    value["format"] = json!("device");
    value
}

/// What is playing, or its quality.
pub fn name_row(label: &str, saved: &str, runtime: &str) -> Value {
    let mut value = typed(label, saved, runtime, redaction::name);
    value["format"] = json!("name");
    value
}
