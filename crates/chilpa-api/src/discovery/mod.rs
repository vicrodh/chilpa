//! Library discovery queries, run by the window's shared read-only worker.
//! Pages contain at most 60 small navigation entries. No additional network
//! worker/cache is retained; existing source refresh policy still applies.
//! Hidden screens submit no queries.
mod genres;
mod genre_summary;
mod album_population;
mod labels;
pub(crate) use labels::letter_groups;
mod works;
pub(crate) use works::WorkList;
mod repertoire;
use chilpa_library::{classical::facts as classical, store::performers::Beside};
use chilpa_repertoire::performers;
mod options;
mod sources;
mod presentation;
mod chosen_art;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod measurement;
#[cfg(test)]
mod source_tests;
#[cfg(test)]
mod album_genres_tests;
#[cfg(test)]
mod presentation_tests;
#[cfg(test)]
mod album_population_tests;
use crate::{AlbumsFound, Filter, Reader, Snapshot, TrackOrder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

const PAGE: usize = 60;

pub(crate) fn genre_identity(name: &str) -> String { genres::strong_identity(name) }
pub(crate) fn genre_lineage(name: &str) -> Vec<String> { genres::lineage(name) }
pub(crate) fn genre_subgenres(identity: &str) -> Vec<&'static str> { genres::subgenres(identity) }
pub(crate) use genres::art_digest as genre_art_digest;

#[derive(Clone, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Selection {
    pub kind: String,
    pub name: String,
    pub work: String,
    pub trail: Vec<String>,
    pub composers: Vec<String>,
    pub recording: String,
    #[serde(rename = "recordingTitle")]
    pub recording_title: String,
    pub performer: String,
    pub album: i64,
    #[serde(rename = "genreToken", skip_serializing_if = "String::is_empty")]
    pub genre_token: String,
    #[serde(rename = "genreId")]
    pub genre_id: i64,
    #[serde(rename = "genreTrack")]
    pub genre_track: i64,
    #[serde(rename = "albumScope")]
    pub album_scope: bool,
    pub excluded_sources: Vec<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub conductor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ensemble: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    /// A list of performers opened on everyone; the page reads it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub all: bool,
}

impl Selection {
    pub fn parse(key: &str) -> Option<Self> {
        (key.len() <= 65536).then(|| serde_json::from_str::<Self>(key).ok()).flatten()
            .filter(|selected| options::valid_sources(&selected.excluded_sources))
            .filter(Self::valid_genre_anchor)
    }

    /// An artist whose records are those credited to them: anyone of the
    /// "Album artists" list, and in "All artists" the stand-in for a
    /// compilation's, which both lists gather from all of its spellings.
    fn credited_only(&self) -> bool {
        self.kind == "artist" && (self.role == "album" || self.role == "all" && chilpa_library::is_various(&self.name))
    }

    fn valid_genre_anchor(&self) -> bool {
        if self.genre_token.is_empty() {
            return !self.album_scope && self.genre_id == 0 && self.genre_track == 0;
        }
        let anchors = usize::from(self.album != 0) + usize::from(self.genre_id > 0) + usize::from(self.genre_track < 0);
        self.kind == "genre" && anchors == 1 && self.genre_id >= 0 && self.genre_track <= 0
            && (!self.album_scope || self.album != 0) && self.genre_token.len() == 64
            && self.genre_token.bytes().all(|byte|byte.is_ascii_hexdigit())
    }
}

/// Separates a discovery selection from the Tracks query whose column
/// selections narrow its tracks: `selection` U+001E `query`.
pub(crate) const SHEET: char = '\u{1e}';

impl Reader {
    pub fn collection_tracks(&self, kind: &str, key: &str, extras: &Filter, mut emit: impl FnMut(crate::FoundTracks)) {
        if kind == "discovery" {
            let (raw, _) = key.split_once(SHEET).unwrap_or((key, ""));
            if let Some(selected) = Selection::parse(raw).filter(|sel| sel.kind == "work" && !sel.recording.is_empty()) {
                emit(self.work_found_tracks(&selected));
                return;
            }
            emit(crate::FoundTracks { snapshot: self.discovery_snapshot_with(key, extras), ..Default::default() });
        } else {
            self.tracks_progressive(key, extras, emit);
        }
    }

