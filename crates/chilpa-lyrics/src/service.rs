//! What Chilpa and its lyrics service say to each other.
//!
//! Lyrics that did not come with the track and that its source does not
//! have are asked for at one address, with one question:
//!
//! ```text
//! POST /v1/lyrics/resolve
//! { "schema": 1,
//!   "track": { "title", "artist", "album"?, "duration_ms"?, "isrc"?, "mbid"? },
//!   "preferences": { "minimum_sync": "unsynced", "language": null, "providers"?: ["lrclib"] } }
//! ```
//!
//! Behind it, the service asks whoever keeps lyrics, drops what is another
//! song and answers with the best that is left, already in the shape of a
//! [`Document`]: `{"schema":1,"status":"found","document":{…}}` or
//! `{"schema":1,"status":"none"}`. A failure is an HTTP failure, never
//! "none": "none" is remembered for days, a failure is asked again.
//!
//! This module is the contract and nothing else: it builds the question and
//! reads the answer. It makes no request; the facade does, and hands the
//! answer in. Who answers at that address, and which providers it asks, is
//! not known here and must not be.

use crate::matching::{Claim, Track};
use crate::model::{Document, Layer, LayerKind, Timing, SCHEMA as DOCUMENT_SCHEMA};
use crate::pipeline::{Answer, Translation};
use crate::wire::Candidate;
use serde_json::{json, Map, Value};
use std::time::Duration;

/// The version of the question and the answer.
pub const SCHEMA: u64 = 1;
/// Where the service is. Released builds carry this address, so it never
/// changes; what answers behind it can. It answers official builds, which
/// sign their requests. A fork or a build of your own runs its own service:
/// https://github.com/vicrodh/chilpa-api#forks
pub const ORIGIN: &str = "https://lyrics.chilpa.app";
/// The path lyrics are asked at.
pub const RESOLVE_PATH: &str = "/v1/lyrics/resolve";
/// The path lyrics already shown are sent to for a translation.
pub const TRANSLATE_PATH: &str = "/v1/lyrics/translate";
/// Existing lyrics sent for a Latin-script pronunciation layer.
pub const ROMANIZE_PATH: &str = "/v1/lyrics/romanize";
/// The largest answer read. Lyrics with every word timed are a few tens of
/// kilobytes.
pub const MAX_ANSWER: usize = 1024 * 1024;
/// The longest pause the service may ask for.
const MAX_PAUSE: Duration = Duration::from_secs(3600);

/// The question for a track: everything known about it, and nothing made up.
/// What is unknown is left out. `language` is the one a translation is
/// wanted in, when one is.
pub fn request(track: &Track, minimum: Timing, language: Option<&str>) -> Value {
    request_with_providers(track, minimum, language, None)
}

pub fn request_with_providers(track: &Track, minimum: Timing, language: Option<&str>, providers: Option<&[String]>) -> Value {
    let mut identity = Map::new();
    identity.insert("title".into(), json!(track.title));
    identity.insert("artist".into(), json!(track.artist));
    let mut known = |key: &str, value: Option<&str>| {
        if let Some(value) = value.map(str::trim).filter(|v| !v.is_empty()) {
            identity.insert(key.into(), json!(value));
        }
    };
    known("album", track.album.as_deref());
    known("isrc", track.isrc.as_deref());
    known("mbid", track.mbid.as_deref());
    if let Some(length) = track.duration_ms.filter(|d| *d > 0) {
        identity.insert("duration_ms".into(), json!(length));
    }
    let mut preferences = json!({ "minimum_sync": minimum, "language": language });
    if let Some(providers) = providers { preferences["providers"] = json!(providers); }
    json!({
        "schema": SCHEMA,
        "track": identity,
        "preferences": preferences,
    })
}

