//! Who is playing to an output that would not open alone.
//!
//! An output asked for exclusively is refused while another program plays to
//! it. WirePlumber's word for that is "target not found", which reads as the
//! output having gone away, and the PCM path only knew to say "another
//! program". What somebody can act on is the program's name, and the graph
//! has it: what WirePlumber checks before refusing is the links into the
//! output, and each link starts at a node that carries its program's
//! `application.name`. `pw-dump` shows both from inside a Flatpak too.

use serde_json::Value;
use std::collections::HashMap;

/// What to say when the output `id` would not open alone: who is playing to
/// it, or `otherwise` when nobody is, because then the refusal had another
/// cause.
///
/// Chilpa's own streams are named like anybody else's: one of them still
/// linked to the output is the reason as much as any other program would be.
pub(crate) fn refused(id: &str, otherwise: String) -> String {
    super::run("pw-dump", &[])
        .and_then(|json| named(id, &json))
        .unwrap_or(otherwise)
}

/// The refusal with names in it, out of what `pw-dump` said. Nothing when
/// nobody is linked to `id`.
fn named(id: &str, json: &str) -> Option<String> {
    let (shown, names) = holders(id, json)?;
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
/// Stereo" rather than its node name), and the programs whose nodes are
/// linked into it: each once, in the order the graph lists the links. A
/// program with one link per channel, or one stream per tab, is still one
/// program.
fn holders(id: &str, json: &str) -> Option<(String, Vec<String>)> {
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
    let (&target, sink) = nodes.iter().find(|(_, p)| p["node.name"].as_str() == Some(id))?;
    let shown = ["node.description", "node.nick"]
        .iter()
        .find_map(|key| sink[*key].as_str().filter(|text| !text.is_empty()))
        .unwrap_or(id)
        .to_string();
    let mut names: Vec<String> = Vec::new();
    for link in of("Link") {
        if link["info"]["input-node-id"].as_i64() != Some(target) {
            continue;
        }
        let Some(node) = link["info"]["output-node-id"].as_i64().and_then(|n| nodes.get(&n)) else { continue };
        let client = node["client.id"].as_i64().and_then(|c| clients.get(&c));
        if let Some(name) = program(node, client) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    Some((shown, names))
}

/// What a program calls itself, from its node or else from its connection to
/// the graph, and failing that the file it runs from.
fn program(node: &Value, client: Option<&Value>) -> Option<String> {
    let places = [Some(node), client];
    ["application.name", "application.process.binary"]
        .iter()
        .flat_map(|key| places.iter().flatten().map(move |p| p[*key].as_str()))
        .flatten()
        .find(|name| !name.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Trimmed from `pw-dump` against PipeWire 1.6: the DAC, a browser with
    // two streams of two channels each, a player that names itself only on
    // its client, and a chat program on the laptop's speakers.
    const DUMP: &str = r#"[
  { "id": 60, "type": "PipeWire:Interface:Node", "info": { "props": {
      "node.name": "alsa_output.usb-Fosi_Fosi_Audio_ZH3-00.analog-stereo",
      "node.description": "Fosi Audio ZH3 Analog Stereo", "media.class": "Audio/Sink" } } },
  { "id": 62, "type": "PipeWire:Interface:Node", "info": { "props": {
      "node.name": "alsa_output.pci-0000_00_1f.3.analog-stereo",
      "node.description": "Built-in Audio Analog Stereo", "media.class": "Audio/Sink" } } },
  { "id": 70, "type": "PipeWire:Interface:Node", "info": { "props": {
      "node.name": "dsd-fixture", "media.class": "Audio/Sink" } } },
  { "id": 78, "type": "PipeWire:Interface:Client", "info": { "props": { "application.name": "Brave" } } },
  { "id": 79, "type": "PipeWire:Interface:Node", "info": { "props": {
      "application.name": "Brave", "client.id": 78, "media.class": "Stream/Output/Audio" } } },
  { "id": 80, "type": "PipeWire:Interface:Node", "info": { "props": {
      "application.name": "Brave", "client.id": 78, "media.class": "Stream/Output/Audio" } } },
  { "id": 85, "type": "PipeWire:Interface:Client", "info": { "props": {
      "application.name": "mpv Media Player", "application.process.binary": "mpv" } } },
  { "id": 86, "type": "PipeWire:Interface:Node", "info": { "props": {
      "client.id": 85, "media.class": "Stream/Output/Audio" } } },
  { "id": 90, "type": "PipeWire:Interface:Node", "info": { "props": {
      "application.name": "Slack", "media.class": "Stream/Output/Audio" } } },
  { "id": 94, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 79, "input-node-id": 60, "state": "active" } },
  { "id": 95, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 79, "input-node-id": 60, "state": "active" } },
  { "id": 96, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 80, "input-node-id": 60, "state": "paused" } },
  { "id": 97, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 86, "input-node-id": 60, "state": "active" } },
  { "id": 98, "type": "PipeWire:Interface:Link", "info": { "output-node-id": 90, "input-node-id": 62, "state": "active" } }
]"#;

    const DAC: &str = "alsa_output.usb-Fosi_Fosi_Audio_ZH3-00.analog-stereo";

    #[test]
    fn a_refused_output_names_the_programs_playing_to_it() {
        chilpa_i18n::set_language("en");
        assert_eq!(
            named(DAC, DUMP).as_deref(),
            Some(
                "Brave, mpv Media Player are using \"Fosi Audio ZH3 Analog Stereo\"; close them, \
                 or turn bit-perfect and exclusive mode off to share it"
            )
        );
    }

    #[test]
    fn one_program_reads_in_the_singular() {
        chilpa_i18n::set_language("en");
        assert_eq!(
            named("alsa_output.pci-0000_00_1f.3.analog-stereo", DUMP).as_deref(),
            Some(
                "Slack is using \"Built-in Audio Analog Stereo\"; close it, or turn bit-perfect \
                 and exclusive mode off to share it"
            )
        );
    }

    #[test]
    fn nobody_linked_leaves_the_reason_to_the_caller() {
        assert_eq!(named("dsd-fixture", DUMP), None, "an output with no links into it");
        assert_eq!(named("gone", DUMP), None, "an output the graph does not list");
        assert_eq!(named(DAC, "not json"), None, "a dump cut short");
    }

    #[test]
    fn a_sink_without_a_description_is_shown_by_its_name() {
        let held = DUMP.replace(r#""output-node-id": 90, "input-node-id": 62"#, r#""output-node-id": 90, "input-node-id": 70"#);
        assert_eq!(holders("dsd-fixture", &held), Some(("dsd-fixture".to_string(), vec!["Slack".to_string()])));
    }
}
