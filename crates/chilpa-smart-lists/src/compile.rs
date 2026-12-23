//! The SQL a definition makes over `tracks t`, `albums a` and
//! `track_rollup e`.
//!
//! Every value is a `?` parameter; every name of a table or a column comes
//! from this file. What an index can answer is a set of track ids; what is
//! already on the row is a plain test of it. A rule a track cannot be asked
//! (no year, no tempo) does not hold, and its opposite is its exact
//! complement: "is not", "none of" and "not in the last" keep that track.

use crate::model::{Condition, ConditionValue, Definition, Field, MatchMode, Operator, RuleGroup, RuleNode, SortDirection, SortField, SortSpec, SourceScope};
use chilpa_genres::{aliases, genre_key};
use chilpa_library::store::query::fold;
use rusqlite::types::Value;

const SECONDS_PER_DAY: i64 = 86_400;

/// The tables every query of this crate reads.
pub(crate) const FROM: &str = "FROM tracks t
    LEFT JOIN albums a ON a.id = t.album_id
    LEFT JOIN track_rollup e ON e.track_id = t.id";

const YEAR: &str = "CASE WHEN t.album_id IS NULL THEN t.release_year ELSE a.year END";
const PLACE: &str = "coalesce(t.release_disc, t.disc_number), t.track_number";
const TRACK_STARS: &str = "coalesce((SELECT stars FROM track_ratings WHERE track_id = t.id), 0)";
const ALBUM_STARS: &str = "coalesce((SELECT stars FROM album_ratings WHERE album_id = t.album_id), 0)";
const TEMPO: &str = "(SELECT f.bpm FROM audio_features f WHERE f.track_id = t.id AND f.bpm IS NOT NULL ORDER BY f.version DESC, f.analyzer LIMIT 1)";
const DESCRIBED: &str = "t.external_id, t.codec, t.bit_depth, t.sample_rate_hz";

/// What a definition is read against.
#[derive(Clone, Debug, Default)]
pub(crate) struct Moment {
    /// Unix time the windows of days count back from.
    pub now: i64,
    /// The genres the library has, as written.
    pub genres: Vec<String>,
}

/// SQL and its parameters, in order.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Sql {
    pub text: String,
    pub args: Vec<Value>,
}

/// One rule compiled.
enum Piece {
    /// A `SELECT` of track ids.
    Set(Sql),
    /// A condition on the row.
    Test(Sql),
}

impl Piece {
    fn condition(self) -> Sql {
        match self {
            Piece::Set(set) => Sql { text: format!("t.id IN ({})", set.text), args: set.args },
            Piece::Test(test) => test,
        }
    }

    fn opposite(self) -> Piece {
        let holds = self.condition();
        Piece::Test(Sql { text: format!("(({}) IS NOT TRUE)", holds.text), args: holds.args })
    }
}

fn set(text: impl Into<String>, args: Vec<Value>) -> Piece {
    Piece::Set(Sql { text: text.into(), args })
}

fn test(text: impl Into<String>, args: Vec<Value>) -> Piece {
    Piece::Test(Sql { text: text.into(), args })
}

