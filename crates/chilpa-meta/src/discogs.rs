//! Discogs metadata from the direct API, with an optional anonymous backup.

mod credential;
pub use credential::Credential;
mod session;
pub use session::{Session, CredentialProvider, fetch_image};
use crate::http::Failure;
use crate::proxy::ORIGIN;
use crate::release::{Credit, Hit, Provider, Release, ReleaseTrack};
use crate::text::{encode, is_number};
use serde_json::Value;
use std::time::Duration;

/// How many rows a search keeps.
const ROWS: usize = 12;
/// How many covers a search for them keeps.
const COVERS: usize = 10;

const TIMEOUT: Duration = Duration::from_secs(10);
const LARGEST: usize = 4 * 1024 * 1024;

/// A cover found, not yet fetched.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Image {
    pub url: String,
    pub width: u32,
    pub height: u32,
    /// The release it is of.
    pub release: String,
    pub year: String,
}

/// What is searched for: the catalogue number when there is one, the
/// artist and the title when there is not.
fn wanted(artist: &str, title: &str, catalog_number: &str) -> String {
    match catalog_number.trim() {
        "" => format!("{} {}", artist.trim(), title.trim()).trim().to_string(),
        number => number.to_string(),
    }
}

pub fn search_url(artist: &str, title: &str, catalog_number: &str) -> Option<String> {
    let wanted = wanted(artist, title, catalog_number);
    (!wanted.is_empty()).then(|| format!("{ORIGIN}/discogs/search?q={}&type=release", encode(&wanted)))
}

pub fn release_url(id: &str) -> Result<String, Failure> {
    let id = id.trim();
    if !is_number(id) {
        return Err(Failure::BadId);
    }
    Ok(format!("{ORIGIN}/discogs/release/{id}"))
}

/// I build an image's backup address. The direct image carries no credential.
pub fn image_url(image: &str) -> Result<String, Failure> {
    if !is_discogs(image) {
        return Err(Failure::BadId);
    }
    Ok(format!("{ORIGIN}/discogs/image?url={}", encode(image)))
}

/// An https address at discogs.com or under it.
pub fn is_discogs(image: &str) -> bool {
    let Some(rest) = image.strip_prefix("https://") else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default().to_lowercase();
    // A host with an `@` or a port is not one this has any business with.
    !host.contains(['@', ':']) && (host == "discogs.com" || host.ends_with(".discogs.com"))
}

/// "1", "A1", "1-1", "CD1-1", "1.1" as disc and track. What is not
/// understood is 0: an empty position is not the first track, and the
/// tracklist numbers it by its place (`numbered_in_order`).
pub fn position(text: &str) -> (u16, u16) {
    let text = text.trim();
    if text.is_empty() {
        return (0, 0);
    }
    let digits = |part: &str| part.chars().filter(char::is_ascii_digit).collect::<String>().parse::<u16>().unwrap_or(1);
    if let Some((disc, track)) = text.split_once('-') {
        return (digits(disc), track.trim().parse().unwrap_or(0));
    }
    if let Some((disc, track)) = text.split_once('.') {
        return (disc.trim().parse().unwrap_or(1), track.trim().parse().unwrap_or(0));
    }
    let mut letters = text.chars();
    if let Some(side) = letters.next().filter(char::is_ascii_alphabetic) {
        // A and B are the two sides of the first record, C and D of the second.
        let disc = match side.to_ascii_uppercase() {
            'C' | 'D' => 2,
            'E' | 'F' => 3,
            _ => 1,
        };
        return (disc, letters.as_str().trim().parse().unwrap_or(0));
    }
    match text.parse() {
        Ok(number) => (1, number),
        Err(_) => (0, 0),
    }
}

