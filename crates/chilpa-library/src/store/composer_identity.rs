//! Who a composer credit names. What files, the editor and overlays say is
//! kept as they say it (`composer_credits`, `album_composer_credits`); the
//! composers are worked out from all of it at once by [`rebuild`], so the
//! order things were read in never changes who is who.
//!
//! - A record is classical when one of its genres is in the Classical
//!   family (`chilpa_genres::is_classical`); a track with no record goes by
//!   its own genres. A work, roles, a lyricist or an id do not count.
//! - A credit with no id is, on a classical record, the classical table's
//!   composer ("J.S. Bach", "Bach, Johann Sebastian" and "Haydn" are who the
//!   table says); elsewhere only the table's own name or one of its aliases
//!   that is a full name ("Johann Sebastian Bach") reaches the table. Any
//!   other credit names who it says, as written.
//! - A credit with an id is shown as written, never as the table has it.
//! - Credits are one person when they share an id or a key (what is shown,
//!   folded). An id's key draws credits only when it is a full name:
//!   "Haydn" with an id draws nobody.
//! - Two ids in one group are two people. A credit there with no id goes to
//!   the one whose name is its spelling, when exactly one is; otherwise it
//!   is a person of its own.
//! - A person is called by the best of its names ([`rank`]); people with one
//!   name tell themselves apart by their ids.
//!
//! Only present tracks take part: a file that went away stops shaping its
//! composer, and comes back with its credits when it does.

use crate::classical::{composer_credited_as, composer_key, full_name, is_excluded_composer, is_placeholder_composer, is_table_name};
use rusqlite::{params, Connection};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// The rule [`rebuild`] follows. A library whose composers were worked out
/// by another one (or not yet) is rebuilt when it opens; raise it with a
/// schema step that sets the stored rule to 0, so that happens behind the
/// upgrade's cover.
pub(crate) const RULE: i64 = 2;

/// Says the composers no longer match the credits: what writes credits,
/// genres or a track's record calls it, and the next [`rebuild`] settles it.
pub(crate) fn mark_stale(conn: &Connection) -> rusqlite::Result<()> {
    conn.prepare_cached("UPDATE composer_rule SET rule = 0 WHERE rule <> 0")?.execute([])?;
    Ok(())
}

/// Whether the composers were worked out by this rule from the credits as
/// they are.
pub(crate) fn settled(conn: &Connection) -> rusqlite::Result<bool> {
    let rule: i64 = conn.prepare_cached("SELECT coalesce(max(rule), 0) FROM composer_rule")?.query_row([], |r| r.get(0))?;
    Ok(rule == RULE)
}

/// Works the composers out again when something changed under them since
/// the last time, in the caller's transaction. Says whether it did.
pub(crate) fn settle(conn: &Connection) -> rusqlite::Result<bool> {
    if settled(conn)? {
        return Ok(false);
    }
    rebuild(conn)?;
    Ok(true)
}