    /// A genre's, label's, artist's or composer's library filter, narrowed by a Tracks query's
    /// column selections. The tracks keep the records' order and the
    /// selection's own sources. The Library's shared scope only applies where
    /// the page put it in the key, as Labels does.
    fn discovery_scope_using(&self, selected: &Selection, sheet: &str, extras: &Filter, index: &crate::library_sources::SourceIndex) -> Option<Filter> {
        if !matches!(selected.kind.as_str(), "genre" | "composer" | "label" | "artist") || selected.name.is_empty() { return None; }
        let mut filter = self.discovery_filter_using(selected, index);
        if selected.kind == "genre" && filter.genres.is_empty() { return None; }
        if selected.credited_only() && filter.albums.is_empty() { return None; }
        if !sheet.is_empty() { filter.sheet = crate::TracksQuery::parse(sheet).filter(extras).sheet; }
        Some(filter)
    }

    /// The filter a Tracks query names, or the one of a discovery selection
    /// narrowed by it. `None` when the selection names nothing.
    pub(crate) fn sheet_filter(&self, query: &str, extras: &Filter, index: &crate::library_sources::SourceIndex) -> Option<Filter> {
        let Some((key, sheet)) = query.split_once(SHEET) else { return Some(crate::TracksQuery::parse(query).filter(extras)) };
        let selected = self.resolve_album_genre_using(Selection::parse(key)?, index).ok()?;
        self.discovery_scope_using(&selected, sheet, extras, index)
    }

    pub fn collection_albums(&self, kind: &str, order: &str, group: &str, text: &str, extras: &Filter, scope: &str) -> AlbumsFound {
        if kind == "discovery" { self.discovery_albums_ordered(scope, text, order) }
        else { self.albums_view_scoped(order, group, text, extras, scope) }
    }

    fn discovery_names(&self, composers: bool) -> Vec<(String, usize)> {
        self.discovery_names_using(composers, &[], &self.source_index().1)
    }

    fn discovery_names_using(&self, composers: bool, excluded: &[String], index: &crate::library_sources::SourceIndex) -> Vec<(String, usize)> {
        self.discovery_names_checked(composers, excluded, index).unwrap_or_default()
    }

    fn discovery_names_checked(&self, composers: bool, excluded: &[String], index: &crate::library_sources::SourceIndex) -> Result<Vec<(String, usize)>, String> {
        use chilpa_library::classical::{composer_credited_as, composer_key, known_composers_in_artists};
        if !composers {
            let local = self.lib.genre_names_excluding(excluded).map_err(|error| error.to_string())?;
            let mut names: BTreeMap<String, (String, usize)> = local.into_iter().map(|name| (name.clone(), (name, 0))).collect();
            let through = sources::through(excluded);
            let stars = crate::library_sources::Stars::default();
            for item in index.items.iter().filter(|item| through.passes(item, &stars)) {
                for tag in item.genres.iter().filter(|tag| !tag.trim().is_empty()) {
                    names.entry(tag.clone()).or_insert_with(|| (tag.clone(), 0));
                }
            }
            return Ok(names.into_values().collect());
        }
        let local = self.lib.facet_composers(&Filter::default()).map_err(|error| error.to_string())?;
        let mut names = BTreeMap::<String, (String, usize)>::new();
        // Each one is a person already (`composer_identity`): never two
        // joined here by a rule the library did not follow.
        for row in local {
            if chilpa_library::classical::is_placeholder_composer(&row.label) { continue; }
            let key = composer_key(&row.label);
            if key.is_empty() { continue; }
            names.entry(key).or_insert_with(|| (row.label.clone(), 0)).1 += row.albums;
        }
        let through = sources::through(excluded);
        let stars = crate::library_sources::Stars::default();
        let mut counted = HashSet::new();
        for item in index.items.iter().filter(|item| through.passes(item, &stars)) {
            let inferred;
            let tags: &[String] = if !item.composers.is_empty() { &item.composers } else if chilpa_library::work_titles::is_non_musical_title(&item.title) { &[] } else { inferred = known_composers_in_artists(&item.artists); &inferred };
            let classical = chilpa_genres::any_classical(&item.genres);
            for tag in tags.iter().filter(|tag| !tag.trim().is_empty() && !chilpa_library::classical::is_placeholder_composer(tag)) {
                let display = composer_credited_as(tag, classical);
                let key = composer_key(&display);
                if key.is_empty() { continue; }
                if counted.insert((key.clone(), if item.album != 0 { item.album } else { item.track })) {
                    names.entry(key).or_insert_with(|| (display, 0)).1 += 1;
                }
            }
        }
        Ok(names.into_values().collect())
    }

