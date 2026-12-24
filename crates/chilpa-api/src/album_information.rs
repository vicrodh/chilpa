//! Read-only album information shared by local records and source catalogs.
mod technical;
use crate::Chilpa;
use serde_json::{json, Value};

impl Chilpa {
    /// I keep the card's presentation document in the facade shared by views.
    pub fn album_card_quality_json(&mut self, id: i64) -> String {
        let quality = self.album_card_quality(id);
        json!({"tier": quality.tier.rank(), "label": quality.long()}).to_string()
    }

    /// I resolve a card's credit only on interaction, without loading its tracks.
    pub fn album_artist_link(&mut self, id: i64, name: &str) -> String {
        let name = name.trim();
        if name.is_empty() { return "{}".into(); }
        let info = self.catalog.card(id).map(|card| {
            if card.kind != crate::source_catalog::store::CardKind::Album { return Value::Null; }
            let mut info = card.metadata; info["plugin"] = json!(card.plugin); info
        });
        if info.as_ref().is_some_and(Value::is_null) { return "{}".into(); }
        let info = info.unwrap_or_else(|| json!({}));
        person(name, info["artist_ref"].as_str().unwrap_or(""), &info).to_string()
    }
    /// I read only the header's linked names; full credits remain on demand.
    pub fn album_artist_information(&mut self, id: i64) -> String {
        let Some(album) = self.album(id) else { return "{}".into(); };
        let mut info = self.catalog.card(id).map(|card| {
            let mut value = card.metadata;
            if !value.is_object() { value = json!({}); }
            value["plugin"] = json!(card.plugin);
            value
        }).unwrap_or_else(|| json!({}));
        let rows = if chilpa_library::is_various(&album.artist) { self.album_track_rows(id) } else { Vec::new() };
        if info["track_credits"].as_array().is_none_or(Vec::is_empty) {
            info["track_credits"] = json!(rows.iter().map(|row| json!({"artist":row.artist})).collect::<Vec<_>>());
        }
        self.album_artist_document(id, &album.artist, &info, &rows).to_string()
    }

    /// What an album's roles and its classical standing are read from: the
    /// roles its files credit, its genre tags and the composers it names.
    pub(crate) fn role_inputs(&mut self, id: i64, rows: &[crate::TrackRow]) -> (Vec<(String, String)>, Vec<String>, Vec<String>) {
        if let Some(lib) = self.library().filter(|_| id > 0) { return crate::album_roles::local_inputs(lib, id); }
        let genres = self.catalog.card(id).map(|card| crate::source_catalog::genres::own_genres(&card.metadata, &card.genre)).unwrap_or_default();
        let fetched;
        let rows = if rows.is_empty() && id < 0 { fetched = self.source_album_rows(id); &fetched[..] } else { rows };
        (Vec::new(), genres, crate::album_roles::composers_of(rows))
    }

    pub(crate) fn album_artist_document(&mut self, id: i64, artist: &str, info: &Value, rows: &[crate::TrackRow]) -> Value {
        let catalog = self.catalog.clone();
        let mut info = info.clone();
        let (local, genres, composers) = self.role_inputs(id, rows);
        crate::album_roles::lay(&mut info, &local, &genres, &composers);
        artist_document(artist, &info, rows, |credit| self.credit_names(credit),
            |path| catalog.track_by_path(path).map(|(track, _)| track.metadata).unwrap_or(Value::Null))
    }

    /// What a list of records shows beside a record's title, as
    /// `{"tracks", "duration_ms", "genre"}`. A source's record says what its
    /// card and its tracks already read say; nothing is asked of the source.
    pub fn album_list_facts(&mut self, id: i64) -> String {
        let (tracks, duration_ms, genre) = if id < 0 {
            let Some(card) = self.catalog.card(id) else { return "{}".into() };
            let read = card.tracks.as_deref().map(|ids| self.catalog.tracks_by_ids(ids)).unwrap_or_default();
            let summed: u64 = read.iter().map(|(track, _)| track.duration_ms).sum();
            let genre = crate::source_catalog::genres::own_genres(&card.metadata, &card.genre).into_iter().next().unwrap_or_default();
            let duration = if summed > 0 { summed } else { card.metadata["duration_ms"].as_u64().unwrap_or_default() };
            (crate::source_catalog::view::album_of(&card).track_count, duration as i64, genre)
        } else {
            self.library().and_then(|lib| lib.album_facts(id).ok()).unwrap_or_default()
        };
        json!({"tracks": tracks, "duration_ms": duration_ms, "genre": genre}).to_string()
    }

