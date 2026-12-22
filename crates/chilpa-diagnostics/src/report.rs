//! The diagnostics document as the text that is reviewed, copied, exported
//! and uploaded.
use crate::{helper_logs, logs::{self, Entry}, plugins::Told, redaction};
use serde_json::Value;
use std::path::Path;

/// Rows of each plugin the report carries, and of all of them together.
const FAILURES: usize = 30;
const SAID: usize = 60;
const PLUGINS: usize = 200 * 1024;

/// I use the same reviewed document for copying and exporting.
pub fn report(document: &str) -> String {
    // What the plugins said is in their sections already.
    let own: String = logs::tail(usize::MAX).iter().map(logs::line_of).collect();
    crate::gate(&format!("Chilpa diagnostics\n\n{}Session logs (redacted)\n{}", facts(document), own))
}

/// Everything but the session's lines.
pub(crate) fn facts(document: &str) -> String {
    let doc: Value = serde_json::from_str(document).unwrap_or_default();
    let mut text = String::new();
    for section in doc["sections"].as_array().into_iter().flatten() {
        text.push_str(&redaction::clean(section["title"].as_str().unwrap_or(""))); text.push('\n');
        for row in section["rows"].as_array().into_iter().flatten() {
            let runtime = row["runtime"].as_str().unwrap_or("");
            let of: fn(&str) -> String = match row["format"].as_str() { Some("version") => redaction::version, Some("name") => redaction::name, Some("device") => redaction::device, _ => redaction::clean };
            let mut line = format!("{}: {}", redaction::clean(row["label"].as_str().unwrap_or("")), of(runtime));
            if let Some(saved) = row["saved"].as_str().filter(|value| !value.is_empty()) { line.push_str(&format!(" (saved: {})", of(saved))); }
            let line = line.trim_end().to_string();
            text.push_str(&if row["format"] == "name" || row["format"] == "device" { crate::gate::named(line) } else { line });
            text.push('\n');
        }
        text.push('\n');
    }
    text.push_str(&sections(&logs::with_plugins(|plugins| (plugins.told(), Vec::new())), &chilpa_dirs::data()));
    text
}

/// A section for each plugin that was started, or that Chilpa tried to start.
fn sections(told: &[Told], data: &Path) -> String {
    if told.is_empty() { return String::new(); }
    let mut text = String::from("Plugins (redacted)\n\n");
    for plugin in told {
        let mut own = format!("Plugin {} {}\n", plugin.id, plugin.version);
        let mut rows = |title: &str, lines: Vec<String>| {
            if lines.is_empty() { return; }
            own.push_str(&format!("  {title}\n"));
            for line in lines { own.push_str(&format!("    {line}\n")); }
        };
        let last = |entries: &[Entry], most: usize| entries[entries.len().saturating_sub(most)..].iter()
            .map(|entry| format!("{} {} {}", logs::format_ts(entry.ts), entry.target, entry.message)).collect::<Vec<_>>();
        rows("Failures", last(&plugin.failures, FAILURES));
        rows("Output", last(&plugin.said, SAID));
        for tail in helper_logs::read(data, &plugin.id) { rows(tail.name, tail.lines); }
        own.push('\n');
        if text.len() + own.len() > PLUGINS { text.push_str("More plugins omitted\n\n"); break; }
        text.push_str(&own);
    }
    text
}