    #[cfg(test)]
    fn discovery_filter(&self, selected: &Selection) -> Filter {
        self.discovery_filter_using(selected, &self.source_index().1)
    }

    fn discovery_filter_using(&self, selected: &Selection, index: &crate::library_sources::SourceIndex) -> Filter {
        match selected.kind.as_str() {
            "genre" => Filter { genres: genres::Inventory::new(
                &self.discovery_names_using(false, &selected.excluded_sources, index).into_iter().map(|(name, _)| name).collect::<Vec<_>>()).matching(&selected.name), excluded_sources:selected.excluded_sources.clone(), ..Default::default() },
            "label" => Filter {
                labels: self.spellings_of_label(&selected.name, index),
                excluded_sources: selected.excluded_sources.clone(),
                ..Default::default()
            },
            "artist" if selected.credited_only() => Filter {
                albums: self.albums_credited_to(&selected.name, index),
                excluded_sources: selected.excluded_sources.clone(),
                ..Default::default()
            },
            "artist" => Filter {
                artist: Some(selected.name.clone()),
                excluded_sources: selected.excluded_sources.clone(),
                ..Default::default()
            },
            "composer" => {
                use chilpa_library::classical::{composer_credited_as, composer_key};
                let target = composer_key(&selected.name);
                let mut expanded = vec![selected.name.clone()];
                let mut seen = HashSet::from([selected.name.to_lowercase()]);
                if !target.is_empty() {
                    let local = self.lib.facet_composers(&Filter::default()).unwrap_or_default();
                    let people: HashSet<String> = local.iter().map(|row| composer_key(&row.label)).collect();
                    for row in local {
                        if composer_key(&row.label) == target && seen.insert(row.label.to_lowercase()) {
                            expanded.push(row.label);
                        }
                    }
                    for item in &index.items {
                        let classical = chilpa_genres::any_classical(&item.genres);
                        for name in &item.composers {
                            // A source's spelling that is another person of
                            // the library would bring that person's tracks.
                            let spelled = composer_key(name);
                            if spelled != target && people.contains(&spelled) { continue; }
                            if composer_key(&composer_credited_as(name, classical)) == target && seen.insert(name.to_lowercase()) {
                                expanded.push(name.clone());
                            }
                        }
                    }
                }
                Filter { composers: expanded, excluded_sources: selected.excluded_sources.clone(), ..Default::default() }
            }
            _ => Filter::default(),
        }
    }

    /// The records the "Album artists" list counts under this name: the
    /// library's, and those the sources keep saved.
    fn albums_credited_to(&self, name: &str, index: &crate::library_sources::SourceIndex) -> Vec<i64> {
        let mut albums = self.lib.albums_credited_to(name).unwrap_or_else(|error| {
            eprintln!("chilpa-queries: credited records failed: {error}");
            Vec::new()
        });
        let various = chilpa_library::is_various(name);
        let credited = |artist: &str| if various { chilpa_library::is_various(artist) } else { artist.trim().eq_ignore_ascii_case(name.trim()) };
        let saved: std::collections::BTreeSet<i64> = index.items.iter()
            .filter(|item| item.album != 0 && item.saved_album && credited(&item.album_artist)).map(|item| item.album).collect();
        albums.extend(saved);
        albums
    }

    /// The snapshot keeps all parts, including albumless tracks. Existing
    /// source integration and copy grouping apply to genre/composer journeys.
    pub fn discovery_snapshot(&self, key: &str) -> Snapshot {
        self.discovery_snapshot_with(key, &Filter::default())
    }