/// The question for a translation: the lines as they are shown, the
/// language wanted, the one sung when it is known, and the track's names.
/// The service answers by position, so the lines go whole and in order.
pub fn translate_request(track: &Track, lines: &[String], language: &str, from: Option<&str>) -> Value {
    let mut question = Map::new();
    question.insert("schema".into(), json!(SCHEMA));
    question.insert("language".into(), json!(language));
    if let Some(from) = from.map(str::trim).filter(|f| !f.is_empty()) {
        question.insert("from".into(), json!(from));
    }
    let mut names = Map::new();
    names.insert("title".into(), json!(track.title));
    names.insert("artist".into(), json!(track.artist));
    question.insert("track".into(), Value::Object(names));
    question.insert("lines".into(), json!(lines));
    Value::Object(question)
}

/// The complete document stays in order, including repeated and Latin lines.
pub fn romanize_request(track: &Track, lines: &[String], from: Option<&str>) -> Value {
    let mut request = translate_request(track, lines, "und", from);
    request.as_object_mut().unwrap().remove("language");
    request["scheme"] = json!("standard");
    request
}

/// Reads the service's answer to a translation. A 200 that says "none" is
/// none, and so is a layer with nothing in it: every line said the same.
/// Anything else is a failure, with the pause the service asked for: a 503
/// says the translation is still being made and when to ask again.
pub fn read_translation(status: u16, retry_after: Option<&str>, body: &str) -> Translation {
    read_layer(status, retry_after, body, LayerKind::Translation)
}

pub fn read_romanization(status: u16, retry_after: Option<&str>, body: &str) -> Translation {
    read_layer(status, retry_after, body, LayerKind::Romanization)
}

fn read_layer(status: u16, retry_after: Option<&str>, body: &str, kind: LayerKind) -> Translation {
    let failed = |message: String| Translation::Failed { retry_after: pause(retry_after).filter(|_| matches!(status, 429 | 503)), message };
    if status != 200 {
        return failed(format!("the lyrics service answered {status}"));
    }
    if body.len() > MAX_ANSWER {
        return failed("the lyrics service sent more than is read".into());
    }
    let Ok(answer) = serde_json::from_str::<Value>(body) else {
        return failed("the lyrics service sent what is not JSON".into());
    };
    if answer.get("schema").and_then(Value::as_u64) != Some(SCHEMA) {
        return failed("the lyrics service speaks another version".into());
    }
    match answer.get("status").and_then(Value::as_str) {
        Some("none") => Translation::None,
        Some("found") => match answer.get("layer").cloned().and_then(|l| serde_json::from_value::<Layer>(l).ok()) {
            Some(layer) if layer.kind == kind => {
                if layer.lines.is_empty() {
                    Translation::None
                } else {
                    Translation::Found(layer)
                }
            }
            _ => failed("the lyrics service sent a translation that cannot be read".into()),
        },
        other => failed(format!("the lyrics service answered an unknown status {other:?}")),
    }
}

/// Reads the service's answer: its HTTP status, the `Retry-After` it sent
/// and its body.
///
/// Only a 200 that says "none" is "none". Any other status, a body that is
/// not the contract's and a document that cannot be drawn are failures.
pub fn read(status: u16, retry_after: Option<&str>, body: &str) -> Answer {
    // Only "too many requests" is about this client, and pauses every
    // lookup. Any other failure is about this one track at this moment: the
    // next track is asked as usual.
    let failed = |message: String| Answer::Failed { retry_after: pause(retry_after).filter(|_| status == 429), message };
    if status != 200 {
        return failed(format!("the lyrics service answered {status}"));
    }
    if body.len() > MAX_ANSWER {
        return failed("the lyrics service sent more than is read".into());
    }
    let Ok(answer) = serde_json::from_str::<Value>(body) else {
        return failed("the lyrics service sent what is not JSON".into());
    };
    if answer.get("schema").and_then(Value::as_u64) != Some(SCHEMA) {
        return failed("the lyrics service speaks another version".into());
    }
    match answer.get("status").and_then(Value::as_str) {
        Some("none") => Answer::None,
        Some("found") => {
            let Some(document) = answer.get("document").cloned().and_then(|d| serde_json::from_value::<Document>(d).ok()) else {
                return failed("the lyrics service sent a document that cannot be read".into());
            };
            if document.schema != DOCUMENT_SCHEMA {
                return failed("the lyrics service sent a document of another version".into());
            }
            // Its own timing and order are not taken on trust.
            let document = document.finish();
            if document.is_empty() {
                return failed("the lyrics service sent an empty document".into());
            }
            Answer::Found(vec![Candidate { claim: claim_of(&document), document, raw: None }])
        }
        other => failed(format!("the lyrics service answered an unknown status {other:?}")),
    }
}

