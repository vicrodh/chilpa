//! Version selection belongs to the facade, shared by cards and details.

use crate::{Album, Chilpa};
use chilpa_i18n as i18n;

mod writes;
pub(crate) use writes::{Change, Writes};

/// How a month is named in a record's release date.
pub(crate) const MONTH_NAMES: [&str; 12] = [
    i18n::mark("January"), i18n::mark("February"), i18n::mark("March"), i18n::mark("April"),
    i18n::mark("May"), i18n::mark("June"), i18n::mark("July"), i18n::mark("August"),
    i18n::mark("September"), i18n::mark("October"), i18n::mark("November"), i18n::mark("December"),
];

/// "April 26, 1981" when the date is whole, the year when only the year is
/// known, nothing otherwise. The month is named in the window's language
/// and the holes are month, day and year, as QBZ's release dates
/// (`qbz-text-utils/src/dates.rs`); a language that puts the day first
/// says so in its catalog ("{2} de {1} de {3}").
pub(crate) fn release_label(raw: &str) -> String {
    let raw = raw.trim();
    let whole = raw.get(..10).and_then(|head| {
        let mut parts = head.split('-');
        let year = parts.next().filter(|y| y.len() == 4)?.parse::<u32>().ok()?;
        let month = parts.next().filter(|m| m.len() == 2)?.parse::<usize>().ok()?;
        let day = parts.next().filter(|d| d.len() == 2)?.parse::<u32>().ok()?;
        ((1..=12).contains(&month) && (1..=31).contains(&day)).then_some((year, month, day))
    });
    match whole {
        Some((year, month, day)) => i18n::t_args(i18n::mark("{} {}, {}"), &[&i18n::t(MONTH_NAMES[month - 1]), &day.to_string(), &year.to_string()]),
        None => raw.get(..4).filter(|year| year.bytes().all(|b| b.is_ascii_digit())).unwrap_or_default().to_string(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlbumHeading {
    pub kind: String,
    /// The best file's quality, apart so the header can put its icon before it.
    pub quality: String,
    /// The record label, apart so the header can draw it as a chip.
    pub label: String,
    pub discs: String,
    /// A state worth saying (cannot play, failed, still reading), or nothing.
    pub info: String,
    /// Songs and length, joined.
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AlbumSource {
    pub key: String,
    pub label: String,
    pub icon: String,
    pub local: bool,
    pub contain_art: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_release_date_says_as_much_as_it_knows() {
        assert_eq!(release_label("1981-04-26"), "April 26, 1981");
        assert_eq!(release_label("2025-11-06T00:00:00Z"), "November 6, 2025", "the time is not shown");
        assert_eq!(release_label("1999"), "1999");
        assert_eq!(release_label("1999-00-10"), "1999", "a month that is no month leaves the year");
        assert_eq!(release_label(""), "");
        assert_eq!(release_label("soon"), "");
    }

    #[test]
    fn cards_details_and_source_badges_share_one_persisted_choice() {
        let lib = chilpa_library::Library::in_memory().unwrap();
        let local = lib.source_id("local", "default").unwrap();
        let server = lib.source_id("server", "home").unwrap();
        lib.set_source_label(server, "Home server").unwrap();
        lib.set_source_icon(server, "qrc:/source.svg").unwrap();
        let a = lib.source_edition(local, "coda", "Coda", "Band", Some(1982)).unwrap();
        let b = lib.source_edition(server, "coda", "Coda [1994 Remaster]", "Band", Some(1982)).unwrap();
        assert_ne!(a, b, "opaque release ids belong to a source instance");
        for (album, source, bits, rate) in [(a, local, 16, 44100), (b, server, 24, 96000)] {
            lib.connection().execute("INSERT INTO tracks(source_id, external_id, title, artist, album_id, duration_ms, added_at, bit_depth, sample_rate_hz)
                VALUES (?1, '1.flac', 'Track', 'Band', ?2, 1000, 1, ?3, ?4)", rusqlite::params![source, album, bits, rate]).unwrap();
        }
        let mut api = Chilpa::new();
        api.library = Some(lib);
        assert_eq!(api.albums(20, 0).iter().map(|v| v.id).collect::<Vec<_>>(), [a], "the local copy over the server's");
        assert_eq!(api.artist_albums("Band")[0].id, a);
        assert_eq!(api.artist_release_cards("Band", false).len(), 1);
        assert!(api.set_group_artist_versions(false));
        assert_eq!(api.artist_release_cards("Band", false).len(), 2);
        assert_eq!(api.albums(20, 0).len(), 1, "the artist toggle does not change Library or Albums");
        assert!(api.set_group_artist_versions(true));
        let versions = api.album_versions(a);
        assert_eq!(versions.len(), 2);
        assert_eq!((versions[0].id, versions[0].source.local), (a, true));
        assert_eq!(versions[1].id, b);
        assert!(versions[1].label.starts_with("Home server · FLAC"));
        assert_eq!(versions[1].brief, "Home server · FLAC 24-96");
        assert!(versions[1].label.contains("1994 Remaster"));
        assert!(versions[1].label.ends_with("1 track"));
        assert_eq!(versions[1].source.icon, "qrc:/source.svg");
        assert!(!versions[1].source.local);
        assert_eq!(api.album_sources(a).len(), 2);
        assert!(api.select_album_version(a, b));
        assert_eq!(api.albums(20, 0)[0].id, b);
        assert_eq!(api.artist_albums("Band")[0].id, b);
        assert_eq!(api.album_track_rows(b).len(), 1);
        assert_eq!(api.album_detail(b).unwrap().album.track_count, 1);
        assert_eq!(api.album_paths(&[b]), ["1.flac"]);
        assert!(api.set_group_album_versions(false));
        assert_eq!(api.albums(20, 0).len(), 2);
        assert_eq!(api.artist_release_cards("Band", false).len(), 1);
        assert_eq!(api.album_versions(a).len(), 2, "the selector is independent of grid grouping");
        assert!(api.set_group_artist_versions(false));
        assert_eq!(api.artist_release_cards("Band", false).len(), 2);
        assert_eq!(api.album_sources(a).len(), 1);
        assert!(api.set_group_album_versions(true));
        assert_eq!(api.albums(20, 0)[0].id, b, "the choice persists");
    }
}

impl AlbumSource {
    pub(crate) fn of(v: &chilpa_library::store::versions::AlbumVersion) -> Self {
        let label = if !v.source_label.is_empty() { v.source_label.clone() }
            else if v.local { chilpa_i18n::t("Local library") } else { v.source.clone() };
        Self { key: v.source.clone(), label, icon: v.source_icon.clone(), local: v.local, contain_art: false }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct AlbumVersion {
    pub id: i64,
    pub label: String,
    /// What the closed selector shows beside the source's icon.
    pub brief: String,
    pub detail: String,
    pub source: AlbumSource,
    pub explicit: Option<bool>,
    pub ai_generated: Option<bool>,
}

fn edition(title: &str) -> String {
    for (open, close) in [('(', ')'), ('[', ']')] {
        for part in title.split(open).skip(1) {
            if let Some((annotation, _)) = part.split_once(close) {
                let lower = annotation.to_lowercase();
                if ["remaster", "deluxe", "edition", "expanded", "anniversary", "mono", "stereo", "reissue"]
                    .iter().any(|word| lower.contains(word)) { return annotation.to_string(); }
            }
        }
    }
    for separator in [" - ", " – ", " — "] {
        if let Some((_, tail)) = title.rsplit_once(separator) {
            if ["remaster", "deluxe", "edition", "expanded", "anniversary", "reissue"].iter().any(|word| tail.to_lowercase().contains(word)) {
                return tail.to_string();
            }
        }
    }
    String::new()
}

impl Chilpa {
    /// When a record came out, as the library or its source keeps it:
    /// "1981-04-26", or only "1981".
    pub(crate) fn album_release_date(&mut self, id: i64) -> Option<String> {
        if id < 0 {
            let card = self.catalog.card(id)?;
            return card.metadata["release_date"].as_str().filter(|date| !date.trim().is_empty()).map(str::to_owned)
                .or_else(|| card.year.map(|year| year.to_string()));
        }
        self.library()?.album_release_date(id).ok().flatten()
    }

    pub fn album_heading(&mut self, detail: &crate::AlbumDetail, length: &str) -> AlbumHeading {
        let id = detail.album.id;
        let kind = if id < 0 { self.source_album_kind(id) } else { i18n::t("Album").to_uppercase() };
        let info = if id < 0 { self.source_album_info(id) } else { String::new() };
        heading(detail, length, self.album_release_date(id), kind, info)
    }

    pub fn group_artist_versions(&mut self) -> bool {
        if let Some(on) = self.grouping.latest(|c| if let Change::ArtistVersions(on) = c { Some(on) } else { None }) { return on; }
        self.library().is_none_or(|lib| lib.group_artist_versions())
    }

    /// Kept away from the window (`writes`); true when asked.
    pub fn set_group_artist_versions(&mut self, on: bool) -> bool {
        self.invalidate_artist_collections();
        self.keep_grouping(Change::ArtistVersions(on))
    }

    /// I apply the artist page's preference without changing other grids.
    pub fn artist_release_cards(&mut self, name: &str, appearances: bool) -> Vec<Album> {
        let Some(lib) = self.library() else { return Vec::new() };
        crate::artist_library::releases(lib, name, appearances)
    }

    pub fn group_album_versions(&mut self) -> bool {
        if let Some(on) = self.grouping.latest(|c| if let Change::Versions(on) = c { Some(on) } else { None }) { return on; }
        self.library().is_none_or(|lib| lib.group_album_versions())
    }

    /// Kept away from the window (`writes`); true when asked.
    pub fn set_group_album_versions(&mut self, on: bool) -> bool {
        self.keep_grouping(Change::Versions(on))
    }

    /// Whether a library record is kept apart from the other editions of its
    /// name: `Some(true)` apart, `Some(false)` grouped with another, `None`
    /// when it has none to be grouped with or versions are not grouped.
    pub fn album_apart(&mut self, album: i64) -> Option<bool> {
        if !self.group_album_versions() || album <= 0 { return None; }
        if let Some(apart) = self.grouping.latest(|c| match c { Change::Apart(id, apart) if id == album => Some(apart), _ => None }) {
            return Some(apart);
        }
        self.library()?.album_apart(album).ok().flatten()
    }

    /// Keeps a library record apart from the other editions of its name, or
    /// groups it with them again, away from the window (`writes`). True
    /// when asked.
    pub fn set_album_apart(&mut self, album: i64, apart: bool) -> bool {
        album > 0 && self.keep_grouping(Change::Apart(album, apart))
    }

    pub fn selected_album_version(&mut self, id: i64) -> i64 {
        if id < 0 {
            return id;
        }
        self.library().map(|lib| lib.selected_album(id)).unwrap_or(id)
    }

    pub fn select_album_version(&mut self, album: i64, version: i64) -> bool {
        if album < 0 || version < 0 {
            return false;
        }
        match self.library().map(|lib| lib.select_album_version(album, version)) {
            Some(Ok(accepted)) => accepted,
            Some(Err(error)) => { self.now.error = error.to_string(); false }
            None => false,
        }
    }

    pub fn album_versions(&mut self, album: i64) -> Vec<AlbumVersion> {
        if album < 0 {
            return self.source_album_versions(album);
        }
        let Some(lib) = self.library() else { return Vec::new() };
        let versions = lib.version_catalog().map(|c| c.choices(album)).unwrap_or_default();
        version_labels(versions)
    }

    /// The sources a card stands for: its own copy's, and with grouping
    /// across sources, every other copy's of its record.
    pub fn album_sources(&mut self, album: i64) -> Vec<AlbumSource> {
        let own = if album < 0 { self.source_album_sources(album) } else { self.library_album_sources(album) };
        self.copy_sources(album, own)
    }

    fn library_album_sources(&mut self, album: i64) -> Vec<AlbumSource> {
        // Every card asks this: during a server's sync they share one read
        // of the library's editions (`shown_editions`).
        let Some(catalog) = self.shown_editions() else { return Vec::new() };
        let Some(lib) = self.library() else { return Vec::new() };
        let versions = if lib.group_album_versions() { catalog.choices(album) }
            else { catalog.versions.get(&album).cloned().into_iter().collect() };
        let mut seen = std::collections::HashSet::new();
        versions.iter().filter(|v| seen.insert(&v.source)).map(AlbumSource::of).collect()
    }

    pub(crate) fn group_album_cards(&mut self, cards: Vec<Album>) -> Vec<Album> {
        let Some(lib) = self.library() else { return cards };
        let ids: Vec<i64> = cards.iter().map(|a| a.id).collect();
        let ids = lib.grouped_album_ids(&ids).unwrap_or(ids);
        ids.chunks(500).flat_map(|ids| lib.albums_by_ids(ids).unwrap_or_default()).map(crate::browse::album_of).collect()
    }
}

pub(crate) fn version_labels(versions: Vec<chilpa_library::store::versions::AlbumVersion>) -> Vec<AlbumVersion> {
    versions.into_iter().map(|v| {
            // A server's version has an id for a path: its codec says the format.
            let quality = if v.local { crate::quality::Quality::of_file(&v.path, v.bits, v.rate) }
                else { crate::quality::Quality::of_codec(&v.codec, v.bits, v.rate) };
            let (quality, brief) = (quality.long(), quality.brief());
            let location = std::path::Path::new(&v.location).file_name().and_then(|s| s.to_str()).unwrap_or(&v.location);
            let tracks = chilpa_i18n::tf("{} track", "{} tracks", v.tracks as i64, &[&v.tracks.to_string()]);
            let source = AlbumSource::of(&v);
            let annotation = edition(&v.title);
            let annotation = if annotation.is_empty() { edition(location) } else { annotation };
            let annotation = if annotation.is_empty() { annotation } else { format!(" - {annotation}") };
            AlbumVersion { id: v.id, brief: format!("{} · {brief}", source.label), label: format!("{} · {quality}{annotation} · {tracks}", source.label),
                detail: format!("{} · {location}", v.title), source, ai_generated: None, explicit: v.explicit }
        }).collect()
}

pub(crate) fn heading(detail: &crate::AlbumDetail, length: &str, released: Option<String>, kind: String, info: String) -> AlbumHeading {
    let songs = i18n::tf("{} song", "{} songs", detail.album.track_count as i64, &[&detail.album.track_count.to_string()]);
    let released = released.map(|raw| release_label(&raw)).filter(|label| !label.is_empty())
        .or_else(|| detail.album.year.map(|year| year.to_string()));
    AlbumHeading {
        kind: released.map_or(kind.clone(), |released| format!("{kind} · {released}")),
        quality: detail.quality.long(),
        label: detail.label.clone(),
        discs: if detail.discs > 1 { i18n::tf("{} disc", "{} discs", detail.discs as i64, &[&detail.discs.to_string()]) } else { String::new() },
        info,
        summary: format!("{songs} · {length}"),
    }
}