    /// The same, narrowed by the column selections of a Tracks query that
    /// follows the selection after U+001E.
    pub fn discovery_snapshot_with(&self, key: &str, extras: &Filter) -> Snapshot {
        let (key, sheet) = key.split_once(SHEET).unwrap_or((key, ""));
        let Some(selected) = Selection::parse(key) else { return Snapshot::default() };
        let selected = if selected.genre_token.is_empty() { selected } else {
            let Ok(selected) = self.resolve_album_genre_using(selected,&self.source_index().1) else { return Snapshot::default() };
            selected
        };
        if selected.kind == "work" { return self.work_snapshot(&selected); }
        if performers::is_person(&selected.kind) {
            return self.credited_tracks(&selected, &self.source_index().1).and_then(|tracks| self.lib.role_credit_snapshot(&tracks).map_err(|error| error.to_string())).unwrap_or_default();
        }
        let Some(filter) = self.discovery_scope_using(&selected, sheet, extras, &self.source_index().1) else { return Snapshot::default() };
        self.refresh(&filter, TrackOrder::Album, || true).map(|(_, snapshot)| snapshot).unwrap_or_default()
    }

    pub fn discovery_artists(&self, key: &str) -> Vec<crate::ListedArtist> {
        let selected = Selection::parse(key).unwrap_or_default();
        let Ok(selected) = self.resolve_album_genre_using(selected,&self.source_index().1) else { return Vec::new() };
        let extras = Filter { excluded_sources:if matches!(selected.kind.as_str(), "genre" | "label") { selected.excluded_sources } else { Vec::new() }, ..Default::default() };
        let ids: HashSet<_> = self.discovery_snapshot(key).album_ids.into_iter().collect();
        let pictures = self.lib.artist_pictures().unwrap_or_default();
        let local = self.lib.album_artists_excluding(&ids, &extras.excluded_sources).unwrap_or_default()
            .into_iter().map(|artist| crate::browse::artist_of(artist, &pictures)).collect();
        let (_, source) = self.source_index();
        crate::albums_view::artists::listed_within(local, &source, &extras, false, Some(&ids),
            |id| self.catalog.as_ref().and_then(|catalog| catalog.card(id)).map(|card| card.image).unwrap_or_default())
    }

    pub fn discovery_albums(&self, key: &str, text: &str) -> AlbumsFound {
        self.discovery_albums_ordered(key, text, "title")
    }

    fn discovery_albums_ordered(&self, key: &str, text: &str, order: &str) -> AlbumsFound {
        let within: HashSet<_> = self.discovery_snapshot(key).album_ids.into_iter().collect();
        if within.is_empty() { return AlbumsFound::default(); }
        self.albums_view_within(order, text, &within, &self.source_index().1)
    }

    fn genre_plugin_page(&self, key: &str, selected: &Selection, page: usize) -> Value {
        let empty = || json!({"items": [], "total": 0, "plugins": []});
        if page != 0 || selected.kind != "genre" || selected.name.trim().is_empty() { return empty(); }
        let Some(catalog) = &self.catalog else { return empty(); };
        // A blocked genre's page opens, without what the sources hold of it.
        if catalog.blacklist().hides_genre(&selected.name) { return empty(); }
        let plugins = catalog.genre_plugin_cards(&selected.name);
        let in_library = if plugins.iter().any(|plugin| !plugin.artists.is_empty()) {
            self.discovery_artists(key).into_iter().map(|entry| chilpa_library::store::query::fold(&entry.artist.name)).collect()
        } else { HashSet::new() };
        let rows = plugins.into_iter().filter_map(|plugin| plugin.rails(&in_library)).collect::<Vec<_>>();
        json!({"items": [], "total": 0, "plugins": rows})
    }

    /// JSON for a virtualized page. Search examines the full inventory before
    /// pagination; a genre search can jump directly to a deeply nested style.
    pub fn discovery_page(&self, kind: &str, key: &str, text: &str, page: usize) -> Value {
        self.discovery_page_options(kind, key, text, "{}", page)
    }

    pub fn discovery_page_options(&self, kind: &str, key: &str, text: &str, options: &str, page: usize) -> Value {
        self.discovery_page_shown(kind, key, text, options, page, None)
    }