/// What the lyrics say they are for: what their provider claimed, or what
/// the document states about itself.
pub(crate) fn claim_of(document: &Document) -> Claim {
    let stated = document.source.as_ref().and_then(|s| s.claim.clone()).unwrap_or_default();
    Claim {
        title: stated.title.or_else(|| document.title.clone()),
        artist: stated.artist.or_else(|| document.artist.clone()),
        album: stated.album,
        duration_ms: stated.duration_ms.or(document.duration_ms),
        isrc: stated.isrc,
    }
}

/// `Retry-After` in whole seconds. A date is not read: the service sends
/// seconds.
fn pause(retry_after: Option<&str>) -> Option<Duration> {
    retry_after.and_then(|v| v.trim().parse::<u64>().ok()).map(|s| Duration::from_secs(s).min(MAX_PAUSE))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lrc;
    use crate::matching::{judge, Verdict};

    /// A question and its answer as the service's own tests wrote them.
    /// The files are copies of that repository's `test/golden`.
    struct Golden {
        request: Value,
        status: u16,
        retry_after: Option<String>,
        body: String,
    }

    fn golden(text: &str) -> Golden {
        let file: Value = serde_json::from_str(text).unwrap();
        Golden {
            request: file["request"].clone(),
            status: file["status"].as_u64().unwrap() as u16,
            retry_after: file.get("retry_after").and_then(Value::as_str).map(str::to_string),
            body: file["response"].to_string(),
        }
    }

    fn answer(text: &str) -> Answer {
        let g = golden(text);
        read(g.status, g.retry_after.as_deref(), &g.body)
    }

    fn found(text: &str) -> Candidate {
        match answer(text) {
            Answer::Found(mut list) => list.remove(0),
            other => panic!("expected lyrics, got {other:?}"),
        }
    }

    const LINE: &str = include_str!("../tests/service/found-line.json");
    const WORDS_FROM_A_FILE: &str = include_str!("../tests/service/found-word-lyricsfile.json");
    const WORDS_FROM_A_SYNC: &str = include_str!("../tests/service/found-word-richsync.json");
    const PLAIN: &str = include_str!("../tests/service/found-plain.json");
    const NONE: &str = include_str!("../tests/service/none.json");
    const FAILED: &str = include_str!("../tests/service/failed.json");

    fn small() -> Track {
        Track {
            title: "Small Hours".into(),
            artist: "Example Artist".into(),
            album: Some("Example Album".into()),
            duration_ms: Some(7_200),
            isrc: Some("QZES72500001".into()),
            mbid: None,
        }
    }

    #[test]
    fn the_question_is_the_one_the_service_reads() {
        assert_eq!(request(&small(), Timing::Unsynced, None), golden(WORDS_FROM_A_SYNC).request);
        let wasted = Track {
            title: "Wasted Years".into(),
            artist: "Iron Maiden".into(),
            album: Some("Somewhere in Time".into()),
            duration_ms: Some(306_834),
            isrc: None,
            mbid: None,
        };
        assert_eq!(request(&wasted, Timing::Unsynced, None), golden(LINE).request);
    }

    #[test]
    fn selected_providers_are_sent_with_the_track() {
        let providers = vec!["lrclib".to_string(), "amll".to_string()];
        let request = request_with_providers(&small(), Timing::Unsynced, None, Some(&providers));
        assert_eq!(request["preferences"]["providers"], json!(["lrclib", "amll"]));
    }

    #[test]
    fn what_is_unknown_is_left_out_of_the_question() {
        let bare = Track { title: "Song".into(), artist: "Someone".into(), album: Some("  ".into()), duration_ms: Some(0), ..Track::default() };
        assert_eq!(request(&bare, Timing::Word, None)["track"], json!({"title": "Song", "artist": "Someone"}));
        assert_eq!(request(&bare, Timing::Word, Some("es"))["preferences"], json!({"minimum_sync": "word", "language": "es"}));
        let known = Track { mbid: Some("b1a9c0e9-d987-4042-ae91-78d6a3267d69".into()), ..small() };
        assert_eq!(request(&known, Timing::Unsynced, None)["track"]["mbid"], "b1a9c0e9-d987-4042-ae91-78d6a3267d69");
    }

    #[test]
    fn lyrics_by_line_are_read_and_say_who_gave_them() {
        let lines = found(LINE);
        assert_eq!(lines.document.timing, Timing::Line);
        assert_eq!(lines.document.lines.len(), 30);
        let source = lines.document.source.as_ref().unwrap();
        let stated = &golden(LINE);
        let stated: Value = serde_json::from_str(&stated.body).unwrap();
        assert_eq!(json!(source.provider), stated["document"]["source"]["provider"]);
        assert_eq!(json!(source.name), stated["document"]["source"]["name"], "the name the screen shows is the service's to say");
        assert_eq!(lines.claim.title.as_deref(), Some("Wasted Years"));
        assert_eq!(lines.claim.duration_ms, Some(307_000));
    }

    #[test]
    fn the_service_reads_lrc_as_chilpa_does() {
        // The same record the service was given, read here by Chilpa's own
        // reader: both sides must end with the same lines.
        let record: Value = serde_json::from_str(include_str!("../tests/service/provider-record-line.json")).unwrap();
        let here = lrc::parse(record["syncedLyrics"].as_str().unwrap());
        assert_eq!(found(LINE).document.lines, here.lines);
    }

    #[test]
    fn lyrics_by_word_keep_every_word() {
        for text in [WORDS_FROM_A_FILE, WORDS_FROM_A_SYNC] {
            let words = found(text);
            assert_eq!(words.document.timing, Timing::Word);
            let first = &words.document.lines[0];
            assert_eq!(first.text, "Stay until the morning");
            assert_eq!(first.segments.len(), 4);
            assert_eq!((first.segments[3].text.as_str(), first.segments[3].start_ms, first.segments[3].space_after), ("morning", 5_750, false));
        }
        assert_ne!(found(WORDS_FROM_A_FILE).document.source.unwrap().provider, found(WORDS_FROM_A_SYNC).document.source.unwrap().provider, "two providers, one shape");
        assert_eq!(found(WORDS_FROM_A_SYNC).claim.isrc.as_deref(), Some("QZES72500001"));
    }

    #[test]
    fn what_the_service_found_is_judged_again_here() {
        let words = found(WORDS_FROM_A_SYNC);
        assert_eq!(judge(&small(), &words.claim, &words.document), Verdict::Exact, "the same ISRC");
        let another = Track { isrc: Some("QZES79999999".into()), ..small() };
        assert_eq!(judge(&another, &words.claim, &words.document), Verdict::Rejected);
        let plain = found(PLAIN);
        assert_eq!(plain.document.timing, Timing::Unsynced);
        assert!(judge(&small(), &plain.claim, &plain.document).accepted());
    }

    #[test]
    fn none_is_none_and_a_failure_is_never_none() {
        assert_eq!(answer(NONE), Answer::None);
        match answer(FAILED) {
            Answer::Failed { retry_after, .. } => assert_eq!(retry_after, None, "one track that could not be answered pauses nothing"),
            other => panic!("a 503 is a failure, got {other:?}"),
        }
        let none_body = golden(NONE).body;
        match read(429, Some("30"), &none_body) {
            Answer::Failed { retry_after, .. } => assert_eq!(retry_after, Some(Duration::from_secs(30)), "asked to slow down, the pause is kept"),
            other => panic!("a 429 is a failure, got {other:?}"),
        }
        for status in [400, 403, 429, 500, 502, 503] {
            assert!(matches!(read(status, None, &none_body), Answer::Failed { .. }), "{status} is a failure whatever its body says");
        }
        assert!(matches!(read(200, None, "<html>"), Answer::Failed { .. }));
        assert!(matches!(read(200, None, r#"{"schema":2,"status":"none"}"#), Answer::Failed { .. }));
        assert!(matches!(read(200, None, r#"{"schema":1,"status":"maybe"}"#), Answer::Failed { .. }));
        assert!(matches!(read(200, None, r#"{"schema":1,"status":"found"}"#), Answer::Failed { .. }));
        assert!(matches!(read(200, None, r#"{"schema":1,"status":"found","document":{"schema":1,"timing":"line","lines":[]}}"#), Answer::Failed { .. }));
        assert!(matches!(read(200, None, r#"{"schema":1,"status":"found","document":{"schema":9,"timing":"line","lines":[{"text":"x"}]}}"#), Answer::Failed { .. }));
    }

    #[test]
    fn a_timing_the_service_claims_is_not_believed() {
        let body = r#"{"schema":1,"status":"found","document":{"schema":1,"timing":"syllable","lines":[{"start_ms":1000,"text":"Hi"}]}}"#;
        match read(200, None, body) {
            Answer::Found(list) => assert_eq!(list[0].document.timing, Timing::Line),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_pause_is_capped_and_a_date_is_not_read() {
        assert_eq!(pause(Some("999999")), Some(MAX_PAUSE));
        assert_eq!(pause(Some("Wed, 21 Oct 2026 07:28:00 GMT")), None);
        assert_eq!(pause(None), None);
    }


    const TRANSLATE_FOUND: &str = include_str!("../tests/service/translate-found.json");
    const TRANSLATE_NONE: &str = include_str!("../tests/service/translate-none.json");
    const TRANSLATE_LATER: &str = include_str!("../tests/service/translate-later.json");

    #[test]
    fn the_translate_question_is_the_one_the_service_reads() {
        let golden: Value = serde_json::from_str(TRANSLATE_FOUND).unwrap();
        let lines: Vec<String> = golden["request"]["lines"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_string()).collect();
        let track = Track { title: "Small Hours".into(), artist: "Example Artist".into(), album: None, duration_ms: None, isrc: None, mbid: None };
        assert_eq!(translate_request(&track, &lines, "es", Some("en")), golden["request"]);
    }

    #[test]
    fn a_translation_is_read_as_a_layer_by_position() {
        let golden: Value = serde_json::from_str(TRANSLATE_FOUND).unwrap();
        let Translation::Found(layer) = read_translation(200, None, &golden["response"].to_string()) else { panic!("not found") };
        assert_eq!(layer.language, "es");
        assert_eq!(layer.lines.len(), 3);
        assert_eq!(json!(layer.lines[0]), json!({"line": 0, "text": golden["response"]["layer"]["lines"][0]["text"]}));
        assert_eq!(layer.lines[2].line, 3);
    }

    #[test]
    fn no_translation_is_none_and_a_wait_is_a_failure_with_its_pause() {
        let none: Value = serde_json::from_str(TRANSLATE_NONE).unwrap();
        assert_eq!(read_translation(200, None, &none["response"].to_string()), Translation::None);
        let later: Value = serde_json::from_str(TRANSLATE_LATER).unwrap();
        let answer = read_translation(503, later["retry_after"].as_str(), &later["response"].to_string());
        assert!(matches!(answer, Translation::Failed { retry_after: Some(wait), .. } if wait == Duration::from_secs(5)), "{answer:?}");
        assert!(matches!(read_translation(400, None, "{}"), Translation::Failed { retry_after: None, .. }));
        assert!(matches!(read_translation(200, None, "not json"), Translation::Failed { .. }));
    }
}
