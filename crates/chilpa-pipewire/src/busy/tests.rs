use super::*;

/// Trimmed from a real `pw-dump` against PipeWire 1.6.12: the DAC idle, and
/// the laptop's speakers with a player in silence on them (ProbeSilence) and
/// a meter reading their monitor (ProbeMeter), each with a link per channel.
const DUMP: &str = include_str!("pw-dump.json");

const DAC: &str = "alsa_output.usb-Fosi_Fosi_Audio_ZH3-00.analog-stereo";
const SPEAKERS: &str = "alsa_output.pci-0000_00_1f.3.analog-stereo";

/// `DUMP` with one more link, from node `from` into node `to`.
fn linked(dump: &str, from: i64, to: i64) -> String {
    let mut objects: Vec<Value> = serde_json::from_str(dump).unwrap();
    objects.push(serde_json::json!({
        "id": 900 + objects.len(), "type": "PipeWire:Interface:Link",
        "info": { "output-node-id": from, "input-node-id": to, "state": "active" }
    }));
    serde_json::to_string(&objects).unwrap()
}

/// `DUMP` with one more node.
fn with_node(dump: &str, node: Value) -> String {
    let mut objects: Vec<Value> = serde_json::from_str(dump).unwrap();
    objects.push(node);
    serde_json::to_string(&objects).unwrap()
}

#[test]
fn a_refused_output_names_who_plays_to_it_and_who_reads_its_monitor() {
    chilpa_i18n::set_language("en");
    assert_eq!(
        named(SPEAKERS, 0, DUMP).as_deref(),
        Some(
            "ProbeMeter, ProbeSilence are using \"Built-in Audio Analog Stereo\"; close them, \
             or turn bit-perfect and exclusive mode off to share it"
        )
    );
}

#[test]
fn one_program_reads_in_the_singular() {
    chilpa_i18n::set_language("en");
    let held = linked(DUMP, 92, 60);
    assert_eq!(
        named(DAC, 0, &held).as_deref(),
        Some(
            "ProbeSilence is using \"Fosi Audio ZH3 Analog Stereo\"; close it, or turn \
             bit-perfect and exclusive mode off to share it"
        )
    );
}

#[test]
fn nobody_linked_leaves_the_reason_to_the_caller() {
    assert_eq!(named(DAC, 0, DUMP), None, "the DAC has no link");
    assert_eq!(named("gone", 0, DUMP), None, "an output the graph does not list");
    assert_eq!(named(SPEAKERS, 0, &DUMP[..DUMP.len() / 2]), None, "a dump cut short");
    assert_eq!(named("ProbeSilence", 0, DUMP), None, "a stream is not an output");
}

#[test]
fn a_node_of_the_same_name_at_another_serial_is_not_the_output_that_refused() {
    assert_eq!(holders(SPEAKERS, 62, DUMP).map(|(_, names)| names.len()), Some(2));
    assert_eq!(holders(SPEAKERS, 61, DUMP), None, "plugged back in, it is a new node");
}

#[test]
fn a_program_is_named_from_its_client_when_its_node_does_not_say() {
    let quiet = with_node(
        DUMP,
        serde_json::json!({ "id": 95, "type": "PipeWire:Interface:Node", "info": { "props": {
            "node.name": "stream", "media.class": "Stream/Output/Audio", "client.id": 99 } } }),
    );
    let held = linked(&quiet, 95, 60);
    assert_eq!(holders(DAC, 0, &held).unwrap().1, vec!["ProbeSilence".to_string()]);
}

#[test]
fn a_node_the_server_runs_itself_is_named_by_its_description() {
    let loopback = with_node(
        DUMP,
        serde_json::json!({ "id": 96, "type": "PipeWire:Interface:Node", "info": { "props": {
            "node.name": "output.loopback", "node.description": "Loopback to the DAC",
            "media.class": "Stream/Output/Audio", "client.id": 33 } } }),
    );
    let held = linked(&loopback, 96, 60);
    assert_eq!(holders(DAC, 0, &held).unwrap().1, vec!["Loopback to the DAC".to_string()]);
}

#[test]
fn a_name_that_looks_like_markup_is_shown_as_text() {
    let odd = with_node(
        DUMP,
        serde_json::json!({ "id": 97, "type": "PipeWire:Interface:Node", "info": { "props": {
            "node.name": "odd", "application.name": "<b>Loud</b>",
            "media.class": "Stream/Output/Audio" } } }),
    );
    let held = linked(&odd, 97, 60);
    assert_eq!(holders(DAC, 0, &held).unwrap().1, vec!["bLoud/b".to_string()]);
}