    /// The same, for a window that shows its `revision` of the library: a long
    /// list is read once for all the pages of it asked for at that revision.
    pub fn discovery_page_shown(&self, kind: &str, key: &str, text: &str, options: &str, page: usize, revision: Option<i32>) -> Value {
        let Some(options) = options::Options::parse(options) else { return json!({"error":chilpa_i18n::t("Invalid discovery options."), "items":[], "total":0}); };
        if kind == "album_genres" && (key.len() > 32 || text.len() > 1024) {
            return json!({"error":chilpa_i18n::t("Invalid discovery selection."),"items":[],"total":0});
        }
        let text = chilpa_library::store::query::fold(text.trim());
        if kind == "album_genres" {
            return match key.parse::<i64>() {
                Ok(album) if album != 0 => self.album_genres_page_using(album,&text,page,PAGE,options.descending(),&self.source_index().1),
                _ => json!({"error":chilpa_i18n::t("Invalid discovery selection."),"items":[],"total":0}),
            };
        }
        let selected = if key.is_empty() { Selection::default() } else {
            let Some(selected) = Selection::parse(key) else { return json!({"error":chilpa_i18n::t("Invalid discovery selection."), "items":[], "total":0}); };
            selected
        };
        let (stamp, index) = self.source_index();
        let selected = match self.resolve_album_genre_using(selected,&index) {
            Ok(selected) => selected,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        if kind == "genre_plugins" { return self.genre_plugin_page(key, &selected, page); }
        if kind == "recordings" {
            let mut selected = selected;
            if let Some(excluded) = &options.excluded_sources { selected.excluded_sources.clone_from(excluded); }
            return self.recordings_page_ordered(&selected, &text, page, options.descending(), &index);
        }
        if selected.kind.is_empty() && performers::kind_of(kind).is_some() {
            return performers::list(&self.lib, &self.classical_using(&index).0, kind, &selected.role, &text, &options.order, page, options.classical);
        }
        if kind == "compositions" || selected.kind == "composer" || performers::is_person(&selected.kind) {
            let played = if selected.kind == "soloist" { self.credited_tracks(&selected, &index).unwrap_or_default() } else { Vec::new() };
            let composer = if selected.kind == "composer" { selected.name.as_str() } else { "" };
            let conductor = if selected.kind == "conductor" {
                selected.name.as_str()
            } else if !options.conductor.is_empty() {
                options.conductor.as_str()
            } else {
                selected.conductor.as_str()
            };
            let ensemble = match selected.kind.as_str() {
                "soloist" => Beside::Tracks(&played),
                "ensemble" => Beside::Group(&selected.name),
                _ if !options.ensemble.is_empty() => Beside::Group(&options.ensemble),
                _ => Beside::Group(&selected.ensemble),
            };
            let classical_only = options.classical && composer.is_empty() && conductor.is_empty() && ensemble.is_empty();
            let asked = works::Asked { composer, conductor, ensemble, text: &text, classical: classical_only, by_album: options.group == "album", shown: revision,
                excluded: options.excluded_sources.as_deref().unwrap_or(&selected.excluded_sources) };
            return self.compositions_page_filtered(&asked, page, &options, &index, Some(&stamp));
        }
        if kind == "labels" {
            let excluded: &[String] = options.excluded_sources.as_deref().unwrap_or(&selected.excluded_sources);
            return self.labels_page_using(&text, &options, excluded, page, (&stamp, &index));
        }
        if kind == "label" {
            if selected.kind != "label" { return json!({"error":chilpa_i18n::t("Invalid discovery selection."),"items":[],"total":0}); }
            return self.label_page_using(&selected, (&stamp, &index));
        }
        if kind == "composers" {
            let classical = options.classical.then(|| self.classical_using(&index).1);
            let mut names: Vec<_> = self.discovery_names(true).into_iter()
                .filter(|(name, _)| chilpa_library::store::query::fold(name).contains(&text))
                .filter(|(name, _)| classical.as_ref().is_none_or(|classical| classical.composer(name))).collect();
            names.sort_by(|(a, x), (b, y)| {
                let albums = if options.order == "albums" { y.cmp(x) } else { std::cmp::Ordering::Equal };
                albums.then_with(|| chilpa_collate::natural(a, b)).then_with(|| a.cmp(b))
            });
            if options.descending() { names.reverse(); }
            let letters = if page == 0 && options.order != "albums" {
                labels::letter_index_json(names.iter().map(|(name, _)| chilpa_library::letter_of(name)))
            } else {
                Vec::new()
            };
            let total = names.len();
            let items: Vec<_> = names.into_iter().skip(page.saturating_mul(PAGE)).take(PAGE).map(|(name, albums)| {
                let portrait = self.lib.artist_artwork(&name).ok().flatten().unwrap_or_default();
                let known = classical::person_composer(&name);
                json!({"kind":"composer", "name":name, "albums":albums, "portrait":portrait,
                    "years":known.map(|known| known.years()).unwrap_or_default(),
                    "period":known.map(|known| classical::period_label(known.period)).unwrap_or_default()})
            }).collect();
            return json!({"total":total,"items":items,"classical":options.classical,"letters":letters});
        }
        let excluded: &[String] = if selected.album_scope { &selected.excluded_sources }
            else { options.excluded_sources.as_deref().unwrap_or(&selected.excluded_sources) };
        self.genre_page_using(&selected, &text, &options, excluded, page, &index)
    }

    fn genre_page_using(&self, selected: &Selection, text: &str, options: &options::Options, excluded: &[String], page: usize, index: &crate::library_sources::SourceIndex) -> Value {
        let tags = match self.discovery_names_checked(false, excluded, index) {
            Ok(names) => names.into_iter().map(|(name, _)| name).collect::<Vec<_>>(),
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let inventory = genres::Inventory::new(&tags);
        let populated = match self.populated_genres(&inventory, excluded, index) {
            Ok(populated) => populated,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let mut names = inventory.browse((selected.kind == "genre").then_some(selected.name.as_str()), &text, &options.scope);
        names.retain(|name| inventory.populated_by(name, &populated));
        if options.descending() { names.reverse(); }
        let total = names.len();
        let names: Vec<_> = names.into_iter().skip(page.saturating_mul(PAGE)).take(PAGE).collect();
        let mut summarized = names.clone();
        if selected.kind == "genre" { summarized.push(selected.name.clone()); }
        let summaries = match self.genre_summaries_using(&summarized, &inventory, excluded, index) {
            Ok(summaries) => summaries,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let chosen = chosen_art::choices();
        let items = names.into_iter().zip(&summaries).map(|(name, summary)| {
            let styles = inventory.records_for(&name).len();
            let label = presentation::Label::new(&name);
            let key = self.genre_entry_key(&name, &label, excluded, index)?;
            let portrait = chosen_art::portrait(&chosen, &name);
            Ok(json!({"kind":"genre", "name":label.text, "nameTruncated":label.truncated, "nameChars":label.chars,
                "key":key, "portraitChosen":!portrait.is_empty(), "portrait":portrait, "styles":styles, "albums":summary.albums, "looseTracks":summary.loose_tracks, "images":summary.images, "art":genres::art(&name)}))
        }).collect::<Result<Vec<_>,String>>();
        let items = match items {
            Ok(items) => items,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let resolutions = inventory.records_for(&selected.name);
        let breadcrumb: Vec<_> = genres::breadcrumb(&selected.name).iter().map(|name|presentation::Label::new(name)).collect();
        let portrait = chosen_art::portrait(&chosen, &selected.name);
        json!({"portraitChosen":!portrait.is_empty(), "portrait":portrait, "total":total, "excluded_sources":excluded, "sources":self.discovery_sources_using(index), "art":genres::art(&selected.name), "taxonomyVersion":genres::VERSION, "resolutions":resolutions.iter().take(PAGE).map(|record|presentation::resolution(record)).collect::<Vec<_>>(),
            "resolutionTotal":resolutions.len(), "parents":genres::parents(&selected.name), "parentRelations":genres::parent_relations(&selected.name),
            "breadcrumb":breadcrumb.iter().map(|label|&label.text).collect::<Vec<_>>(),
            "breadcrumbTruncated":breadcrumb.iter().map(|label|label.truncated).collect::<Vec<_>>(),
            "breadcrumbChars":breadcrumb.iter().map(|label|label.chars).collect::<Vec<_>>(),
            "summary":if selected.kind == "genre" { summaries.last() } else { None }, "items":items})
    }

    /// The tracks behind the page of a conductor, a soloist or a group.
    fn credited_tracks(&self, selected: &Selection, index: &crate::library_sources::SourceIndex) -> Result<Vec<i64>, String> {
        performers::tracks(&self.lib, &self.classical_using(index).0, &selected.kind, &selected.name)
    }
}