/// A track's credits, replacing what it had: a value with several names is
/// split as `split_composers` says. An id or a sort name goes to a name only
/// when the file gives one per name; by position otherwise, the id of one of
/// two writers would land on a credit that names both.
pub(crate) fn replace_track_credits(
    conn: &Connection,
    track_id: i64,
    composers: &[String],
    ids: &[String],
    sorts: &[String],
    origin: &str,
) -> rusqlite::Result<()> {
    let names = super::split_composers(composers);
    let paired = |list: &[String], index: usize| {
        if list.len() == names.len() { list.get(index).map(|value| value.trim().to_string()).filter(|value| !value.is_empty()) } else { None }
    };
    let wanted: Vec<(String, Option<String>, Option<String>)> =
        names.iter().enumerate().map(|(index, name)| (name.clone(), paired(ids, index), paired(sorts, index))).collect();
    let kept: Vec<(String, Option<String>, Option<String>)> = conn
        .prepare_cached("SELECT credit, mbid, sort_name FROM composer_credits WHERE track_id = ?1 ORDER BY position")?
        .query_map(params![track_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if kept == wanted {
        conn.prepare_cached("UPDATE composer_credits SET origin = ?2 WHERE track_id = ?1 AND origin <> ?2")?
            .execute(params![track_id, origin])?;
        return Ok(());
    }
    conn.prepare_cached("DELETE FROM composer_credits WHERE track_id = ?1")?.execute(params![track_id])?;
    let mut insert = conn.prepare_cached(
        "INSERT INTO composer_credits (track_id, position, credit, mbid, sort_name, origin) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (position, (name, mbid, sort)) in wanted.iter().enumerate() {
        insert.execute(params![track_id, position as i64, name, mbid, sort, origin])?;
    }
    mark_stale(conn)
}

/// A record's own composer credits (`ALBUMCOMPOSER`), replacing what it had.
pub(crate) fn replace_album_credits(conn: &Connection, album_id: i64, composers: &[String], origin: &str) -> rusqlite::Result<()> {
    let names: Vec<String> = super::split_composers(composers).into_iter().filter(|name| !is_excluded_composer(name)).collect();
    let kept: Vec<(String, String)> = conn
        .prepare_cached("SELECT credit, origin FROM album_composer_credits WHERE album_id = ?1 ORDER BY position")?
        .query_map(params![album_id], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    if kept.iter().map(|(credit, from)| (credit.as_str(), from.as_str())).eq(names.iter().map(|name| (name.as_str(), origin))) {
        return Ok(());
    }
    conn.prepare_cached("DELETE FROM album_composer_credits WHERE album_id = ?1")?.execute(params![album_id])?;
    let mut insert =
        conn.prepare_cached("INSERT INTO album_composer_credits (album_id, position, credit, origin) VALUES (?1, ?2, ?3, ?4)")?;
    for (position, name) in names.iter().enumerate() {
        insert.execute(params![album_id, position as i64, name, origin])?;
    }
    mark_stale(conn)
}

/// One credit, where it sits and what it is read as.
struct Credit {
    track: Option<i64>,
    album: Option<i64>,
    position: i64,
    origin: String,
    spelled: String,
    mbid: Option<String>,
    sort: Option<String>,
    classical: bool,
    shown: String,
    key: String,
    draws: bool,
}

/// The spelling with its spaces made plain: one space between words.
fn tidy(name: &str) -> String {
    name.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The order names are chosen by, best last: the table's own spelling, no
/// comma, more letters and digits, capitals mixed with small letters, more
/// letters outside ASCII, and then the smaller one, byte by byte.
fn rank(name: &str) -> (bool, bool, usize, bool, usize, Reverse<&str>) {
    let table = is_table_name(name);
    let mixed = name.chars().any(char::is_uppercase) && name.chars().any(char::is_lowercase);
    let accented =
        name.chars().filter(|c| !c.is_ascii() && (c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(c))).count();
    (table, !name.contains(','), name.chars().filter(|c| c.is_alphanumeric()).count(), mixed, accented, Reverse(name))
}

fn best<'a>(names: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    names.max_by(|a, b| rank(a).cmp(&rank(b)))
}

fn find(parent: &mut [usize], at: usize) -> usize {
    let mut root = at;
    while parent[root] != root {
        root = parent[root];
    }
    let mut at = at;
    while parent[at] != root {
        let next = parent[at];
        parent[at] = root;
        at = next;
    }
    root
}

fn join(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(parent, a), find(parent, b));
    if a != b {
        let (low, high) = if a < b { (a, b) } else { (b, a) };
        parent[high] = low;
    }
}

/// A person as [`people`] works it out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Person {
    pub key: String,
    pub name: String,
    pub mbid: Option<String>,
    pub sort_name: Option<String>,
    /// One of its credits is on a classical record; its name alone, even
    /// the table's, does not make it classical.
    pub classical: bool,
    /// The credits it gathered, by their place in the list given.
    credits: Vec<usize>,
}

/// The people the credits name. A pure function: the same credits in any
/// order give the same people.
fn people(credits: &[Credit]) -> Vec<Person> {
    let mut parent: Vec<usize> = (0..credits.len()).collect();
    let mut by_id: HashMap<&str, usize> = HashMap::new();
    let mut by_key: HashMap<&str, usize> = HashMap::new();
    for (at, credit) in credits.iter().enumerate() {
        if let Some(mbid) = credit.mbid.as_deref() {
            match by_id.get(mbid) {
                Some(&first) => join(&mut parent, first, at),
                None => {
                    by_id.insert(mbid, at);
                }
            }
        }
        if credit.draws && !credit.key.is_empty() {
            match by_key.get(credit.key.as_str()) {
                Some(&first) => join(&mut parent, first, at),
                None => {
                    by_key.insert(credit.key.as_str(), at);
                }
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for at in 0..credits.len() {
        let root = find(&mut parent, at);
        groups.entry(root).or_default().push(at);
    }

    let mut found: Vec<Person> = Vec::new();
    for members in groups.into_values() {
        let ids: BTreeSet<&str> = members.iter().filter_map(|at| credits[*at].mbid.as_deref()).collect();
        if ids.len() <= 1 {
            found.push(person(credits, members, ids.into_iter().next()));
            continue;
        }
        // Two people or more: each id keeps its own credits, and a credit
        // with no id goes where its spelling is the name.
        let mut of_id: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        let mut without: Vec<usize> = Vec::new();
        for at in members {
            match credits[at].mbid.as_deref() {
                Some(mbid) => of_id.entry(mbid).or_default().push(at),
                None => without.push(at),
            }
        }
        let named_as: Vec<(&str, String)> = of_id
            .iter()
            .map(|(mbid, own)| (*mbid, composer_key(best(own.iter().map(|at| credits[*at].shown.as_str())).unwrap_or_default())))
            .collect();
        let mut alone: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for at in without {
            let key = credits[at].key.as_str();
            let mut reached = named_as.iter().filter(|(_, name)| name == key).map(|(mbid, _)| *mbid);
            match (reached.next(), reached.next()) {
                (Some(mbid), None) => of_id.get_mut(mbid).expect("an id of this group").push(at),
                _ => alone.entry(key).or_default().push(at),
            }
        }
        for (mbid, own) in of_id {
            found.push(person(credits, own, Some(mbid)));
        }
        for own in alone.into_values() {
            found.push(person(credits, own, None));
        }
    }
    found.sort_by(|a, b| a.key.cmp(&b.key));
    distinguish(&mut found);
    found
}

fn person(credits: &[Credit], members: Vec<usize>, mbid: Option<&str>) -> Person {
    let name = best(members.iter().map(|at| credits[*at].shown.as_str())).unwrap_or_default().to_string();
    let sort_name = members
        .iter()
        .filter(|at| credits[**at].sort.is_some())
        .max_by(|a, b| rank(&credits[**a].shown).cmp(&rank(&credits[**b].shown)))
        .and_then(|at| credits[*at].sort.clone());
    let classical = members.iter().any(|at| credits[*at].classical);
    let key = match mbid {
        Some(mbid) => format!("id:{mbid}"),
        None => format!("name:{}", credits[members[0]].key),
    };
    Person { key, name, mbid: mbid.map(str::to_string), sort_name, classical, credits: members }
}

/// People who would share a name (the column ignores ASCII case) are told
/// apart by their ids: the one with no id keeps the name; each one with an
/// id shows the start of it after the name.
fn distinguish(found: &mut [Person]) {
    let mut by_name: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (at, person) in found.iter().enumerate() {
        by_name.entry(person.name.to_ascii_lowercase()).or_default().push(at);
    }
    for (_, mut sharing) in by_name.into_iter().filter(|(_, sharing)| sharing.len() > 1) {
        sharing.sort_by(|a, b| (found[*a].mbid.is_some(), &found[*a].mbid).cmp(&(found[*b].mbid.is_some(), &found[*b].mbid)));
        for at in sharing {
            if let Some(mbid) = found[at].mbid.clone() {
                found[at].name = format!("{} ({})", found[at].name, mbid.get(..8).unwrap_or(&mbid));
            }
        }
    }
    // Whatever still collides -- two ids that start alike, a name that is
    // someone's name with an id after it -- takes its whole id, then a number.
    let mut taken: HashSet<String> = HashSet::new();
    let mut order: Vec<usize> = (0..found.len()).collect();
    order.sort_by(|a, b| (found[*a].name.contains(" ("), &found[*a].key).cmp(&(found[*b].name.contains(" ("), &found[*b].key)));
    for at in order {
        if taken.insert(found[at].name.to_ascii_lowercase()) {
            continue;
        }
        let plain = found[at].name.clone();
        let mut candidates: Vec<String> = found[at].mbid.iter().map(|mbid| format!("{plain} ({mbid})")).collect();
        candidates.extend((2..).take(1000).map(|n| format!("{plain} ({n})")));
        let name = candidates.into_iter().find(|name| !taken.contains(&name.to_ascii_lowercase())).unwrap_or(plain);
        taken.insert(name.to_ascii_lowercase());
        found[at].name = name;
    }
}

/// The records and the tracks with no record that are classical: one of
/// their present tracks has a genre of the Classical family.
fn classical_context(conn: &Connection) -> rusqlite::Result<(HashSet<i64>, HashSet<i64>)> {
    let genres: Vec<(i64, String)> =
        conn.prepare("SELECT id, name FROM genres")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let ids: Vec<String> = genres.into_iter().filter(|(_, name)| chilpa_genres::is_classical(name)).map(|(id, _)| id.to_string()).collect();
    let (mut albums, mut tracks) = (HashSet::new(), HashSet::new());
    if ids.is_empty() {
        return Ok((albums, tracks));
    }
    let sql = format!(
        "SELECT DISTINCT t.id, t.album_id FROM track_genres tg JOIN tracks t ON t.id = tg.track_id
          WHERE t.present = 1 AND tg.genre_id IN ({})",
        ids.join(",")
    );
    let mut statement = conn.prepare(&sql)?;
    let rows = statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<i64>>(1)?)))?;
    for row in rows {
        match row? {
            (_, Some(album)) => {
                albums.insert(album);
            }
            (track, None) => {
                tracks.insert(track);
            }
        }
    }
    Ok((albums, tracks))
}

/// Every credit of a present track and of a record with one, read as the
/// rule says.
fn credits(conn: &Connection) -> rusqlite::Result<Vec<Credit>> {
    let (classical_albums, classical_tracks) = classical_context(conn)?;
    let classical = |track: Option<i64>, album: Option<i64>| match album {
        Some(album) => classical_albums.contains(&album),
        None => track.is_some_and(|track| classical_tracks.contains(&track)),
    };
    let mut found = Vec::new();
    let mut statement = conn.prepare(
        "SELECT cc.track_id, t.album_id, cc.position, cc.credit, cc.mbid, cc.sort_name, cc.origin
           FROM composer_credits cc JOIN tracks t ON t.id = cc.track_id
          WHERE t.present = 1 ORDER BY cc.track_id, cc.position",
    )?;
    let rows = statement.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, i64>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, String>(6)?,
        ))
    })?;
    for row in rows {
        let (track, album, position, spelled, mbid, sort, origin) = row?;
        found.push(credit(Some(track), album, position, &spelled, mbid, sort, origin, classical(Some(track), album)));
    }
    let mut statement = conn.prepare(
        "SELECT ac.album_id, ac.position, ac.credit, ac.origin FROM album_composer_credits ac
          WHERE EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = ac.album_id AND t.present = 1)
          ORDER BY ac.album_id, ac.position",
    )?;
    let rows = statement.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?, r.get::<_, String>(2)?, r.get::<_, String>(3)?)))?;
    for row in rows {
        let (album, position, spelled, origin) = row?;
        found.push(credit(None, Some(album), position, &spelled, None, None, origin, classical(None, Some(album))));
    }
    found.retain(|credit| !credit.spelled.is_empty() && !is_placeholder_composer(&credit.spelled));
    Ok(found)
}