    pub fn album_information(&mut self, id: i64) -> String {
        let Some(detail) = self.album_detail(id) else { return "{}".into(); };
        let mut info = self.catalog.card(id).map(|card| {
            let mut value = card.metadata;
            if !value.is_object() { value = json!({}); }
            value["plugin"] = json!(card.plugin);
            value
        }).unwrap_or_else(|| json!({}));
        info["title"] = json!(detail.album.title);
        info["artist"] = json!(detail.album.artist);
        info["quality_label"] = json!(detail.quality.long());
        if info["genre"].as_str().is_none_or(str::is_empty) { info["genre"] = json!(detail.genre); }
        if info["release_date"].as_str().is_none_or(str::is_empty) {
            info["release_date"] = json!(self.album_release_date(id).or_else(|| detail.album.year.map(|year| year.to_string())).unwrap_or_default());
        }
        info["released"] = json!(crate::album_versions::release_label(info["release_date"].as_str().unwrap_or_default()));
        let rows = self.album_track_rows(id);
        info["loudness"] = json!(album_loudness(&rows));
        if !info["track_credits"].is_array() || info["track_credits"].as_array().is_some_and(Vec::is_empty) {
            info["track_credits"] = json!(rows.iter().map(|track| {
                let metadata = self.catalog.track_by_path(&track.path).map(|(track,_)| track.metadata).unwrap_or(Value::Null);
                json!({"title":track.title,"artist":track.artist,"number":track.number,"performers":metadata["performers"],"copyright":metadata["copyright"]})
            }).collect::<Vec<_>>());
        }
        let artists = self.album_artist_document(id, &detail.album.artist, &info, &rows);
        info["artist_html"] = artists["artist_html"].clone();
        info["artist_links"] = artists["artist_links"].clone();
        let mut tracks = info["track_credits"].as_array().cloned().unwrap_or_default();
        for (index, track) in tracks.iter_mut().enumerate() {
            if track["artist"].as_str().is_none_or(str::is_empty) {
                if let Some(row) = rows.get(index).filter(|row| track["title"] == row.title) { track["artist"] = json!(row.artist); }
            }
            track["participants"] = json!(participants(&track["performers"], &info));
        }
        info["track_credits"] = json!(tracks);
        let basic = format!("{} — {}", detail.album.title, detail.album.artist);
        let mut full = vec![basic.clone()];
        for field in ["label", "released", "genre", "quality_label", "loudness", "copyright", "upc"] {
            if let Some(text) = info[field].as_str().filter(|text| !text.is_empty()) { full.push(if field == "upc" { format!("UPC: {text}") } else { text.into() }); }
        }
        info["copy_basic"] = json!(basic);
        info["copy_header"] = json!(full.join("\n"));
        for track in &tracks {
            full.push(format!("\n{}", track["title"].as_str().unwrap_or("")));
            if let Some(artist) = track["artist"].as_str().filter(|name| !name.is_empty()) { full.push(artist.into()); }
            for participant in track["participants"].as_array().into_iter().flatten() {
                full.push(format!("{} — {}", participant["name"].as_str().unwrap_or(""), participant["roles"].as_str().unwrap_or("")));
            }
            if let Some(copyright) = track["copyright"].as_str() { full.push(copyright.into()); }
        }
        info["copy_credits"] = json!(full.join("\n"));
        info["external_links"] = external_links(&detail.album.artist, &detail.album.title);
        info["copy_actions"] = json!([{"text":chilpa_i18n::t("Copy album and artist")},{"text":chilpa_i18n::t("Copy full information")}]);
        info["link_actions"] = json!([{"text":chilpa_i18n::t("Open in browser")},{"text":chilpa_i18n::t("Copy URL to clipboard")}]);
        info.to_string()
    }
}

