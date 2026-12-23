//! The rules against a library small enough to know by heart.

use crate::document;
use crate::eval::{count_matching, evaluate, why_empty, Emptiness};
use crate::from_refine::definition_from_refine_node;
use crate::model::*;
use crate::store;
use chilpa_library::store::query::parse;
use chilpa_library::Library;

const NOW: i64 = 1_800_000_000;
const DAY: i64 = 86_400;

/// 1 Old: Miles, on Kind (1959), CD FLAC, 3 plays long ago, 4 stars.
/// 2 New: Ana with Miles credited on the record, Kind too, 24/96, played yesterday.
/// 3 Long: Bjork, no record, no year, 10 minutes, MP3.
/// 4 Gone: not in the library now.
/// 5 Off: from a source that is off.
/// 6 Quiet: Ana, on Mixed (2001), nothing known: no length, no bits.
fn library() -> Library {
    let lib = Library::in_memory().unwrap();
    let home = lib.source_id("local", "default").unwrap();
    let away = lib.source_id("server", "one:8080").unwrap();
    let off = lib.source_id("server", "two").unwrap();
    let db = lib.connection();
    db.execute("UPDATE sources SET enabled = 0 WHERE id = ?1", [off]).unwrap();
    db.execute_batch("INSERT INTO albums(id, title, album_artist, year) VALUES (1, 'Kind', 'Miles', 1959), (2, 'Mixed', 'Various Artists', 2001);").unwrap();
    let add = |id: i64, source: i64, path: &str, title: &str, artist: &str, album: Option<i64>, ms: i64, bits: Option<i64>, rate: Option<i64>, added: i64, present: i64| {
        db.execute("INSERT INTO tracks(id, source_id, external_id, title, artist, album_id, duration_ms, bit_depth, sample_rate_hz, added_at, present, track_number)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?1)",
            rusqlite::params![id, source, path, title, artist, album, ms, bits, rate, added, present]).unwrap();
    };
    add(1, home, "/1.flac", "Old", "Miles", Some(1), 200_000, Some(16), Some(44_100), NOW - 400 * DAY, 1);
    add(2, home, "/2.flac", "New glove", "Ana", Some(1), 200_000, Some(24), Some(96_000), NOW - 2 * DAY, 1);
    add(3, away, "/3.mp3", "Love long", "Bj\u{f6}rk", None, 600_000, None, Some(44_100), NOW - 2 * DAY, 1);
    add(4, home, "/4.flac", "Gone", "Miles", Some(1), 200_000, Some(16), Some(44_100), NOW - 2 * DAY, 0);
    add(5, off, "/5.flac", "Off", "Miles", None, 200_000, Some(16), Some(44_100), NOW - 2 * DAY, 1);
    add(6, home, "/6.flac", "Quiet", "Ana", Some(2), 0, None, None, NOW - 100 * DAY, 1);
    for i in 0..3 { lib.log_play(Some(1), Some(home), NOW - 300 * DAY + i, 200_000, 200_000, false, None, None, true).unwrap(); }
    lib.log_play(Some(2), Some(home), NOW - DAY, 200_000, 200_000, false, None, None, true).unwrap();
    lib.save_features(1, "chilpa", 1, Some(128.0), None, None, None).unwrap();
    lib.save_features(2, "chilpa", 1, Some(72.0), None, None, None).unwrap();
    lib.save_features(3, "chilpa", 1, None, None, None, None).unwrap();
    db.execute_batch("INSERT INTO genres(id, name) VALUES (1, 'Jazz'), (2, 'Drum & Bass'), (3, 'Cool Jazz');
        INSERT INTO track_genres(track_id, genre_id) VALUES (1, 1), (1, 3), (3, 2);
        INSERT INTO composers(id, name) VALUES (1, 'Evans'); INSERT INTO track_composers(track_id, composer_id) VALUES (1, 1);
        INSERT INTO track_ratings(track_id, stars, revision, updated_at) VALUES (1, 4, 1, 1);
        INSERT INTO album_ratings(album_id, stars, revision, updated_at) VALUES (1, 5, 1, 1);
        INSERT INTO track_favorites(track_id, added_at) VALUES (2, 1);
        INSERT INTO tags(id, name, created_at) VALUES (1, 'Dinner', 1); INSERT INTO album_tags(album_id, tag_id, added_at) VALUES (2, 1, 1); INSERT INTO track_tags(track_id, tag_id, added_at) VALUES (3, 1, 1);
        UPDATE tracks SET explicit = 1 WHERE id = 3; UPDATE tracks SET explicit = 0 WHERE id = 1; UPDATE tracks SET label = 'Blue Note' WHERE id = 1;").unwrap();
    lib
}

fn condition(field: Field, op: Operator, value: ConditionValue) -> RuleNode {
    RuleNode::Condition(Condition::new(field, op, value))
}

fn text(value: &str) -> ConditionValue { ConditionValue::Text(value.into()) }
fn texts(values: &[&str]) -> ConditionValue { ConditionValue::TextList(values.iter().map(|v| v.to_string()).collect()) }

/// The ids a definition chooses, sorted.
fn ids(lib: &Library, definition: &Definition) -> Vec<i64> {
    let mut ids = evaluate(lib, definition, NOW).unwrap().ids;
    assert_eq!(ids.len(), count_matching(lib, definition, NOW).unwrap(), "counting and choosing agree without a limit");
    ids.sort();
    ids
}

fn one(lib: &Library, field: Field, op: Operator, value: ConditionValue) -> Vec<i64> {
    ids(lib, &Definition::v1(RuleGroup::all(vec![condition(field, op, value)])))
}

const EVERY: [i64; 4] = [1, 2, 3, 6];

#[test]
fn no_rules_is_every_track_that_can_be_chosen() {
    assert_eq!(ids(&library(), &Definition::v1(RuleGroup::all(vec![]))), EVERY, "not the missing one nor the one whose source is off");
}

#[test]
fn each_field_finds_its_tracks() {
    use ConditionValue::{Float, FloatRange as Floats, Int, IntRange as Ints, None as Nothing};
    use Field as F;
    use Operator as O;
    let lib = library();
    let ints = |from, to| Ints(IntRange { from, to });
    let cases: Vec<(Field, Operator, ConditionValue, &[i64])> = vec![
        (F::Genre, O::Is, text("jazz"), &[1]),
        (F::Genre, O::Is, text("dnb"), &[3]),
        (F::Genre, O::In, texts(&["Jazz", "Cool Jazz"]), &[1]),
        (F::Genre, O::Contains, text("JAZZ"), &[1]),
        (F::Genre, O::IsEmpty, Nothing, &[2, 6]),
        (F::Artist, O::Is, text("miles"), &[1, 2]),
        (F::Artist, O::Is, text("Ana"), &[2, 6]),
        (F::Artist, O::Contains, text("bjork"), &[3]),
        (F::Artist, O::HasWords, text("bjo"), &[3]),
        (F::Album, O::Is, text("kind"), &[1, 2]),
        (F::Album, O::IsEmpty, Nothing, &[3]),
        (F::Title, O::Contains, text("LOVE"), &[2, 3]),
        (F::Title, O::HasWords, text("lov"), &[3]),
        (F::Title, O::Is, text("love long"), &[3]),
        (F::Composer, O::Is, text("evans"), &[1]),
        (F::Label, O::Is, text("blue note"), &[1]),
        (F::Label, O::IsEmpty, Nothing, &[2, 3, 6]),
        (F::Tag, O::Is, text("dinner"), &[3, 6]),
        (F::Year, O::Between, ints(1950, 1960), &[1, 2]),
        (F::Year, O::IsEmpty, Nothing, &[3]),
        (F::TrackRating, O::GreaterOrEqual, Int(4), &[1]),
        (F::AlbumRating, O::Equal, Int(5), &[1, 2]),
        (F::PlayCount, O::GreaterOrEqual, Int(2), &[1]),
        (F::PlayCount, O::Equal, Int(0), &[3, 6]),
        (F::PlayCount, O::LessThan, Int(3), &[2, 3, 6]),
        (F::LastPlayed, O::WithinDays, Int(7), &[2]),
        (F::LastPlayed, O::Never, Nothing, &[3, 6]),
        (F::LastPlayed, O::Before, Int(NOW - 10 * DAY), &[1]),
        (F::AddedAt, O::WithinDays, Int(30), &[2, 3]),
        (F::AddedAt, O::Between, ints(NOW - 200 * DAY, NOW - 50 * DAY), &[6]),
        (F::Format, O::Is, text("mp3"), &[3]),
        (F::Quality, O::In, texts(&["hires", "dsd"]), &[2]),
        (F::Quality, O::Is, text("lossy"), &[3]),
        (F::BitDepth, O::Equal, Int(24), &[2]),
        (F::BitDepth, O::IsEmpty, Nothing, &[3, 6]),
        (F::SampleRate, O::GreaterThan, Int(48_000), &[2]),
        (F::DurationSec, O::GreaterThan, Int(480), &[3]),
        (F::DurationSec, O::LessThan, Int(480), &[1, 2]),
        (F::Bpm, O::Between, Floats(FloatRange { from: 50.0, to: 95.0 }), &[2]),
        (F::Bpm, O::GreaterThan, Float(100.0), &[1]),
        (F::Bpm, O::IsEmpty, Nothing, &[3, 6]),
        (F::ReleaseType, O::Is, text("compilation"), &[6]),
        (F::Favorite, O::IsTrue, Nothing, &[2]),
        (F::Explicit, O::Is, text("explicit"), &[3]),
        (F::Explicit, O::Is, text("unknown"), &[2, 6]),
    ];
    for (field, op, value, expected) in cases {
        assert_eq!(one(&lib, field, op, value.clone()), expected, "{field:?} {op:?} {value:?}");
    }
}

/// The opposite of a rule is every other track, the ones it cannot be asked
/// of included.
#[test]
fn an_opposite_is_the_exact_complement() {
    use Operator as O;
    let lib = library();
    let pairs = [
        (Field::Genre, O::Is, O::IsNot, text("jazz")), (Field::Artist, O::In, O::NotIn, texts(&["ana", "x"])),
        (Field::Title, O::Contains, O::NotContains, text("love")), (Field::Year, O::Equal, O::NotEqual, ConditionValue::Int(1959)),
        (Field::BitDepth, O::Equal, O::NotEqual, ConditionValue::Int(16)), (Field::LastPlayed, O::WithinDays, O::NotWithinDays, ConditionValue::Int(7)),
        (Field::Tag, O::IsEmpty, O::IsNotEmpty, ConditionValue::None), (Field::Favorite, O::IsTrue, O::IsFalse, ConditionValue::None),
        (Field::Format, O::Is, O::IsNot, text("flac")), (Field::ReleaseType, O::Is, O::IsNot, text("single")),
    ];
    for (field, is, is_not, value) in pairs {
        let mut both = [one(&lib, field, is, value.clone()), one(&lib, field, is_not, value.clone())].concat();
        both.sort();
        assert_eq!(both, EVERY, "{field:?} {is:?}");
        let none = Definition::v1(RuleGroup::none(vec![condition(field, is, value.clone())]));
        assert_eq!(ids(&lib, &none), one(&lib, field, is_not, value), "{field:?} none of");
    }
}

#[test]
fn groups_join_their_rules() {
    let lib = library();
    let jazz = condition(Field::Genre, Operator::Is, text("jazz"));
    let explicit = condition(Field::Explicit, Operator::Is, text("explicit"));
    let long = condition(Field::DurationSec, Operator::GreaterThan, ConditionValue::Int(300));
    assert_eq!(ids(&lib, &Definition::v1(RuleGroup::any(vec![jazz.clone(), explicit.clone()]))), [1, 3], "a set and a test");
    assert_eq!(ids(&lib, &Definition::v1(RuleGroup::any(vec![jazz.clone(), condition(Field::Favorite, Operator::IsTrue, ConditionValue::None)]))), [1, 2], "two sets");
    assert_eq!(ids(&lib, &Definition::v1(RuleGroup::none(vec![jazz.clone(), explicit.clone()]))), [2, 6]);
    let nested = RuleGroup::all(vec![long, RuleNode::Group(RuleGroup::any(vec![jazz, explicit]))]);
    assert_eq!(ids(&lib, &Definition::v1(nested)), [3]);
}

#[test]
fn an_exact_genre_is_not_widened() {
    let lib = library();
    let exact = RuleNode::Condition(Condition::new(Field::Genre, Operator::Is, text("dnb")).with_exact(true));
    assert!(ids(&lib, &Definition::v1(RuleGroup::all(vec![exact]))).is_empty());
}

#[test]
fn a_scope_keeps_or_leaves_out_sources() {
    let lib = library();
    let scoped = |scope| Definition { source_scope: scope, ..Definition::v1(RuleGroup::all(vec![])) };
    assert_eq!(ids(&lib, &scoped(SourceScope::Include(vec!["server:one:8080".into()]))), [3]);
    assert_eq!(ids(&lib, &scoped(SourceScope::Exclude(vec!["server:one:8080".into()]))), [1, 2, 6]);
    assert!(ids(&lib, &scoped(SourceScope::Include(vec!["server:two".into()]))).is_empty(), "a scope does not turn a source on");
}

#[test]
fn what_the_blacklist_hides_is_never_chosen() {
    let lib = library();
    lib.connection().execute("INSERT INTO blacklist_hidden_tracks(track_id) VALUES (3)", []).unwrap();
    assert_eq!(ids(&lib, &Definition::v1(RuleGroup::all(vec![]))), [1, 2, 6]);
}

#[test]
fn every_order_runs_and_what_is_unknown_goes_last() {
    let lib = library();
    let sorted = |field, direction| evaluate(&lib, &Definition { sort: SortSpec { field, direction }, ..Definition::v1(RuleGroup::all(vec![])) }, NOW).unwrap().ids;
    for (field, ..) in crate::words::SORTS {
        for direction in [SortDirection::Asc, SortDirection::Desc] {
            assert_eq!(sorted(*field, direction).len(), 4, "{field:?}");
        }
    }
    assert_eq!(sorted(SortField::PlayCount, SortDirection::Desc)[..2], [1, 2]);
    assert_eq!(sorted(SortField::AddedAt, SortDirection::Asc)[0], 1);
    assert_eq!(sorted(SortField::Year, SortDirection::Desc), [6, 1, 2, 3], "the one without a year is last");
    assert_eq!(sorted(SortField::Year, SortDirection::Asc), [1, 2, 6, 3]);
    assert_eq!(sorted(SortField::Bpm, SortDirection::Asc)[..2], [2, 1]);
    assert_eq!(sorted(SortField::Duration, SortDirection::Asc)[3], 6);
}

#[test]
fn limits_stop_the_list_where_they_say() {
    let lib = library();
    let limited = |kind, max_per_artist| {
        let definition = Definition { limit: Some(LimitSpec { kind, max_per_artist }), sort: SortSpec { field: SortField::Title, direction: SortDirection::Asc }, ..Definition::v1(RuleGroup::all(vec![])) };
        evaluate(&lib, &definition, NOW).unwrap()
    };
    // By title: Love long (3, Bjork), New glove (2, Ana), Old (1, Miles), Quiet (6, Ana).
    let two = limited(LimitKind::Tracks(2), None);
    assert_eq!((two.ids, two.matched, two.duration_ms), (vec![3, 2], 4, 800_000));
    assert_eq!(limited(LimitKind::Tracks(10), Some(1)).ids, [3, 2, 1], "the second by Ana stays out");
    assert_eq!(limited(LimitKind::Tracks(3), Some(1)).ids, [3, 2, 1]);
    assert_eq!(limited(LimitKind::Minutes(11), None).ids, [3, 2], "the track that reaches the time is the last");
    assert_eq!(limited(LimitKind::Minutes(20), None).ids, [3, 2, 1, 6], "an unknown length counts, and does not stop it");
}

#[test]
fn an_empty_list_says_why() {
    let lib = library();
    let why = |rules| why_empty(&lib, &Definition::v1(RuleGroup::all(rules)), NOW).unwrap();
    let jazz = condition(Field::Genre, Operator::Is, text("jazz"));
    let polka = condition(Field::Genre, Operator::Is, text("polka"));
    let explicit = condition(Field::Explicit, Operator::Is, text("explicit"));
    assert_eq!(why(vec![jazz.clone(), polka]), Emptiness::Rules(vec![1]));
    assert_eq!(why(vec![jazz, explicit]), Emptiness::Together);
    let bare = Library::in_memory().unwrap();
    let every = Definition::v1(RuleGroup::all(vec![]));
    assert_eq!(why_empty(&bare, &every, NOW).unwrap(), Emptiness::NoTracks);
    lib.connection().execute("DELETE FROM audio_features", []).unwrap();
    let tempo = condition(Field::Bpm, Operator::GreaterThan, ConditionValue::Float(1.0));
    assert_eq!(why_empty(&lib, &Definition::v1(RuleGroup::all(vec![tempo])), NOW).unwrap(), Emptiness::NoTempo);
}

#[test]
fn an_odd_name_is_only_a_name() {
    let lib = library();
    for odd in ["x'; DROP TABLE tracks; --", "\"* OR title:", "%", "?"] {
        for (field, op) in [(Field::Artist, Operator::Is), (Field::Title, Operator::HasWords), (Field::Title, Operator::Contains), (Field::Genre, Operator::Is)] {
            assert!(one(&lib, field, op, text(odd)).is_empty(), "{odd}");
        }
    }
    assert_eq!(lib.track_count(true).unwrap(), 6);
}

/// A saved query chooses what Refine shows for it.
#[test]
fn a_refine_query_chooses_the_same_tracks() {
    let lib = library();
    for query in ["genre:jazz", "-genre:jazz", "genre:none", "-year:1950..1960", "year:none", "-(genre:jazz | year:2001)", "-(genre:jazz year:1959)",
        "lov", "-lov", "title:glove", "title:\"new glove\"", "title:\"glove new\"", "-title:\"glove new\"", "\"love long\"", "\"long love\"", "album:kind", "composer:evans | tag:dinner", "bits:24", "-bits:24", "label:none", "-label:none", "rate:44100", "plays:0", "plays:1..", "-plays:1..2",
        "rating:5", "-rating:0..5", "type:compilation", "-type:compilation"] {
        let node = parse(query).unwrap();
        let (sql, args) = node.compile(NOW);
        let mut stmt = lib.connection().prepare(&format!("SELECT t.id FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
            WHERE t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1) AND {sql} ORDER BY t.id")).unwrap();
        let shown: Vec<i64> = stmt.query_map(rusqlite::params_from_iter(args), |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(ids(&lib, &definition_from_refine_node(&node).unwrap()), shown, "{query}");
    }
}

#[test]
fn every_template_runs() {
    let lib = library();
    for preset in crate::starter_presets() {
        evaluate(&lib, &preset.definition, NOW).unwrap_or_else(|error| panic!("{}: {error}", preset.key));
    }
}

#[test]
fn a_smart_playlist_is_kept_changed_moved_and_deleted() {
    let lib = library();
    let every = Definition::v1(RuleGroup::all(vec![]));
    let first = store::create(&lib, "  One ", "", &every, NOW).unwrap();
    let second = store::create(&lib, "Two", "b", &every, NOW).unwrap();
    assert!(matches!(store::create(&lib, "  ", "", &every, NOW), Err(store::StoreError::NoName)));
    let names = || store::list(&lib).unwrap().into_iter().map(|list| list.name).collect::<Vec<_>>();
    assert_eq!(names(), ["One", "Two"]);
    store::move_by(&lib, second, -1).unwrap();
    store::move_by(&lib, second, -1).unwrap();
    assert_eq!(names(), ["Two", "One"], "past the top it stays at the top");
    let jazz = Definition::v1(RuleGroup::all(vec![condition(Field::Genre, Operator::Is, text("jazz"))]));
    store::update(&lib, first, "Uno", "a", &jazz, NOW + 1).unwrap();
    store::set_visible(&lib, first, false).unwrap();
    store::record_play(&lib, first, NOW + 2).unwrap();
    let kept = store::get(&lib, first).unwrap().unwrap();
    assert_eq!((kept.name.as_str(), kept.definition.as_ref(), kept.visible, kept.play_count, kept.last_played_at), ("Uno", Ok(&jazz), false, 1, Some(NOW + 2)));
    store::delete(&lib, first).unwrap();
    assert!(matches!(store::rename(&lib, first, "x", NOW), Err(store::StoreError::Gone)));
    assert_eq!(names(), ["Two"]);
}

#[test]
fn a_library_keeps_so_many_and_no_more() {
    let lib = library();
    let every = Definition::v1(RuleGroup::all(vec![]));
    for n in 0..store::MAX_SMART_PLAYLISTS { store::create(&lib, &format!("{n}"), "", &every, NOW).unwrap(); }
    assert!(matches!(store::create(&lib, "more", "", &every, NOW), Err(store::StoreError::Full)));
}

#[test]
fn rules_of_a_newer_version_are_listed_and_left_alone() {
    let lib = library();
    let newer = r#"{"version":9,"root":{}}"#;
    lib.connection().execute("INSERT INTO smart_playlists(name, definition_json, created_at, updated_at) VALUES ('Later', ?1, 1, 1)", [newer]).unwrap();
    let id = lib.connection().last_insert_rowid();
    let (page, chosen) = document::page(&lib, id, NOW, true);
    assert!(chosen.is_empty());
    assert_eq!(page["name"], "Later");
    assert!(!page["error"].as_str().unwrap().is_empty());
    store::rename(&lib, id, "Still later", NOW).unwrap();
    let kept: String = lib.connection().query_row("SELECT definition_json FROM smart_playlists", [], |row| row.get(0)).unwrap();
    assert_eq!(kept, newer);
}

#[test]
fn a_frozen_list_is_a_playlist_in_the_same_order() {
    let lib = library();
    let id = store::freeze(&lib, "Frozen", "", &[3, 1, 2]).unwrap();
    let mut stmt = lib.connection().prepare("SELECT track_id FROM playlist_tracks WHERE playlist_id = ?1 ORDER BY position").unwrap();
    let tracks: Vec<i64> = stmt.query_map([id], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(tracks, [3, 1, 2]);
}

#[test]
fn the_page_says_its_rules_and_why_it_is_empty() {
    let lib = library();
    let polka = Definition::v1(RuleGroup::all(vec![condition(Field::Genre, Operator::Is, text("Polka"))]));
    let id = store::create(&lib, "Polka", "", &polka, NOW).unwrap();
    let (page, _) = document::page(&lib, id, NOW, true);
    assert_eq!(page["rules"][0], "Genre is Polka");
    assert_eq!(page["count"], 0);
    assert!(page["empty"].as_str().unwrap().contains("Genre is Polka"));
    assert_eq!(document::page(&lib, 999, NOW, true).0["id"], 0);
    assert_eq!(document::preview(&lib, &crate::to_json(&Definition::v1(RuleGroup::all(vec![]))).unwrap(), NOW, true)["matched"], 4);
    assert!(!document::preview(&lib, "{", NOW, true)["error"].as_str().unwrap().is_empty());
}

/// Every field and operator the editor offers is one the rules take.
#[test]
fn the_editor_offers_every_field_with_words_for_all_of_it() {
    let editor = document::editor(true);
    let fields = editor["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 22);
    for field in fields {
        assert!(!field["label"].as_str().unwrap().is_empty());
        let operators = field["operators"].as_array().unwrap();
        assert!(!operators.is_empty(), "{field}");
        assert!(operators.iter().all(|op| !op["label"].as_str().unwrap().is_empty()));
    }
    assert_eq!(document::suggestions(&library(), "genre", "jazz"), ["Jazz", "Cool Jazz"]);
    assert_eq!(document::suggestions(&library(), "artist", "bjo"), ["Bj\u{f6}rk"]);
}

/// With stars turned off their rules choose nothing and are not offered; the
/// list keeps them for when stars are back.
#[test]
fn stars_turned_off_leave_the_rules_and_stay_kept() {
    let lib = library();
    let starred = condition(Field::AlbumRating, Operator::Equal, ConditionValue::Int(5));
    let mut rules = Definition::v1(RuleGroup::all(vec![condition(Field::Artist, Operator::Is, text("Ana")), RuleNode::Group(RuleGroup::none(vec![starred]))]));
    rules.sort.field = SortField::TrackRating;
    let id = store::create(&lib, "Ana", "", &rules, NOW).unwrap();
    let chosen = |stars| { let mut ids: Vec<i64> = document::page(&lib, id, NOW, stars).1.iter().map(|row| row.id).collect(); ids.sort(); ids };
    assert_eq!((chosen(true), chosen(false)), (vec![6], vec![2, 6]));
    assert_eq!(document::page(&lib, id, NOW, false).0["rules"].as_array().unwrap().len(), 1);
    assert_eq!(document::stored(&lib, id, false)["definition"], serde_json::json!(rules));
    assert!(!document::editor(false).to_string().contains("_rating\""));
}