#[allow(clippy::too_many_arguments)]
fn credit(
    track: Option<i64>,
    album: Option<i64>,
    position: i64,
    spelled: &str,
    mbid: Option<String>,
    sort: Option<String>,
    origin: String,
    classical: bool,
) -> Credit {
    let spelled = tidy(spelled);
    let mbid = mbid.map(|mbid| mbid.trim().to_ascii_lowercase()).filter(|mbid| !mbid.is_empty());
    let sort = sort.map(|sort| tidy(&sort)).filter(|sort| !sort.is_empty());
    let (shown, draws) = match mbid {
        Some(_) => (spelled.clone(), full_name(&spelled)),
        None => (composer_credited_as(&spelled, classical), true),
    };
    let key = composer_key(&shown);
    Credit { track, album, position, origin, spelled, mbid, sort, classical, shown, key, draws }
}

/// A record's composers when it names none itself: the ones of its present
/// tracks, leaving out anonymous and traditional; when the ones on more than
/// one track cover at least half of them, only those. Most tracks first.
fn rollup(tracks_of: &BTreeMap<i64, BTreeSet<usize>>, names: &[Person]) -> Vec<usize> {
    let mut all: HashSet<i64> = HashSet::new();
    let mut by_person: BTreeMap<usize, BTreeSet<i64>> = BTreeMap::new();
    for (track, persons) in tracks_of {
        for person in persons.iter().filter(|person| !is_excluded_composer(&names[**person].name)) {
            all.insert(*track);
            by_person.entry(*person).or_default().insert(*track);
        }
    }
    let multi: HashSet<i64> = by_person.values().filter(|tracks| tracks.len() > 1).flatten().copied().collect();
    let only_multi = !multi.is_empty() && multi.len() * 2 >= all.len();
    let mut chosen: Vec<(usize, usize)> =
        by_person.into_iter().filter(|(_, tracks)| !only_multi || tracks.len() > 1).map(|(person, tracks)| (person, tracks.len())).collect();
    chosen.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| names[a.0].name.cmp(&names[b.0].name)));
    chosen.into_iter().map(|(person, _)| person).collect()
}