/// When positions do not say one track each -- a record's sides start
/// over at B1, a bonus track has none -- every track is numbered by its
/// place on its disc instead, which is how the files of such a record are
/// numbered.
fn numbered_in_order(tracks: &mut [ReleaseTrack]) {
    let mut seen = std::collections::HashSet::new();
    let clear = tracks.iter().all(|t| t.number > 0 && t.disc > 0 && seen.insert((t.disc, t.number)));
    if clear {
        return;
    }
    let mut disc = 1;
    let mut number = 0;
    for track in tracks.iter_mut() {
        let this = if track.disc == 0 { disc } else { track.disc };
        if this != disc {
            disc = this;
            number = 0;
        }
        number += 1;
        track.disc = disc;
        track.number = number;
    }
}

/// The entries of a tracklist that are tracks, with what an index holds in
/// its place: an index is a title over tracks of its own.
fn entries(list: &Value) -> Vec<&Value> {
    let mut out = Vec::new();
    for entry in list.as_array().into_iter().flatten() {
        match entry["type_"].as_str() {
            Some("track") => out.push(entry),
            Some("index") => out.extend(entries(&entry["sub_tracks"])),
            // A heading names what follows.
            _ => {}
        }
    }
    out
}

/// "3:45" and "1:02:03" in milliseconds. Zero for anything else.
pub fn duration_ms(text: &str) -> u32 {
    let parts: Vec<Option<u32>> = text.trim().split(':').map(|p| p.parse().ok()).collect();
    match parts.as_slice() {
        [Some(minutes), Some(seconds)] => (minutes * 60 + seconds) * 1000,
        [Some(hours), Some(minutes), Some(seconds)] => (hours * 3600 + minutes * 60 + seconds) * 1000,
        _ => 0,
    }
}

/// A name as Discogs writes it: "Nirvana (2)" is the second Nirvana it
/// knows, and "Nirvana*" is Nirvana credited under another spelling.
pub fn artist_name(text: &str) -> String {
    let name = text.trim().trim_end_matches('*').trim_end();
    if let Some((before, inside)) = name.rsplit_once(" (") {
        if inside.len() > 1 && inside.ends_with(')') && inside[..inside.len() - 1].bytes().all(|b| b.is_ascii_digit()) {
            return before.trim_end().to_string();
        }
    }
    name.to_string()
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().trim().to_string()
}

/// A number, which Discogs gives as one in some places and as text in others.
fn numbered(value: &Value) -> String {
    match value {
        Value::Number(n) if n.as_u64() != Some(0) => n.to_string(),
        Value::String(s) if s.trim() != "0" => s.trim().to_string(),
        _ => String::new(),
    }
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().map(text).filter(|t| !t.is_empty()).collect()
}

fn credits_of(value: &Value) -> Vec<Credit> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|artist| {
            let name = artist_name(artist["name"].as_str()?);
            if name.is_empty() {
                return None;
            }
            // Discogs writes "," and "&" bare, with the spaces left to whoever prints them.
            let join = match text(&artist["join"]).as_str() {
                "" => String::new(),
                "," => ", ".to_string(),
                join => format!(" {join} "),
            };
            Some(Credit { name, join, id: numbered(&artist["id"]) })
        })
        .collect()
}

/// I map the existing backup address to its exact direct API counterpart.
fn get(session: &Session, backup: &str) -> Result<Value, Failure> {
    let prefix = format!("{ORIGIN}/discogs/");
    let route = backup.strip_prefix(&prefix).ok_or(Failure::BadId)?;
    let direct = if let Some(query) = route.strip_prefix("search?") {
        format!("https://api.discogs.com/database/search?{query}")
    } else if let Some(id) = route.strip_prefix("release/").filter(|id| is_number(id)) {
        format!("https://api.discogs.com/releases/{id}")
    } else { return Err(Failure::BadId) };
    session.get(&direct, backup)
}

pub fn direct_search_url(artist: &str, title: &str, catalog_number: &str) -> Option<String> {
    search_url(artist,title,catalog_number).map(|url|url.replacen(&format!("{ORIGIN}/discogs/search"),"https://api.discogs.com/database/search",1))
}
pub fn direct_release_url(id: &str) -> Result<String,Failure> {
    release_url(id).map(|url|url.replacen(&format!("{ORIGIN}/discogs/release/"),"https://api.discogs.com/releases/",1))
}

