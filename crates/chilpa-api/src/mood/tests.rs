use super::*;
use chilpa_sonic::Analyzer;

#[test]
fn a_plugin_nobody_knows_any_more_is_off_and_not_on_its_way_back() {
    let plugin = Plugin(Arc::default());
    let answer = plugin.call("analysis.status", serde_json::json!({}), Duration::from_secs(1));
    assert!(matches!(answer, Err(Fault::Off)));
    assert!(matches!(chilpa_sonic::readiness(&plugin), Err(Fault::Off)));
}

#[test]
fn the_reason_a_plugin_gives_beside_its_message_says_whose_fault_it_is() {
    let told = |data: Option<Value>| fault(NativeError::Rpc { code: -32000, message: "no".into(), data });
    let because = |reason: &str| told(Some(serde_json::json!({ "reason": reason })));
    assert!(matches!(because("busy"), Fault::Refused(said) if said == "no"));
    assert!(matches!(because("audio"), Fault::Audio(said) if said == "no"));
    assert!(matches!(because("disabled"), Fault::Off));
    assert!(matches!(because("downloading"), Fault::Unready(chilpa_sonic::Readiness::Downloading(None))));
    for none in [None, Some(serde_json::json!(7)), Some(serde_json::json!({"reason": "another"}))] {
        assert!(matches!(told(none), Fault::Said(said) if said == "no"), "as one that gives no reason");
    }
    assert!(matches!(fault(NativeError::Timeout), Fault::Said(_)));
}