/// What `rebuild` writes, before ids are known: the people, the tracks
/// each one is linked to and each record's composers in order.
struct Shelf {
    people: Vec<Person>,
    links: BTreeSet<(i64, usize)>,
    records: BTreeMap<i64, Vec<(usize, String)>>,
}

fn shelf(credits: &[Credit]) -> Shelf {
    let people = people(credits);
    let mut of_credit = vec![0usize; credits.len()];
    for (at, person) in people.iter().enumerate() {
        for credit in &person.credits {
            of_credit[*credit] = at;
        }
    }
    let mut links = BTreeSet::new();
    let mut named_records: BTreeMap<i64, Vec<(i64, usize, String)>> = BTreeMap::new();
    let mut tracks_of: BTreeMap<i64, BTreeMap<i64, BTreeSet<usize>>> = BTreeMap::new();
    for (at, credit) in credits.iter().enumerate() {
        let person = of_credit[at];
        match credit.track {
            Some(track) => {
                links.insert((track, person));
                if let Some(album) = credit.album {
                    tracks_of.entry(album).or_default().entry(track).or_default().insert(person);
                }
            }
            None => {
                if let Some(album) = credit.album {
                    named_records.entry(album).or_default().push((credit.position, person, credit.origin.clone()));
                }
            }
        }
    }
    let mut records: BTreeMap<i64, Vec<(usize, String)>> = BTreeMap::new();
    for (album, mut named) in named_records {
        named.sort();
        let mut seen = HashSet::new();
        records.insert(album, named.into_iter().filter(|(_, person, _)| seen.insert(*person)).map(|(_, person, origin)| (person, origin)).collect());
    }
    for (album, tracks) in tracks_of {
        records.entry(album).or_insert_with(|| rollup(&tracks, &people).into_iter().map(|person| (person, "rollup".to_string())).collect());
    }
    Shelf { people, links, records }
}