fn marks(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// The tracks a definition may choose from: present, in a source that is on
/// and in its scope. `hidden` is the blacklist's own clause.
pub(crate) fn eligible(scope: &SourceScope, hidden: &str) -> Sql {
    let mut text = String::from("t.present = 1 AND t.source_id IN (SELECT id FROM sources WHERE enabled = 1");
    let mut args = Vec::new();
    let (sign, keys): (&str, &[String]) = match scope {
        SourceScope::AllEnabled => ("", &[]),
        SourceScope::Include(keys) => ("IN", keys),
        SourceScope::Exclude(keys) => ("NOT IN", keys),
    };
    if !keys.is_empty() {
        text.push_str(&format!(" AND provider || ':' || instance {sign} ({})", marks(keys.len())));
        args.extend(keys.iter().cloned().map(Value::Text));
    }
    text.push(')');
    text.push_str(hidden);
    Sql { text, args }
}

/// The condition a group makes. A group without rules holds for every track.
pub(crate) fn group(group: &RuleGroup, at: &Moment) -> Sql {
    piece_of_group(group, at).condition()
}

/// The condition one rule makes by itself.
pub(crate) fn node(node: &RuleNode, at: &Moment) -> Sql {
    piece(node, at).condition()
}

fn piece(node: &RuleNode, at: &Moment) -> Piece {
    match node {
        RuleNode::Condition(condition) => leaf(condition, at),
        RuleNode::Group(group) => piece_of_group(group, at),
    }
}

fn piece_of_group(group: &RuleGroup, at: &Moment) -> Piece {
    if group.rules.is_empty() {
        return test("1", Vec::new());
    }
    let pieces: Vec<Piece> = group.rules.iter().map(|rule| piece(rule, at)).collect();
    match group.match_mode {
        MatchMode::All => joined(pieces, " AND "),
        MatchMode::Any => any(pieces),
        MatchMode::None => any(pieces).opposite(),
    }
}

/// Sets alone are one `UNION`, so each keeps its own index: on 34,000
/// tracks that was 6 ms against 86 for the `OR` (`store::query`).
fn any(pieces: Vec<Piece>) -> Piece {
    if pieces.iter().all(|piece| matches!(piece, Piece::Set(_))) {
        let mut out = Sql::default();
        for piece in pieces {
            let Piece::Set(one) = piece else { unreachable!("only sets are left") };
            if !out.text.is_empty() { out.text.push_str(" UNION "); }
            out.text.push_str(&one.text);
            out.args.extend(one.args);
        }
        return Piece::Set(out);
    }
    joined(pieces, " OR ")
}

fn joined(pieces: Vec<Piece>, with: &str) -> Piece {
    let mut texts = Vec::with_capacity(pieces.len());
    let mut args = Vec::new();
    for piece in pieces {
        let one = piece.condition();
        texts.push(one.text);
        args.extend(one.args);
    }
    test(format!("({})", texts.join(with)), args)
}

fn leaf(condition: &Condition, at: &Moment) -> Piece {
    use Operator as O;
    let positive = |op| Condition { op, ..condition.clone() };
    match condition.op {
        O::IsNot => holds(&positive(O::Is), at).opposite(),
        O::NotIn => holds(&positive(O::In), at).opposite(),
        O::NotContains => holds(&positive(O::Contains), at).opposite(),
        O::IsNotEmpty => holds(&positive(O::IsEmpty), at).opposite(),
        O::NotEqual => holds(&positive(O::Equal), at).opposite(),
        O::NotWithinDays => holds(&positive(O::WithinDays), at).opposite(),
        O::IsFalse => holds(&positive(O::IsTrue), at).opposite(),
        _ => holds(condition, at),
    }
}

/// A rule whose operator says what is, never what is not.
fn holds(condition: &Condition, at: &Moment) -> Piece {
    let (op, value) = (condition.op, &condition.value);
    match condition.field {
        Field::Genre => genre(condition, at),
        Field::Composer => named(op, value, "SELECT track_id FROM track_composers", "composer_id", "composers"),
        Field::Tag => tag(op, value),
        Field::Label => match op {
            Operator::IsEmpty => test("coalesce(t.label, '') = ''", Vec::new()),
            Operator::Contains => contains("t.label", value),
            _ => {
                let names = texts(value);
                set(format!("SELECT id FROM tracks WHERE label COLLATE NOCASE IN ({})", marks(names.len())), names)
            }
        },
        Field::Artist => artist(op, value),
        Field::Title => match op {
            Operator::Contains => contains("t.title", value),
            Operator::HasWords => words("title", value),
            _ => equals("t.title", value),
        },
        Field::Album => match op {
            Operator::IsEmpty => test("coalesce(a.title, '') = ''", Vec::new()),
            Operator::Contains => contains("a.title", value),
            Operator::HasWords => words("album", value),
            _ => equals("a.title", value),
        },
        Field::Year => number(YEAR, op, value, 1),
        Field::TrackRating => number(TRACK_STARS, op, value, 1),
        Field::AlbumRating => number(ALBUM_STARS, op, value, 1),
        Field::PlayCount => plays(op, value),
        Field::LastPlayed => match op {
            Operator::Never => set("SELECT track_id FROM track_rollup WHERE last_played IS NOT NULL", Vec::new()).opposite(),
            _ => {
                let Sql { text, args } = date("last_played", op, value, at.now);
                set(format!("SELECT track_id FROM track_rollup WHERE {text}"), args)
            }
        },
        Field::AddedAt => Piece::Test(date("t.added_at", op, value, at.now)),
        Field::Format => {
            let names = texts(value);
            test(format!("chilpa_format({DESCRIBED}) IN ({})", marks(names.len())), names)
        }
        Field::Quality => {
            let ranks: Vec<Value> = strings(value).iter().filter_map(|name| rank(name)).map(Value::Integer).collect();
            test(format!("chilpa_quality({DESCRIBED}) IN ({})", marks(ranks.len())), ranks)
        }
        Field::BitDepth => number("t.bit_depth", op, value, 1),
        Field::SampleRate => number("t.sample_rate_hz", op, value, 1),
        Field::DurationSec => {
            // 0 is a length nobody knows, not a short track.
            let Sql { text, args } = number("t.duration_ms", op, value, 1000).condition();
            test(format!("(t.duration_ms > 0 AND {text})"), args)
        }
        Field::Bpm => match op {
            Operator::IsEmpty => set("SELECT track_id FROM audio_features WHERE bpm IS NOT NULL", Vec::new()).opposite(),
            _ => {
                let Sql { text, args } = number("bpm", op, value, 1).condition();
                set(format!("SELECT track_id FROM audio_features WHERE {text}"), args)
            }
        },
        Field::ReleaseType => {
            let names = texts(value);
            set(format!("SELECT id FROM tracks WHERE album_id IN (SELECT b.id FROM albums b JOIN tracks f ON f.album_id = b.id AND f.present = 1
                GROUP BY b.id HAVING chilpa_release_kind(b.title, b.album_artist, count(*), coalesce(sum(f.duration_ms), 0)) IN ({}))", marks(names.len())), names)
        }
        Field::Favorite => set("SELECT track_id FROM track_favorites", Vec::new()),
        Field::Explicit => match strings(value).first().map(String::as_str) {
            Some("explicit") => test("t.explicit = 1", Vec::new()),
            Some("clean") => test("t.explicit = 0", Vec::new()),
            _ => test("t.explicit IS NULL", Vec::new()),
        },
    }
}

fn strings(value: &ConditionValue) -> Vec<String> {
    match value {
        ConditionValue::Text(text) => vec![text.trim().to_string()],
        ConditionValue::TextList(list) => list.iter().map(|text| text.trim().to_string()).collect(),
        _ => Vec::new(),
    }
}

fn texts(value: &ConditionValue) -> Vec<Value> {
    strings(value).into_iter().map(Value::Text).collect()
}

fn folded(value: &ConditionValue) -> Value {
    Value::Text(fold(&strings(value).join(" ")))
}

/// A column folded as `fold` does. Plain ASCII only needs lower case, which
/// SQLite does itself: most names, and many times faster.
fn folding(column: &str) -> String {
    format!("CASE WHEN ({column}) NOT GLOB '*[^ -~]*' THEN lower({column}) ELSE chilpa_fold(coalesce({column}, '')) END")
}

fn contains(column: &str, value: &ConditionValue) -> Piece {
    test(format!("instr({}, ?) > 0", folding(column)), vec![folded(value)])
}

fn equals(column: &str, value: &ConditionValue) -> Piece {
    test(format!("trim({}) = ?", folding(column)), vec![folded(value)])
}

/// The words typed, and what is between quotes as one run of words.
fn runs(text: &str) -> Vec<String> {
    text.split('"').enumerate()
        .flat_map(|(i, part)| if i % 2 == 1 { vec![part.trim().to_string()] } else { part.split_whitespace().map(str::to_string).collect() })
        .filter(|run| !run.is_empty()).collect()
}

/// Every word starts a word of the column, from the full-text index; words
/// between quotes go together and in their order.
fn words(column: &str, value: &ConditionValue) -> Piece {
    let mut quoted: Vec<String> = strings(value).iter().flat_map(|text| runs(text)).map(|run| format!("\"{run}\"*")).collect();
    // Quotes with nothing in them are found nowhere.
    if quoted.is_empty() { quoted.push("\"\"".into()); }
    set("SELECT rowid FROM track_search WHERE track_search MATCH ?", vec![Value::Text(format!("{{{column}}} : ({})", quoted.join(" ")))])
}

/// A name from a table of names that `links` ties to tracks by `key`.
fn named(op: Operator, value: &ConditionValue, links: &str, key: &str, table: &str) -> Piece {
    match op {
        Operator::IsEmpty => set(links, Vec::new()).opposite(),
        Operator::Contains => set(format!("{links} WHERE {key} IN (SELECT id FROM {table} WHERE instr(chilpa_fold(name), ?) > 0)"), vec![folded(value)]),
        _ => {
            let names = texts(value);
            set(format!("{links} WHERE {key} IN (SELECT id FROM {table} WHERE name COLLATE NOCASE IN ({}))", marks(names.len())), names)
        }
    }
}

/// "Hip-Hop" with "hip hop" and the names MusicBrainz knows it by, when the
/// library does not have the name as written; `exact` never widens.
fn genre(condition: &Condition, at: &Moment) -> Piece {
    let links = "SELECT track_id FROM track_genres";
    if matches!(condition.op, Operator::IsEmpty | Operator::Contains) {
        return named(condition.op, &condition.value, links, "genre_id", "genres");
    }
    let mut names = strings(&condition.value);
    if !condition.exact {
        let mut wider = Vec::new();
        for name in &names {
            if at.genres.iter().any(|known| known.eq_ignore_ascii_case(name)) { continue; }
            let key = genre_key(name);
            let same = aliases::bundled().names_of(&key);
            wider.extend(at.genres.iter().filter(|known| same.contains(&genre_key(known).as_str())).cloned());
        }
        names.extend(wider);
    }
    named(Operator::In, &ConditionValue::TextList(names), links, "genre_id", "genres")
}

/// A record's tag counts for its tracks.
fn tag(op: Operator, value: &ConditionValue) -> Piece {
    let every = "SELECT track_id FROM track_tags WHERE {} UNION SELECT r.id FROM tracks r JOIN album_tags x ON x.album_id = r.album_id WHERE {}";
    if op == Operator::IsEmpty {
        return set(every.replace("{}", "1"), Vec::new()).opposite();
    }
    let names = texts(value);
    let chosen = format!("tag_id IN (SELECT id FROM tags WHERE name COLLATE NOCASE IN ({}))", marks(names.len()));
    set(every.replace("{}", &chosen), [names.clone(), names].concat())
}

/// Who the track or its record is credited to. Not every track of a record
/// the artist plays one song on, which is what Refine finds.
fn artist(op: Operator, value: &ConditionValue) -> Piece {
    if op == Operator::HasWords {
        return words("artist", value);
    }
    let (credited, loose, args) = if op == Operator::Contains {
        ("artist IN (SELECT artist FROM (SELECT DISTINCT artist FROM album_artist_rollup) WHERE instr(chilpa_fold(artist), ?) > 0)".to_string(),
            "instr(chilpa_fold(name), ?) > 0".to_string(), vec![folded(value)])
    } else {
        let names = texts(value);
        let listed = format!("IN ({})", marks(names.len()));
        (format!("artist {listed}"), format!("name COLLATE NOCASE {listed}"), names)
    };
    set(format!("SELECT track_id FROM album_members WHERE {credited}
        UNION SELECT id FROM (SELECT l.id AS id, coalesce(p.name, trim(l.artist)) AS name FROM tracks l
            LEFT JOIN credit_parts p ON p.credit = trim(l.artist) WHERE l.album_id IS NULL AND trim(l.artist) <> '') WHERE {loose}"),
        [args.clone(), args].concat())
}

/// A comparison of a column, whose unit is `scale` of the rule's.
fn number(column: &str, op: Operator, value: &ConditionValue, scale: i64) -> Piece {
    let whole = |n: i64| Value::Integer(n.saturating_mul(scale));
    let args = match value {
        ConditionValue::Int(n) => vec![whole(*n)],
        ConditionValue::Float(n) => vec![Value::Real(*n)],
        ConditionValue::IntRange(range) => vec![whole(range.from), whole(range.to)],
        ConditionValue::FloatRange(range) => vec![Value::Real(range.from), Value::Real(range.to)],
        _ => Vec::new(),
    };
    let compared = match op {
        Operator::IsEmpty => return test(format!("({column}) IS NULL"), Vec::new()),
        Operator::GreaterThan => "> ?",
        Operator::GreaterOrEqual => ">= ?",
        Operator::LessThan => "< ?",
        Operator::LessOrEqual => "<= ?",
        Operator::Between => "BETWEEN ? AND ?",
        _ => "= ?",
    };
    test(format!("({column}) {compared}"), args)
}

/// A track nobody played has no row to count, so a rule that zero meets is
/// asked of the track, and any other of the index of plays.
fn plays(op: Operator, value: &ConditionValue) -> Piece {
    let zero = match (op, value) {
        (Operator::Between, ConditionValue::IntRange(range)) => range.from <= 0,
        (Operator::GreaterThan, ConditionValue::Int(n)) => 0 > *n,
        (Operator::LessThan, ConditionValue::Int(n)) => 0 < *n,
        (Operator::LessOrEqual, ConditionValue::Int(_)) => true,
        (_, ConditionValue::Int(n)) => *n <= 0,
        _ => true,
    };
    if zero {
        return number("coalesce(e.plays, 0)", op, value, 1);
    }
    let Sql { text, args } = number("plays", op, value, 1).condition();
    set(format!("SELECT track_id FROM track_rollup WHERE {text}"), args)
}

fn date(column: &str, op: Operator, value: &ConditionValue, now: i64) -> Sql {
    let at = |n: i64| Value::Integer(n);
    let (compared, args) = match (op, value) {
        (Operator::WithinDays, ConditionValue::Int(days)) => (">= ?", vec![at(now.saturating_sub(days.saturating_mul(SECONDS_PER_DAY)))]),
        (Operator::Before, ConditionValue::Int(moment)) => ("< ?", vec![at(*moment)]),
        (Operator::After, ConditionValue::Int(moment)) => ("> ?", vec![at(*moment)]),
        (Operator::Between, ConditionValue::IntRange(range)) => ("BETWEEN ? AND ?", vec![at(range.from), at(range.to)]),
        _ => ("IS NULL AND 0", Vec::new()),
    };
    Sql { text: format!("{column} {compared}"), args }
}

fn rank(quality: &str) -> Option<i64> {
    crate::model::QUALITIES.iter().position(|name| *name == quality).map(|at| at as i64 + 1)
}

/// The `ORDER BY` of a definition. What a track lacks goes last either way,
/// and the record's own order decides between equals.
pub(crate) fn order(sort: SortSpec) -> String {
    let down = if sort.direction == SortDirection::Desc { " DESC" } else { "" };
    let missing_last = |column: &str| format!("({column}) IS NULL, ({column}){down}");
    let first = match sort.field {
        SortField::Random => return "random()".into(),
        SortField::Artist => format!("coalesce(a.artist_key, t.artist_key){down}, coalesce(a.album_artist, t.artist) COLLATE NOCASE{down}, {YEAR}, a.title_key"),
        SortField::Album => format!("a.title_key IS NULL, a.title_key{down}"),
        SortField::Title => format!("t.title_key{down}"),
        SortField::Year => format!("{}, a.title_key", missing_last(YEAR)),
        SortField::AddedAt => format!("t.added_at{down}, a.title_key"),
        SortField::PlayCount => format!("coalesce(e.plays, 0){down}, t.title_key"),
        SortField::LastPlayed => missing_last("e.last_played"),
        SortField::Duration => format!("t.duration_ms <= 0, t.duration_ms{down}"),
        SortField::TrackRating => format!("{TRACK_STARS}{down}, t.title_key"),
        SortField::AlbumRating => format!("{ALBUM_STARS}{down}, a.title_key"),
        SortField::BitDepth => missing_last("t.bit_depth"),
        SortField::SampleRate => missing_last("t.sample_rate_hz"),
        SortField::Bpm => missing_last(TEMPO),
    };
    format!("{first}, t.album_id, {PLACE}, t.id")
}

/// Whether the rules name a genre, so its names have to be read first.
pub(crate) fn asks_genre(definition: &Definition) -> bool {
    asks(&definition.root, Field::Genre)
}

pub(crate) fn asks(group: &RuleGroup, field: Field) -> bool {
    group.rules.iter().any(|rule| match rule {
        RuleNode::Condition(condition) => condition.field == field,
        RuleNode::Group(inner) => asks(inner, field),
    })
}
