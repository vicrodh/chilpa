//! The diagnostics document as the text that is reviewed, copied and exported.
use super::redaction;
use serde_json::Value;

/// I use the same reviewed document for copying and exporting.
pub fn report(document: &str) -> String {
    let doc: Value=serde_json::from_str(document).unwrap_or_default();
    let mut text=String::from("Chilpa diagnostics\n\n");
    for section in doc["sections"].as_array().into_iter().flatten() {
        text.push_str(&redaction::clean(section["title"].as_str().unwrap_or(""))); text.push('\n');
        for row in section["rows"].as_array().into_iter().flatten() {
            let runtime = row["runtime"].as_str().unwrap_or("");
            let runtime = if row["format"] == "version" { redaction::version(runtime) } else { redaction::clean(runtime) };
            text.push_str(&format!("{}: {}",redaction::clean(row["label"].as_str().unwrap_or("")),runtime));
            if let Some(saved)=row["saved"].as_str().filter(|value| !value.is_empty()) { text.push_str(&format!(" (saved: {})", redaction::clean(saved))); }
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str("Session logs (redacted)\n"); text.push_str(&super::logs::export()); text
}