fn is_release(row: &Value) -> bool {
    matches!(row["type"].as_str(), Some("release" | "master"))
}

fn hit_of(row: &Value) -> Option<Hit> {
    let id = numbered(&row["id"]);
    if id.is_empty() || !is_release(row) {
        return None;
    }
    // "Artist - Title", as one text.
    let whole = text(&row["title"]);
    let (artist, title) = match whole.split_once(" - ") {
        Some((artist, title)) => (artist_name(artist), title.trim().to_string()),
        None => (String::new(), whole),
    };
    Some(Hit {
        provider: Provider::Discogs,
        id,
        title,
        artist,
        date: numbered(&row["year"]),
        tracks: 0,
        country: text(&row["country"]),
        label: texts(&row["label"]).into_iter().next().unwrap_or_default(),
        catalog_number: text(&row["catno"]),
        format: texts(&row["format"]).join(", "),
        score: 0,
        release_group_id: String::new(),
        discs: Vec::new(),
    })
}

fn rows_of(net: &Session, artist: &str, title: &str, catalog_number: &str) -> Result<Vec<Value>, Failure> {
    let Some(url) = search_url(artist, title, catalog_number) else {
        return Ok(Vec::new());
    };
    let rows = |found: Value| -> Vec<Value> { found["results"].as_array().into_iter().flatten().filter(|row|is_release(row)).take(20).cloned().collect() };
    let found = rows(get(net, &url)?);
    if !found.is_empty() || catalog_number.trim().is_empty() {
        return Ok(found);
    }
    match search_url(artist, title, "") {
        Some(url) => Ok(rows(get(net, &url)?)),
        None => Ok(found),
    }
}

pub fn search(net: &Session, artist: &str, title: &str, catalog_number: &str) -> Result<Vec<Hit>, Failure> {
    Ok(rows_of(net, artist, title, catalog_number)?.iter().filter_map(hit_of).take(ROWS).collect())
}

fn release_of(value: &Value) -> Result<Release, Failure> {
    let id = numbered(&value["id"]);
    if id.is_empty() {
        return Err(Failure::Unexpected("no release in the answer".to_string()));
    }
    let mut genres = texts(&value["genres"]);
    for style in texts(&value["styles"]) {
        if !genres.iter().any(|g| g.eq_ignore_ascii_case(&style)) {
            genres.push(style);
        }
    }
    let mut tracks: Vec<ReleaseTrack> = entries(&value["tracklist"])
        .into_iter()
        .map(|entry| {
            let (disc, number) = position(&text(&entry["position"]));
            let mut track = ReleaseTrack {
                disc,
                number,
                title: text(&entry["title"]),
                duration_ms: duration_ms(&text(&entry["duration"])),
                // Only what Discogs credits on this track. The record's
                // artist is not every track's: on a compilation it is nobody's.
                credits: credits_of(&entry["artists"]),
                ..ReleaseTrack::default()
            };
            apply_extra_artists(&mut track, &entry["extraartists"]);
            track
        })
        .collect();
    numbered_in_order(&mut tracks);
    // Apply release-level extraartists as fill-if-empty defaults for tracks.
    let mut release_roles = ReleaseTrack::default();
    apply_extra_artists(&mut release_roles, &value["extraartists"]);
    for track in &mut tracks {
        if track.composers.is_empty() { track.composers = release_roles.composers.clone(); }
        if track.conductors.is_empty() { track.conductors = release_roles.conductors.clone(); }
        if track.orchestras.is_empty() { track.orchestras = release_roles.orchestras.clone(); }
        if track.ensembles.is_empty() { track.ensembles = release_roles.ensembles.clone(); }
        if track.choirs.is_empty() { track.choirs = release_roles.choirs.clone(); }
        if track.arrangers.is_empty() { track.arrangers = release_roles.arrangers.clone(); }
        if track.lyricists.is_empty() { track.lyricists = release_roles.lyricists.clone(); }
    }
    let album_composers = crate::release::rollup_album_composers(&tracks);
    let label = &value["labels"][0];
    Ok(Release {
        provider: Provider::Discogs,
        id,
        title: text(&value["title"]),
        credits: credits_of(&value["artists"]),
        date: numbered(&value["year"]),
        genres,
        label: text(&label["name"]),
        catalog_number: text(&label["catno"]),
        catalog_numbers: Vec::new(),
        country: text(&value["country"]),
        barcode: String::new(),
        discs: tracks.iter().map(|t| t.disc).max().unwrap_or(1),
        media_titles: Vec::new(),
        media_lengths: Vec::new(),
        pregap_discs: Vec::new(),
        release_group_id: String::new(),
        url: text(&value["uri"]),
        album_composers,
        tracks,
    })
}