/// The record's gain and peak as its first file here says them, for the
/// window to show; empty when no file says one. Only the tag is read.
fn album_loudness(rows: &[crate::TrackRow]) -> String {
    let Some(tags) = rows.iter().map(|row| std::path::Path::new(&row.path)).find(|path| path.is_file())
        .and_then(|path| chilpa_tags::tags_only(path).ok()) else { return String::new() };
    let Some(gain) = tags.replaygain_album_gain else { return String::new() };
    let gain = format!("{:+.2} dB", f64::from(gain) / 100.0);
    match tags.replaygain_album_peak {
        Some(peak) => chilpa_i18n::t_args("Album gain {} · peak {}", &[&gain, &format!("{:.6}", f64::from(peak) / 1_000_000.0)]),
        None => chilpa_i18n::t_args("Album gain {}", &[&gain]),
    }
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
pub(crate) fn artist_document(artist: &str, info: &Value, rows: &[crate::TrackRow], mut credit_names: impl FnMut(&str) -> Vec<String>, metadata: impl Fn(&str) -> Value) -> Value {
        let mut artists = Vec::new();
        let artist = artist.trim();
        if !chilpa_library::is_various(artist) {
            add_artist(&mut artists, person(artist, info["artist_ref"].as_str().unwrap_or(""), info));
        }
        for credit in info["credits"].as_array().into_iter().flatten() {
            let name = credit["name"].as_str().unwrap_or("");
            let reference = credit["ref"].as_str().map(str::to_owned).unwrap_or_else(|| credit["id"].as_i64().map(|id| format!("artist:{id}")).unwrap_or_default());
            let mut who = person(name, &reference, info);
            if let Some(role) = crate::album_roles::role_of(credit) {
                who["role"] = json!(crate::album_roles::label(&role));
                if info["plugin"].as_str().unwrap_or("").is_empty() {
                    if let Some((target, route_key)) = crate::album_roles::discovery_target(&role, name) {
                        who["target"] = json!(target);
                        who["key"] = json!(route_key);
                    }
                }
            }
            add_artist(&mut artists, who);
        }
        if !chilpa_library::is_various(artist) && said_by_roles(&credit_names(artist), artist, &artists) {
            artists.retain(|who| who["name"] != artist);
        }
        if chilpa_library::is_various(artist) {
            for row in rows {
                let metadata = metadata(&row.path);
                for name in credit_names(&row.artist) {
                    add_artist(&mut artists, person(&name, metadata["artist_ref"].as_str().unwrap_or(""), info));
                }
            }
            for track in info["track_credits"].as_array().into_iter().flatten() {
                if let Some(name) = track["artist"].as_str() { add_artist(&mut artists, person(name, "", info)); }
            }
        }
        let links = linked_names(&artists);
        let html = json!(if chilpa_library::is_various(artist) && !artists.is_empty() { format!("{} ({links})", escape(artist)) } else if artists.is_empty() { escape(artist) } else { links });
        json!({"artist_html":html,"artist_links":artists})
}

/// Whether a joined credit ("Composer & Orchestra & Conductor") only repeats
/// people the header already names with their roles. One of them without a
/// role keeps the credit, or that person would go unnamed.
fn said_by_roles(names: &[String], credit: &str, artists: &[Value]) -> bool {
    names.len() > 1 && names.iter().all(|name| {
        let name = name.trim().to_lowercase();
        name != credit.to_lowercase()
            && artists.iter().any(|who| who["role"].is_string() && who["name"].as_str().is_some_and(|held| held.to_lowercase() == name))
    })
}

fn person(name: &str, reference: &str, info: &Value) -> Value {
    let plugin = info["plugin"].as_str().unwrap_or("");
    let key = if plugin.is_empty() { name.to_string() }
        else if !reference.is_empty() { format!("{plugin} native:{reference}") }
        else { format!("{plugin} matching-artist-v3:{name}") };
    json!({"name":name.trim(),"target":if plugin.is_empty() { "artist" } else { "source" },"key":key})
}
fn add_artist(artists: &mut Vec<Value>, artist: Value) {
    let name = artist["name"].as_str().unwrap_or("");
    if name.is_empty() || chilpa_library::is_various(name) { return; }
    match artists.iter_mut().find(|item| item["name"].as_str().unwrap_or("").to_lowercase() == name.to_lowercase()) {
        // The same person named again with a role takes the role and its Discovery route.
        Some(seen) => if seen["role"].is_null() && !artist["role"].is_null() {
            seen["role"] = artist["role"].clone();
            if seen["target"] == "artist" && artist["target"] != "artist" {
                seen["target"] = artist["target"].clone();
                seen["key"] = artist["key"].clone();
            }
        },
        None => artists.push(artist),
    }
}
fn linked_names(artists: &[Value]) -> String {
    let separator = if artists.iter().any(|artist| artist["role"].is_string()) { " \u{b7} " } else { ", " };
    artists.iter().enumerate().map(|(index, artist)| {
        let role = artist["role"].as_str().map(|role| format!(" ({})", escape(role))).unwrap_or_default();
        format!("<a href=\"{index}\">{}</a>{role}", escape(artist["name"].as_str().unwrap_or("")))
    }).collect::<Vec<_>>().join(separator)
}
fn role_label(role: &str) -> String {
    let mut label = String::new();
    let mut lower = false;
    for ch in role.chars() {
        if lower && ch.is_uppercase() { label.push(' '); }
        label.push(ch);
        lower = ch.is_lowercase();
    }
    label
}
pub(crate) fn participants(value: &Value, info: &Value) -> Vec<Value> {
    let entries: Vec<Value> = if let Some(text) = value.as_str() {
        text.lines().flat_map(|line| line.split(" - ")).filter_map(|entry| {
            let mut parts = entry.split(", ");
            let name = parts.next()?.trim();
            if name.is_empty() { return None; }
            Some(json!({"name":name,"roles":parts.map(role_label).collect::<Vec<_>>().join(", ")}))
        }).collect()
    } else { value.as_array().cloned().unwrap_or_default() };
    entries.into_iter().filter_map(|entry| {
        let name = entry["name"].as_str()?.trim();
        if name.is_empty() || chilpa_library::is_various(name) { return None; }
        let known = info["artist_links"].as_array().into_iter().flatten().find(|artist| artist["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case(name)));
        let reference = entry["ref"].as_str().unwrap_or("");
        let mut participant = known.cloned().unwrap_or_else(|| person(name, reference, info));
        participant["roles"] = if let Some(roles) = entry["roles"].as_array() { json!(roles.iter().filter_map(Value::as_str).map(role_label).collect::<Vec<_>>().join(", ")) } else { json!(role_label(entry["roles"].as_str().unwrap_or(""))) };
        Some(participant)
    }).collect()
}
fn external_links(artist: &str, title: &str) -> Value {
    let query = format!("{artist} {title}");
    let mut brainz = url::Url::parse("https://musicbrainz.org/search").unwrap();
    brainz.query_pairs_mut().append_pair("query", &query).append_pair("type", "release").append_pair("method", "indexed");
    let mut discogs = url::Url::parse("https://www.discogs.com/search/").unwrap();
    discogs.query_pairs_mut().append_pair("q", &query).append_pair("type", "release");
    let mut last = url::Url::parse("https://www.last.fm/music/").unwrap();
    last.path_segments_mut().unwrap().pop_if_empty().push(artist).push(title);
    json!([{"name":"MusicBrainz","url":brainz.as_str()},{"name":"Discogs","url":discogs.as_str()},{"name":"Last.fm","url":last.as_str()}])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn credits_keep_people_separate_and_reuse_known_artist_routes() {
        let info = json!({"plugin":"fixture","artist_links":[{"name":"Band","target":"source","key":"fixture native:artist:7"}]});
        let credits = participants(&json!("Band, MainArtist - Jean-Michel, MixingEngineer - Player, BackgroundVocalist, Guitar"), &info);
        assert_eq!(credits.len(), 3);
        assert_eq!(credits[0]["key"], "fixture native:artist:7");
        assert_eq!(credits[1]["name"], "Jean-Michel");
        assert_eq!(credits[1]["roles"], "Mixing Engineer");
        assert_eq!(credits[2]["roles"], "Background Vocalist, Guitar");
        assert_eq!(credits[2]["key"], "fixture matching-artist-v3:Player");
    }
    #[test]
    fn compilation_artists_exclude_placeholders_and_escape_markup() {
        let mut artists = Vec::new();
        for name in ["Various Artists", "Player & <Band>", "player & <band>", "V.A.", ""] { add_artist(&mut artists, person(name, "", &json!({}))); }
        assert_eq!(artists.len(), 1);
        assert_eq!(linked_names(&artists), "<a href=\"0\">Player &amp; &lt;Band&gt;</a>");
        assert_eq!(artists[0]["target"], "artist");
    }
    #[test]
    fn external_urls_preserve_reserved_characters_in_names() {
        let links = external_links("AC/DC", "A & B?#");
        let brainz = url::Url::parse(links[0]["url"].as_str().unwrap()).unwrap();
        assert_eq!(brainz.query_pairs().find(|(key,_)| key == "query").unwrap().1, "AC/DC A & B?#");
        assert_eq!(links[2]["url"], "https://www.last.fm/music/AC%2FDC/A%20&%20B%3F%23");
    }
    #[test]
    fn source_information_does_not_require_native_page_capabilities() {
        let mut api = Chilpa::new();
        let album = api.catalog.adopt("fixture.source",None,&crate::source_search::RemoteFound {
            source:"fixture.source".into(),name:"Source".into(),id:"album:7".into(),title:"Record".into(),
            detail:"Band".into(),art:String::new(),duration_ms:0,collection:true,entity:"album".into(),
            item:Some(json!({"kind":"album","ref":"album:7","title":"Record","artist":"Band","description":"Review","copyright":"Publisher","track_credits":[{"title":"Song","performers":"Player, Guitar"}]})),
            no_audio:false,
        });
        let info: Value = serde_json::from_str(&api.album_information(album)).unwrap();
        assert_eq!(info["description"], "Review");
        assert_eq!(info["copyright"], "Publisher");
        assert_eq!(info["track_credits"][0]["performers"], "Player, Guitar");
        let header: Value = serde_json::from_str(&api.album_artist_information(album)).unwrap();
        assert_eq!(header["artist_html"], info["artist_html"]);
        assert_eq!(header["artist_links"], info["artist_links"]);
        assert!(header.get("track_credits").is_none());
        assert_eq!(api.cached_album_page(album).unwrap().artist_information, header.to_string());
        let compilation = api.catalog.adopt("fixture.source", None, &crate::source_search::RemoteFound {
            source: "fixture.source".into(), name: "Source".into(), id: "album:8".into(), title: "Compilation".into(),
            detail: "Various Artists".into(), art: String::new(), duration_ms: 0, collection: true, entity: "album".into(),
            item: Some(json!({"kind":"album","ref":"album:8","title":"Compilation","artist":"Various Artists",
                "credits":[{"name":"Player & <Band>","ref":"artist:9"}],"track_credits":[{"artist":"Guest"}]})), no_audio: false,
        });
        let expected = api.album_artist_information(compilation);
        let page = api.cached_album_page(compilation).unwrap();
        assert_eq!(page.artist_information, expected);
        let document: Value = serde_json::from_str(&page.artist_information).unwrap();
        assert_eq!(document["artist_links"][0]["key"], "fixture.source native:artist:9");
        assert_eq!(document["artist_links"][1]["name"], "Guest");
    }
    #[test]
    fn a_joined_credit_gives_way_once_everyone_in_it_has_a_role() {
        let joined = "Composer & Orchestra & Conductor";
        let names = |credit: &str| credit.split(" & ").map(str::to_string).collect::<Vec<_>>();
        let header = |credits: Value| artist_document(joined, &json!({"credits": credits}), &[], names, |_| Value::Null);
        let shown = |document: &Value| document["artist_links"].as_array().unwrap().iter().map(|who| who["name"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let whole = header(json!([{"name":"Conductor","role":"conductor"},{"name":"orchestra","role":"orchestra"},{"name":"Composer","role":"composer"}]));
        assert_eq!(shown(&whole), ["Conductor", "orchestra", "Composer"]);
        assert!(whole["artist_html"].as_str().unwrap().starts_with("<a href=\"0\">Conductor</a>"), "the links follow the names left");
        let missing = header(json!([{"name":"Conductor","role":"conductor"},{"name":"Composer","role":"composer"}]));
        assert_eq!(shown(&missing), [joined, "Conductor", "Composer"], "the orchestra is named nowhere else");
        assert_eq!(shown(&header(json!([]))), [joined]);
    }

    #[test]
    fn local_information_uses_library_metadata_without_a_plugin() {
        let library = chilpa_library::Library::in_memory().unwrap();
        let source = library.source_id("local", "default").unwrap();
        let album = library.source_edition(source,"record","Record","Band",Some(2001)).unwrap();
        library.connection().execute("INSERT INTO tracks(source_id,external_id,title,artist,album_id,added_at) VALUES (?1,'track.flac','Song','Performer',?2,0)",rusqlite::params![source,album]).unwrap();
        let mut api = Chilpa::new(); api.library = Some(library);
        let info: Value = serde_json::from_str(&api.album_information(album)).unwrap();
        assert_eq!(info["title"], "Record");
        assert_eq!(info["release_date"], "2001");
        assert_eq!(info["released"], "2001");
        assert_eq!(info["track_credits"][0]["artist"], "Performer");
        let header: Value = serde_json::from_str(&api.album_artist_information(album)).unwrap();
        assert_eq!(header["artist_html"], info["artist_html"]);
        assert_eq!(header["artist_links"], info["artist_links"]);
        assert!(header.get("track_credits").is_none(), "the header does not serialize full credits");
        api.library.as_ref().unwrap().connection().execute("UPDATE tracks SET release_date = '2001-09-11' WHERE album_id = ?1", [album]).unwrap();
        let dated: Value = serde_json::from_str(&api.album_information(album)).unwrap();
        assert_eq!(dated["release_date"], "2001-09-11", "the whole date its file says");
        assert_eq!(dated["released"], "September 11, 2001");
        assert!(info["plugin"].is_null());
        assert!(info["description"].is_null());
        api.library.as_ref().unwrap().connection().execute("UPDATE albums SET album_artist='Various Artists' WHERE id=?1", [album]).unwrap();
        let compilation: Value = serde_json::from_str(&api.album_information(album)).unwrap();
        assert_eq!(compilation["artist_html"], "Various Artists (<a href=\"0\">Performer</a>)");
        assert_eq!(compilation["artist_links"][0]["key"], "Performer");
        let header: Value = serde_json::from_str(&api.album_artist_information(album)).unwrap();
        assert_eq!(header["artist_html"], compilation["artist_html"]);
        assert_eq!(header["artist_links"], compilation["artist_links"]);
        api.library.as_ref().unwrap().connection().execute("UPDATE tracks SET artist='Various Artists' WHERE album_id=?1", [album]).unwrap();
        let mislabeled: Value = serde_json::from_str(&api.album_information(album)).unwrap();
        assert_eq!(mislabeled["artist_html"], "Various Artists");
        assert_eq!(mislabeled["artist_links"], json!([]));
    }
}
