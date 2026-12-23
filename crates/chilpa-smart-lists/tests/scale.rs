//! What a set of rules costs on fifty thousand tracks. The ceilings are
//! generous: they catch a rule that walks the library once per track, not a
//! slow machine.

use chilpa_smart_lists::{document, eval, evaluate, from_json, starter_presets, MAX_EVALUATED_TRACKS};
use std::time::{Duration, Instant};

#[path = "../../chilpa-library/tests/support/scale.rs"]
mod fixture;
use fixture::{large_library, TRACKS};

fn within<T>(name: &str, ceiling: Duration, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let made = work();
    let took = start.elapsed();
    eprintln!("{name}: {took:?}");
    assert!(took <= ceiling, "{name} took {took:?}, the ceiling is {ceiling:?}");
    made
}

#[test]
fn rules_over_fifty_thousand_tracks_do_not_crawl() {
    let lib = large_library();
    lib.connection().execute("INSERT INTO audio_features(track_id, analyzer, version, bpm, analyzed_at) SELECT id, 'chilpa', 1, 50 + id % 100, 1 FROM tracks", []).unwrap();
    let now = eval::now();
    let ceiling = Duration::from_millis(2_500);

    for preset in starter_presets() {
        let chosen = within(preset.key, ceiling, || evaluate(&lib, &preset.definition, now).unwrap());
        assert!(chosen.ids.len() <= MAX_EVALUATED_TRACKS as usize, "{}", preset.key);
    }

    let whole = from_json(r#"{"version":1,"root":{"match_mode":"all","rules":[]}}"#).unwrap();
    assert_eq!(within("counting everything", ceiling, || eval::count_matching(&lib, &whole, now).unwrap()), TRACKS as usize);

    let wide = r#"{"version":1,"root":{"match_mode":"all","rules":[
        {"kind":"group","match_mode":"any","rules":[
            {"kind":"condition","field":"title","op":"contains","value":{"type":"text","value":"a"}},
            {"kind":"condition","field":"genre","op":"is","value":{"type":"text","value":"Jazz"}}]},
        {"kind":"group","match_mode":"none","rules":[
            {"kind":"condition","field":"play_count","op":"gt","value":{"type":"int","value":1000}}]}]},
        "sort":{"field":"random","direction":"asc"},"limit":{"kind":{"type":"tracks","value":500},"max_per_artist":2}}"#;
    let rules = from_json(wide).unwrap();
    within("groups, chance and a cap per artist", ceiling, || evaluate(&lib, &rules, now).unwrap());
    let counted = within("the editor's count", ceiling, || document::preview(&lib, wide, now, true));
    assert_eq!(counted["error"], "", "{counted}");
}