fn push_unique(out: &mut Vec<String>, value: &str) {
    let trimmed = value.trim();
    if !trimmed.is_empty() && !out.iter().any(|existing| existing.eq_ignore_ascii_case(trimmed)) {
        out.push(trimmed.to_string());
    }
}

fn apply_extra_artists(track: &mut ReleaseTrack, list: &Value) {
    for entry in list.as_array().into_iter().flatten() {
        let name = artist_name(&text(&entry["name"]));
        if name.is_empty() {
            continue;
        }
        let role = text(&entry["role"]);
        for part in role.split(',').map(str::trim).filter(|s| !s.is_empty()) {
            match part.to_ascii_lowercase().as_str() {
                "composer" | "composed by" | "written-by" | "written by" => push_unique(&mut track.composers, &name),
                "conductor" => push_unique(&mut track.conductors, &name),
                "orchestra" => push_unique(&mut track.orchestras, &name),
                "ensemble" => push_unique(&mut track.ensembles, &name),
                "choir" | "chorus" => push_unique(&mut track.choirs, &name),
                "arranged by" | "arranger" => push_unique(&mut track.arrangers, &name),
                "lyrics by" | "lyricist" => push_unique(&mut track.lyricists, &name),
                other => push_unique(&mut track.performers, &format!("{name} ({other})")),
            }
        }
    }
}

pub fn release(net: &Session, id: &str) -> Result<Release, Failure> {
    release_of(&get(net, &release_url(id)?)?)
}

fn usable(url: &str) -> bool {
    !url.is_empty() && !url.contains("spacer.gif") && is_discogs(url)
}