/// Works the composers out again from every credit and writes what changed:
/// the people and which tracks and records name each one. A person keeps
/// its row while it keeps its key (`person_key`: its id, or its folded name
/// when it has none). Running it twice writes nothing the second time. Runs
/// in the caller's transaction.
pub(crate) fn rebuild(conn: &Connection) -> rusqlite::Result<()> {
    let credits = credits(conn)?;
    let shelf = shelf(&credits);
    write(conn, &shelf)?;
    conn.prepare_cached("UPDATE composer_rule SET rule = ?1 WHERE rule <> ?1")?.execute(params![RULE])?;
    Ok(())
}

struct Stored {
    id: i64,
    name: String,
    mbid: Option<String>,
    sort_name: Option<String>,
    key: Option<String>,
    classical: bool,
}

fn write(conn: &Connection, shelf: &Shelf) -> rusqlite::Result<()> {
    let stored: Vec<Stored> = conn
        .prepare("SELECT id, name, mbid, sort_name, person_key, classical FROM composers ORDER BY id")?
        .query_map([], |r| {
            Ok(Stored { id: r.get(0)?, name: r.get(1)?, mbid: r.get(2)?, sort_name: r.get(3)?, key: r.get(4)?, classical: r.get(5)? })
        })?
        .collect::<rusqlite::Result<_>>()?;
    // Each person's row: the one with its key, or one from before keys that
    // has its name.
    let by_key: HashMap<&str, usize> = stored.iter().enumerate().filter_map(|(at, row)| row.key.as_deref().map(|key| (key, at))).collect();
    let mut unkeyed: HashMap<String, Vec<usize>> = HashMap::new();
    for (at, row) in stored.iter().enumerate().filter(|(_, row)| row.key.is_none()) {
        unkeyed.entry(row.name.to_ascii_lowercase()).or_default().push(at);
    }
    let mut row_of: Vec<Option<usize>> = shelf.people.iter().map(|person| by_key.get(person.key.as_str()).copied()).collect();
    for (at, person) in shelf.people.iter().enumerate() {
        if row_of[at].is_none() {
            if let Some(free) = unkeyed.get_mut(&person.name.to_ascii_lowercase()).and_then(|rows| (!rows.is_empty()).then(|| rows.remove(0))) {
                row_of[at] = Some(free);
            }
        }
    }
    let kept: HashSet<usize> = row_of.iter().flatten().copied().collect();
    let id_of = |person: usize, row_of: &[Option<usize>], inserted: &HashMap<usize, i64>| -> Option<i64> {
        row_of[person].map(|row| stored[row].id).or_else(|| inserted.get(&person).copied())
    };
    let none = HashMap::new();

    // Links and record rows that are not wanted go first, so the rows they
    // point at can.
    let wanted_links: HashSet<(i64, i64)> =
        shelf.links.iter().filter_map(|(track, person)| id_of(*person, &row_of, &none).map(|id| (*track, id))).collect();
    let links: Vec<(i64, i64)> =
        conn.prepare("SELECT track_id, composer_id FROM track_composers")?.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    let mut drop_link = conn.prepare_cached("DELETE FROM track_composers WHERE track_id = ?1 AND composer_id = ?2")?;
    for link in links.iter().filter(|link| !wanted_links.contains(link)) {
        drop_link.execute(params![link.0, link.1])?;
    }
    let wanted_records: HashSet<(i64, i64, i64, String)> = shelf
        .records
        .iter()
        .flat_map(|(album, people)| {
            people.iter().enumerate().filter_map(|(ordering, (person, origin))| {
                id_of(*person, &row_of, &none).map(|id| (*album, id, ordering as i64, origin.clone()))
            })
        })
        .collect();
    let records: Vec<(i64, i64, i64, String)> = conn
        .prepare("SELECT album_id, composer_id, ordering, source FROM album_composers")?
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut drop_record = conn.prepare_cached("DELETE FROM album_composers WHERE album_id = ?1 AND composer_id = ?2")?;
    for record in records.iter().filter(|record| !wanted_records.contains(record)) {
        drop_record.execute(params![record.0, record.1])?;
    }
    let mut drop_row = conn.prepare_cached("DELETE FROM composers WHERE id = ?1")?;
    for (_, row) in stored.iter().enumerate().filter(|(at, _)| !kept.contains(at)) {
        conn.prepare_cached("DELETE FROM track_composers WHERE composer_id = ?1")?.execute(params![row.id])?;
        conn.prepare_cached("DELETE FROM album_composers WHERE composer_id = ?1")?.execute(params![row.id])?;
        drop_row.execute(params![row.id])?;
    }

    // Rows that change name step aside first: two people can swap names.
    let renamed: Vec<(usize, usize)> = row_of
        .iter()
        .enumerate()
        .filter_map(|(person, row)| row.map(|row| (person, row)))
        .filter(|(person, row)| stored[*row].name != shelf.people[*person].name)
        .collect();
    let mut aside = conn.prepare_cached("UPDATE composers SET name = ?2 WHERE id = ?1")?;
    for (_, row) in &renamed {
        aside.execute(params![stored[*row].id, format!("\u{1}{}", stored[*row].id)])?;
    }
    let mut update = conn.prepare_cached(
        "UPDATE composers SET name = ?2, mbid = ?3, sort_name = ?4, person_key = ?5, classical = ?6 WHERE id = ?1",
    )?;
    for (person, row) in row_of.iter().enumerate().filter_map(|(person, row)| row.map(|row| (person, row))) {
        let (old, new) = (&stored[row], &shelf.people[person]);
        let same = old.name == new.name
            && old.mbid == new.mbid
            && old.sort_name == new.sort_name
            && old.key.as_deref() == Some(new.key.as_str())
            && old.classical == new.classical;
        if !same {
            update.execute(params![old.id, new.name, new.mbid, new.sort_name, new.key, new.classical])?;
        }
    }
    let mut inserted: HashMap<usize, i64> = HashMap::new();
    let mut insert =
        conn.prepare_cached("INSERT INTO composers (name, mbid, sort_name, person_key, classical) VALUES (?1, ?2, ?3, ?4, ?5)")?;
    for (person, new) in shelf.people.iter().enumerate().filter(|(person, _)| row_of[*person].is_none()) {
        insert.execute(params![new.name, new.mbid, new.sort_name, new.key, new.classical])?;
        inserted.insert(person, conn.last_insert_rowid());
    }

    // What is left of the links and record rows read above: the unwanted
    // ones are gone, and a row inserted since can take the id of a row
    // deleted above, so a link it had is not there to keep.
    let had_links: HashSet<(i64, i64)> = links.into_iter().filter(|link| wanted_links.contains(link)).collect();
    let mut add_link = conn.prepare_cached("INSERT OR IGNORE INTO track_composers (track_id, composer_id) VALUES (?1, ?2)")?;
    for (track, person) in &shelf.links {
        let id = id_of(*person, &row_of, &inserted).expect("every person has a row by now");
        if !had_links.contains(&(*track, id)) {
            add_link.execute(params![track, id])?;
        }
    }
    let had_records: HashSet<(i64, i64, i64, String)> = records.into_iter().filter(|record| wanted_records.contains(record)).collect();
    let mut add_record = conn.prepare_cached(
        "INSERT OR REPLACE INTO album_composers (album_id, composer_id, ordering, source) VALUES (?1, ?2, ?3, ?4)",
    )?;
    for (album, people) in &shelf.records {
        for (ordering, (person, origin)) in people.iter().enumerate() {
            let id = id_of(*person, &row_of, &inserted).expect("every person has a row by now");
            if !had_records.contains(&(*album, id, ordering as i64, origin.clone())) {
                add_record.execute(params![album, id, ordering as i64, origin])?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(spelled: &str, mbid: Option<&str>, classical: bool) -> Credit {
        credit(Some(1), Some(1), 0, spelled, mbid.map(str::to_string), None, "tag".into(), classical)
    }

    #[test]
    fn the_rule_reads_each_credit_as_the_analysis_says() {
        assert_eq!(read("R. Williams", None, true).shown, "Ralph Vaughan Williams");
        assert_eq!(read("R. Williams", None, false).shown, "R. Williams");
        assert_eq!(read("Johann Sebastian Bach", None, false).shown, "Johann Sebastian Bach");
        assert_eq!(read("Bach, Johann Sebastian", None, false).shown, "Johann Sebastian Bach");
        assert_eq!(read("Haydn", None, false).shown, "Haydn");
        assert_eq!(read("Haydn", None, true).shown, "Joseph Haydn");
        assert_eq!(read("Johann Strauss", None, true).shown, "Johann Strauss");
        let with_id = read("Haydn", Some("AB"), true);
        assert_eq!((with_id.shown.as_str(), with_id.draws, with_id.mbid.as_deref()), ("Haydn", false, Some("ab")));
        assert_eq!(read("Zoe\u{a0}Keating", None, false).key, read("Zoë Keating", None, false).key);
        assert_eq!(composer_key("O\u{2019}Brien"), composer_key("O'Brien"));
    }

    #[test]
    fn names_are_ranked_by_a_total_order() {
        let pick = |names: &[&str]| best(names.iter().copied()).unwrap().to_string();
        assert_eq!(pick(&["Lennon, John", "JOHN LENNON", "John Lennon"]), "John Lennon");
        assert_eq!(pick(&["Zoe Keating", "Zoë Keating", "ZOË KEATING"]), "Zoë Keating");
        assert_eq!(pick(&["Mahler", "Gustav Mahler", "G. Mahler"]), "Gustav Mahler");
        assert_eq!(pick(&["Ab Cd", "Ab Ce"]), pick(&["Ab Ce", "Ab Cd"]));
    }
}
