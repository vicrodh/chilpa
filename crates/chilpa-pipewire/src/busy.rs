//! Who is playing to an output that would not open alone.
//!
//! An output asked for exclusively is refused while another program uses it.
//! WirePlumber's word for that is "target not found", which reads as the
//! output having gone away, and the PCM path only knew to say "another
//! program". What somebody can act on is the program's name, and the graph
//! has it. Before refusing, WirePlumber checks whether any link reaches the
//! output, into it from a player or out of its monitor to a meter or a
//! recorder; the node at the other end of each link carries its program's
//! `application.name`. `pw-dump` shows both from inside a Flatpak too.

use chilpa_audio::SinkError;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

/// How long `pw-dump` may take. It answers in about 20 ms, and it is only
/// asked after the server has just answered with a refusal, so it is up;
/// whoever opened the output is waiting.
const LOOKUP: Duration = Duration::from_millis(300);

/// Why the output `id` would not open alone: busy, with who is using it, or
/// `otherwise` when nobody is, because then the refusal had another cause.
///
/// `serial` is the `object.serial` the output was opened at before, or 0 the
/// first time. A node of the same name at another serial is not the output
/// that refused: a DAC unplugged and plugged back is a new node.
///
/// Chilpa's own streams are named like anybody else's: one of them still
/// linked to the output is the reason as much as any other program would be.
pub(crate) fn refused(id: &str, serial: u64, otherwise: String) -> SinkError {
    match super::run_for("pw-dump", &[], LOOKUP).and_then(|json| named(id, serial, &json)) {
        Some(named) => SinkError::Busy(named),
        None => SinkError::Backend(otherwise),
    }
}

/// The refusal with names in it, out of what `pw-dump` said. Nothing when
/// nobody is linked to `id`.
fn named(id: &str, serial: u64, json: &str) -> Option<String> {
    let (shown, names) = holders(id, serial, json)?;
    if names.is_empty() {
        return None;
    }
    Some(chilpa_i18n::tf(
        "{} is using \"{}\"; close it, or turn bit-perfect and exclusive mode off to share it",
        "{} are using \"{}\"; close them, or turn bit-perfect and exclusive mode off to share it",
        names.len() as i64,
        &[&names.join(", "), &shown],
    ))
}

/// What a person reads for the sink called `id` ("Fosi Audio ZH3 Analog
/// Stereo" rather than its node name), and the programs at the other end of
/// every link that reaches it: each once, in the order the graph lists the
/// links. A program with one link per channel, or one stream per tab, is
/// still one program.
fn holders(id: &str, serial: u64, json: &str) -> Option<(String, Vec<String>)> {
    let Ok(Value::Array(objects)) = serde_json::from_str::<Value>(json) else { return None };
    let of = |kind: &str| {
        let kind = format!("PipeWire:Interface:{kind}");
        objects.iter().filter(move |o| o["type"].as_str() == Some(kind.as_str()))
    };
    let props = |o: &Value| -> Value { o["info"]["props"].clone() };
    let nodes: HashMap<i64, Value> =
        of("Node").filter_map(|o| Some((o["id"].as_i64()?, props(o)))).collect();
    let clients: HashMap<i64, Value> =
        of("Client").filter_map(|o| Some((o["id"].as_i64()?, props(o)))).collect();
    let (&target, sink) = nodes.iter().find(|(_, p)| {
        p["node.name"].as_str() == Some(id)
            && p["media.class"].as_str().is_some_and(|class| class.ends_with("Sink"))
            && (serial == 0 || number(&p["object.serial"]) == Some(serial))
    })?;
    let shown = described(sink).unwrap_or(id).to_string();
    let mut names: Vec<String> = Vec::new();
    for link in of("Link") {
        let from = link["info"]["output-node-id"].as_i64();
        let to = link["info"]["input-node-id"].as_i64();
        // Into the output from a player, or out of its monitor to a reader.
        let other = match (from, to) {
            (_, Some(to)) if to == target => from,
            (Some(from), _) if from == target => to,
            _ => continue,
        };
        let Some(node) = other.and_then(|n| nodes.get(&n)) else { continue };
        let client = node["client.id"].as_i64().and_then(|c| clients.get(&c));
        if let Some(name) = program(node, client) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Some((clean(&shown), names))
}

/// A number `pw-dump` may give as a number or as text.
fn number(value: &Value) -> Option<u64> {
    value.as_u64().or_else(|| value.as_str()?.parse().ok())
}

/// The name a node gives itself for people, when it has one.
fn described(node: &Value) -> Option<&str> {
    ["node.description", "node.nick"]
        .iter()
        .find_map(|key| node[*key].as_str().filter(|text| !text.is_empty()))
}

/// What a program calls itself, from its node or else from its connection to
/// the graph, and failing that the file it runs from.
///
/// A loopback or a filter the server runs itself carries the server's name,
/// and "pipewire is using it; close it" asks for something nobody can do:
/// such a node is named by its own description instead.
fn program(node: &Value, client: Option<&Value>) -> Option<String> {
    let places = [Some(node), client];
    let name = ["application.name", "application.process.binary"]
        .iter()
        .flat_map(|key| places.iter().flatten().map(move |p| p[*key].as_str()))
        .flatten()
        .find(|name| !name.is_empty())?;
    let server = ["pipewire", "wireplumber"].iter().any(|s| name.eq_ignore_ascii_case(s));
    let name = if server {
        described(node).or(node["node.name"].as_str()).unwrap_or(name)
    } else {
        name
    };
    Some(clean(name))
}

/// A name other programs choose, made safe to show: the window shows
/// messages as rich text when they look like markup, and a name is not
/// markup.
fn clean(name: &str) -> String {
    name.replace(['<', '>'], "")
}

#[cfg(test)]
mod tests;