/// The covers of the releases a search finds: every image of the first two,
/// four of each at most, then the one cover of each of the others. Ten at
/// most, within the session's four-request API budget including backup calls.
pub fn images(net: &Session, artist: &str, title: &str, catalog_number: &str) -> Result<Vec<Image>, Failure> {
    let rows: Vec<Value> = rows_of(net, artist, title, catalog_number)?.into_iter().take(20).collect();
    let mut found: Vec<Image> = Vec::new();
    let add = |found: &mut Vec<Image>, image: Image| {
        if usable(&image.url) && !found.iter().any(|seen| seen.url == image.url) {
            found.push(image);
        }
    };
    for row in rows.iter().take(2) {
        // A release that cannot be fetched gives no covers, and the rest go on.
        let Ok(url) = release_url(&numbered(&row["id"])) else { continue };
        let detail = match get(net, &url) {
            Ok(detail) => detail,
            Err(failure @ (Failure::Quota(_) | Failure::Credential | Failure::Busy(_))) => return Err(failure),
            Err(_) => continue,
        };
        let release = text(&detail["title"]);
        let year = numbered(&detail["year"]);
        let mut taken = 0;
        for image in detail["images"].as_array().into_iter().flatten() {
            if taken == 4 {
                break;
            }
            let before = found.len();
            add(
                &mut found,
                Image {
                    url: text(&image["uri"]),
                    width: image["width"].as_u64().unwrap_or(0) as u32,
                    height: image["height"].as_u64().unwrap_or(0) as u32,
                    release: release.clone(),
                    year: year.clone(),
                },
            );
            taken += found.len() - before;
        }
    }
    for row in rows.iter().skip(2).take(10) {
        // The size is what Discogs serves each as, not what was measured.
        let (url, side) = match (text(&row["cover_image"]), text(&row["thumb"])) {
            (cover, _) if usable(&cover) => (cover, 600),
            (_, thumb) => (thumb, 150),
        };
        add(&mut found, Image { url, width: side, height: side, release: text(&row["title"]), year: numbered(&row["year"]) });
    }
    found.truncate(COVERS);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::release::display;
    use crate::http::testing::Canned;

    /// The shape Discogs answers a search in, as QBZ's reader took it.
    const FOUND: &str = r#"{"pagination":{"items":3},"results":[
      {"id":1001,"type":"release","title":"Nirvana (2) - Nevermind","year":"1991","country":"US",
       "label":["DGC","Sub Pop"],"catno":"DGCD-24425","format":["CD","Album"],
       "cover_image":"https://i.discogs.com/a/one.jpeg","thumb":"https://i.discogs.com/a/one-150.jpeg"},
      {"id":1002,"type":"master","title":"Nevermind","year":"1991","country":"",
       "cover_image":"https://i.discogs.com/a/two.jpeg","thumb":""},
      {"id":77,"type":"artist","title":"Nirvana (2)"},
      {"id":1003,"type":"release","title":"Nirvana* - Nevermind","year":"1992",
       "cover_image":"https://st.discogs.com/images/spacer.gif","thumb":"https://i.discogs.com/a/three-150.jpeg"}]}"#;

    const WHOLE: &str = r#"{"id":1001,"title":"Various Songs","year":1991,"country":"US",
      "uri":"https://www.discogs.com/release/1001-Various-Songs",
      "artists":[{"name":"Various","id":194,"join":""}],
      "genres":["Rock"],"styles":["Grunge","rock"],
      "labels":[{"name":"DGC","catno":"DGCD-24425","id":3}],
      "images":[{"type":"primary","uri":"https://i.discogs.com/b/front.jpeg","width":600,"height":595},
                {"type":"secondary","uri":"https://i.discogs.com/b/back.jpeg","width":600,"height":600},
                {"type":"secondary","uri":"https://i.discogs.com/b/front.jpeg","width":600,"height":595},
                {"type":"secondary","uri":"","width":0,"height":0}],
      "tracklist":[
        {"position":"","type_":"heading","title":"Side one","duration":""},
        {"position":"A1","type_":"track","title":"First","duration":"5:01",
         "artists":[{"name":"Alpha (3)","id":11,"join":"&"},{"name":"Beta*","id":12,"join":""}]},
        {"position":"A2","type_":"track","title":"Second","duration":""},
        {"position":"B","type_":"index","title":"A suite","duration":"","sub_tracks":[]},
        {"position":"C1","type_":"track","title":"Third","duration":"1:02:03"}]}"#;

    #[test]
    fn what_is_searched_for_is_the_number_or_the_names() {
        assert_eq!(search_url("Nirvana", "Nevermind", "").unwrap(), format!("{ORIGIN}/discogs/search?q=Nirvana%20Nevermind&type=release"));
        assert_eq!(search_url("Nirvana", "Nevermind", "DGCD-24425").unwrap(), format!("{ORIGIN}/discogs/search?q=DGCD-24425&type=release"));
        assert_eq!(search_url("", "Nevermind", "").unwrap(), format!("{ORIGIN}/discogs/search?q=Nevermind&type=release"));
        assert_eq!(search_url(" ", "", ""), None);
    }

    #[test]
    fn per_page_is_never_sent() {
        let http = Canned::new().json(FOUND);
        search(&Session::free(&http), "Nirvana", "Nevermind", "").unwrap();
        assert!(!http.asked()[0].contains("per_page"));
    }

    #[test]
    fn a_discogs_title_is_an_artist_and_a_record() {
        let http = Canned::new().json(FOUND);
        let hits = search(&Session::free(&http), "Nirvana", "Nevermind", "").unwrap();
        assert_eq!(hits.len(), 3, "the artist among the rows is not a release");
        assert_eq!((hits[0].artist.as_str(), hits[0].title.as_str()), ("Nirvana", "Nevermind"));
        assert_eq!((hits[0].id.as_str(), hits[0].date.as_str()), ("1001", "1991"));
        assert_eq!((hits[0].label.as_str(), hits[0].catalog_number.as_str()), ("DGC", "DGCD-24425"));
        assert_eq!(hits[0].format, "CD, Album");
        assert_eq!((hits[1].artist.as_str(), hits[1].title.as_str()), ("", "Nevermind"), "a title with no artist in it");
        assert_eq!(hits[2].artist, "Nirvana");
    }

    #[test]
    fn a_discogs_name_loses_its_number_and_its_star() {
        assert_eq!(artist_name("Nirvana (2)"), "Nirvana");
        assert_eq!(artist_name("Nirvana*"), "Nirvana");
        assert_eq!(artist_name("Nirvana (2)*"), "Nirvana");
        assert_eq!(artist_name("Sunn O)))"), "Sunn O)))");
        assert_eq!(artist_name("Tyler (The Creator)"), "Tyler (The Creator)", "what is in the brackets is not a number");
        assert_eq!(artist_name("!!! (2)"), "!!!");
    }

    #[test]
    fn discogs_positions() {
        for (said, means) in [("1", (1, 1)), ("12", (1, 12)), ("A1", (1, 1)), ("B3", (1, 3)), ("C2", (2, 2)), ("F1", (3, 1)), ("1-5", (1, 5)), ("CD2-3", (2, 3)), ("2.4", (2, 4)), ("", (0, 0)), ("A", (1, 0)), ("??", (0, 0))] {
            assert_eq!(position(said), means, "{said:?}");
        }
        assert_eq!(duration_ms("3:45"), 225_000);
        assert_eq!(duration_ms("1:02:03"), 3_723_000);
        assert_eq!(duration_ms(""), 0);
        assert_eq!(duration_ms("about four minutes"), 0);
    }

    #[test]
    fn a_release_comes_whole() {
        let http = Canned::new().json(WHOLE);
        let found = release(&Session::free(&http), "1001").unwrap();
        assert_eq!(http.asked(), ["https://api.discogs.com/releases/1001".to_string()]);
        assert_eq!(found.provider, Provider::Discogs);
        assert_eq!((found.id.as_str(), found.date.as_str()), ("1001", "1991"));
        assert_eq!(found.genres, ["Rock", "Grunge"], "styles after genres, none twice");
        assert_eq!((found.label.as_str(), found.catalog_number.as_str()), ("DGC", "DGCD-24425"));
        assert_eq!(found.url, "https://www.discogs.com/release/1001-Various-Songs");
        assert_eq!(found.discs, 2);
        assert_eq!(display(&found.credits), "Various");
    }

    #[test]
    fn a_heading_is_not_a_track() {
        let http = Canned::new().json(WHOLE);
        let found = release(&Session::free(&http), "1001").unwrap();
        let titles: Vec<&str> = found.tracks.iter().map(|t| t.title.as_str()).collect();
        assert_eq!(titles, ["First", "Second", "Third"]);
        assert_eq!((found.tracks[2].disc, found.tracks[2].number), (2, 1));
        assert_eq!(found.tracks[2].duration_ms, 3_723_000);
        assert_eq!(found.tracks[1].duration_ms, 0);
    }

    #[test]
    fn sides_that_start_over_an_index_and_a_bonus_are_numbered_by_place() {
        let vinyl = r#"{"id":7,"title":"Sides","tracklist":[
            {"position":"A1","type_":"track","title":"One"},
            {"position":"A2","type_":"track","title":"Two"},
            {"position":"B1","type_":"track","title":"Three"},
            {"position":"B2","type_":"index","title":"A suite","sub_tracks":[
                {"position":"B2a","type_":"track","title":"Four"},
                {"position":"B2b","type_":"track","title":"Five"}]},
            {"position":"","type_":"track","title":"Bonus"}]}"#;
        let http = Canned::new().json(vinyl);
        let found = release(&Session::free(&http), "7").unwrap();
        let tracks: Vec<(u16, u16, &str)> = found.tracks.iter().map(|t| (t.disc, t.number, t.title.as_str())).collect();
        assert_eq!(tracks, [(1, 1, "One"), (1, 2, "Two"), (1, 3, "Three"), (1, 4, "Four"), (1, 5, "Five"), (1, 6, "Bonus")]);
    }

    #[test]
    fn a_discogs_track_with_no_artists_credits_nobody() {
        let http = Canned::new().json(WHOLE);
        let found = release(&Session::free(&http), "1001").unwrap();
        assert_eq!(display(&found.tracks[0].credits), "Alpha & Beta");
        assert_eq!(found.tracks[0].credits[0].id, "11");
        assert!(found.tracks[1].credits.is_empty(), "the record's \"Various\" is not this track's artist");
    }

    #[test]
    fn a_release_number_that_is_not_one_is_refused_without_asking() {
        let http = Canned::new();
        for id in ["", "abc", "12/../3", "3d3207f9-c4c2-425c-a364-f359b4320805"] {
            assert_eq!(release(&Session::free(&http), id), Err(Failure::BadId), "{id}");
        }
        assert!(http.asked().is_empty());
    }

    #[test]
    fn an_image_anywhere_else_is_refused_without_asking() {
        for image in [
            "https://example.org/a.jpeg",
            "http://i.discogs.com/a.jpeg",
            "https://i.discogs.com.evil.net/a.jpeg",
            "https://evildiscogs.com/a.jpeg",
            "https://i.discogs.com@evil.net/a.jpeg",
            "https://i.discogs.com:8443/a.jpeg",
            "file:///etc/passwd",
        ] {
            assert_eq!(image_url(image), Err(Failure::BadId), "{image}");
        }
        assert_eq!(
            image_url("https://i.discogs.com/a/one.jpeg?x=1").unwrap(),
            format!("{ORIGIN}/discogs/image?url=https%3A%2F%2Fi.discogs.com%2Fa%2Fone.jpeg%3Fx%3D1")
        );
        assert!(is_discogs("https://www.discogs.com/x") && is_discogs("https://discogs.com/x"));
    }

    #[test]
    fn an_anonymous_direct_refusal_is_not_retried() {
        let http = Canned::new().status(403, &[], br#"{"error":"/discogs is not available to this client"}"#);
        assert_eq!(
            search(&Session::free(&http), "Nirvana", "Nevermind", ""),
            Err(Failure::Unexpected("403".into()))
        );
    }

    #[test]
    fn a_direct_service_error_keeps_its_status_without_echoing_its_body() {
        let http = Canned::new().status(503, &[], br#"{"error":"Discogs is not configured"}"#);
        assert_eq!(search(&Session::free(&http), "Nirvana", "Nevermind", ""), Err(Failure::Unexpected("503".into())));
        let http = Canned::new().status(403, &[], br#"{"error":"This proxy only serves Chilpa"}"#);
        assert_eq!(search(&Session::free(&http), "Nirvana", "Nevermind", ""), Err(Failure::Unexpected("403".into())));
    }

    #[test]
    fn exhausted_anonymous_access_checks_the_backup_once() {
        let http = Canned::new().status(429, &[("retry-after", "41")], b"").status(429, &[("retry-after", "41")], b"");
        assert_eq!(search(&Session::free(&http), "Nirvana", "Nevermind", ""), Err(Failure::Quota(41)));
        assert_eq!(http.asked().len(), 2);
        let http = Canned::new().silence().silence();
        assert!(matches!(search(&Session::free(&http), "Nirvana", "Nevermind", ""), Err(Failure::Unreachable(_))));
        assert_eq!(http.asked().len(), 2);
    }

    #[test]
    fn a_catalog_number_that_finds_nothing_is_tried_without_it() {
        let http = Canned::new().json(r#"{"results":[]}"#).json(FOUND);
        assert_eq!(search(&Session::free(&http), "Nirvana", "Nevermind", "XYZ-000").unwrap().len(), 3);
        assert_eq!(http.asked().len(), 2);
    }

    #[test]
    fn the_covers_of_a_search_are_those_of_its_first_releases_and_then_the_rest() {
        let second = r#"{"id":1002,"title":"Nevermind","year":1991,"images":[{"uri":"https://i.discogs.com/c/only.jpeg","width":500,"height":500}]}"#;
        let http = Canned::new().json(FOUND).json(WHOLE).json(second);
        let covers = images(&Session::free(&http), "Nirvana", "Nevermind", "").unwrap();
        assert_eq!(http.asked().len(), 3, "the search and its first two releases");
        let urls: Vec<&str> = covers.iter().map(|c| c.url.as_str()).collect();
        assert_eq!(
            urls,
            [
                "https://i.discogs.com/b/front.jpeg",
                "https://i.discogs.com/b/back.jpeg",
                "https://i.discogs.com/c/only.jpeg",
                "https://i.discogs.com/a/three-150.jpeg",
            ],
            "none twice, none empty, and the placeholder is left out for the thumb"
        );
        assert_eq!((covers[0].width, covers[0].height), (600, 595));
        assert_eq!((covers[0].release.as_str(), covers[0].year.as_str()), ("Various Songs", "1991"));
        assert_eq!(covers[3].width, 150);
    }

    #[test]
    fn a_release_that_cannot_be_fetched_gives_no_covers_and_the_rest_go_on() {
        let http = Canned::new().json(FOUND).status(500, &[], b"").json(r#"{"id":1002,"title":"Nevermind","images":[]}"#);
        let covers = images(&Session::free(&http), "Nirvana", "Nevermind", "").unwrap();
        assert_eq!(covers.len(), 1);
        assert_eq!(covers[0].url, "https://i.discogs.com/a/three-150.jpeg");
    }

    #[test]
    fn extra_artists_populate_classical_roles_and_album_composers_rollup() {
        let payload = serde_json::json!({
            "id": 9001,
            "title": "Classical Album",
            "year": 1988,
            "artists": [{ "name": "Sir Georg Solti", "id": 1 }],
            "extraartists": [
                { "name": "Sir Georg Solti", "role": "Conductor" },
                { "name": "London Philharmonic Orchestra", "role": "Orchestra" },
                { "name": "London Opera Chorus", "role": "Chorus" }
            ],
            "tracklist": [
                {
                    "type_": "track",
                    "position": "1",
                    "title": "Opening",
                    "duration": "4:00",
                    "extraartists": [
                        { "name": "Wolfgang Amadeus Mozart", "role": "Composed By" },
                        { "name": "Example Librettist", "role": "Lyrics By" },
                        { "name": "Example Arranger", "role": "Arranged By" },
                        { "name": "Example Violinist", "role": "Violin" }
                    ]
                },
                {
                    "type_": "track",
                    "position": "2",
                    "title": "Finale",
                    "duration": "5:00",
                    "extraartists": [
                        { "name": "Wolfgang Amadeus Mozart", "role": "Composer" }
                    ]
                }
            ]
        });
        let rel = release_of(&payload).unwrap();
        assert_eq!(rel.album_composers, ["Wolfgang Amadeus Mozart"]);
        assert_eq!(rel.tracks[0].composers, ["Wolfgang Amadeus Mozart"]);
        assert_eq!(rel.tracks[0].conductors, ["Sir Georg Solti"]);
        assert_eq!(rel.tracks[0].orchestras, ["London Philharmonic Orchestra"]);
        assert_eq!(rel.tracks[0].choirs, ["London Opera Chorus"]);
        assert_eq!(rel.tracks[0].lyricists, ["Example Librettist"]);
        assert_eq!(rel.tracks[0].arrangers, ["Example Arranger"]);
        assert_eq!(rel.tracks[0].performers, ["Example Violinist (violin)"]);
    }
}
