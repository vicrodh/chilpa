//! Merge ordered SQL works with integrated source tags, without fetching a
//! catalog or retaining the library's complete inventory. Each matching source
//! work retains sort keys, a borrowed entry and its album ids for this query.
//! Live collection roots may exceed the source index's pruning target; only
//! 60 owned work cards cross the facade. The works of the list last read
//! stay in the reader for its next pages.
use super::{classical::{self, work_facts, Classical}, options::Options, performers, Beside, Selection, PAGE};
use crate::{library_sources::{SourceIndex, SourceItem}, Reader, Snapshot, Totals};
use chilpa_library::store::{compositions::{Composition, Place, work_key}, query::fold, work_copies::{Edition, WorkCopies, WorkScope}};
use chilpa_library::work_filter::{Chosen, Listed};
use chilpa_library::classical::known_work;
use chilpa_library::work_order;
use chilpa_library::work_titles::{common_album_work_prefixes, split_work_section, standalone_classical_work, work_from_part_or_movement};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, BTreeSet, HashMap, HashSet}, sync::{Arc, OnceLock}};

#[cfg(test)]
fn work_of(item: &SourceItem) -> Option<String> {
    if chilpa_library::work_titles::is_non_musical_title(&item.title) { return None; }
    let tagged = item.work.trim_matches(' ');
    if !tagged.trim().is_empty() { return (!chilpa_library::work_titles::is_excluded_work(tagged)).then(|| tagged.to_string()); }
    chilpa_library::work_titles::work_from_title(&item.title, &item.composers)
}

fn resolve_source_works(index: &SourceIndex, classical: &Classical) -> HashMap<usize, (String, Option<u32>)> {
    let mut resolved = HashMap::new();
    let mut pending_by_album: HashMap<(&str, i64), Vec<(usize, &SourceItem)>> = HashMap::new();
    let mut all_by_album: HashMap<(&str, i64), Vec<(usize, &SourceItem)>> = HashMap::new();
    for (idx, item) in index.items.iter().enumerate().filter(|(_, item)| item.track != 0) {
        if item.album != 0 { all_by_album.entry((item.plugin.as_str(), item.album)).or_default().push((idx, item)); }
        if chilpa_library::work_titles::is_non_musical_title(&item.title) { continue; }
        let is_classical = classical.work(&item.composers, classical.genre(&item.genres));
        let tagged = item.work.trim();
        if !tagged.is_empty() {
            if !chilpa_library::work_titles::is_excluded_work(tagged) {
                resolved.insert(idx, if is_classical { split_work_section(tagged).map_or_else(|| (tagged.to_string(), None), |(base, ord)| (base.to_string(), Some(ord))) } else { (tagged.to_string(), None) });
            }
            continue;
        }
        if let Some(work) = work_from_part_or_movement(&item.title, &item.composers, is_classical) {
            resolved.insert(idx, (work, None));
            continue;
        }
        if is_classical && !item.composers.is_empty() {
            pending_by_album.entry((item.plugin.as_str(), item.album)).or_default().push((idx, item));
        }
    }
    for ((plugin, album), group) in pending_by_album {
        let prefixes = if album != 0 {
            let mut full = all_by_album.remove(&(plugin, album)).unwrap_or_default();
            if full.len() >= 2 {
                full.sort_by_key(|(_, item)| (item.disc.unwrap_or(0), item.number.unwrap_or(0), item.track));
                let mut album_composers = Vec::new();
                for (_, item) in &full {
                    for name in &item.composers {
                        if !name.trim().is_empty() && !album_composers.iter().any(|seen: &String| seen.eq_ignore_ascii_case(name)) {
                            album_composers.push(name.clone());
                        }
                    }
                }
                let titles: Vec<(i64, &str)> = full.iter().map(|(idx, item)| (*idx as i64, item.title.as_str())).collect();
                common_album_work_prefixes(&titles, &album_composers)
            } else {
                HashMap::new()
            }
        } else {
            HashMap::new()
        };
        for (idx, item) in group {
            if let Some(prefix) = prefixes.get(&(idx as i64)) {
                resolved.insert(idx, (prefix.clone(), None));
            } else if let Some(work) = standalone_classical_work(&item.title, &item.composers) {
                resolved.insert(idx, (work, None));
            }
        }
    }
    for (idx, (work, _)) in &mut resolved {
        if let Some(known) = known_work(work, &index.items[*idx].composers) { *work = known.to_string(); }
    }
    resolved
}

fn key_of(item: &SourceItem, work: &str) -> String {
    work_key(work, &item.composers, json!(format!("{}:{}", item.plugin, if item.album != 0 { item.album } else { item.track })))
}

#[cfg(test)]
fn key(item: &SourceItem) -> String { key_of(item, &work_of(item).unwrap_or_default()) }

/// Where a work goes by name, in the order SQL streams the library's: its
/// numbers count, and the key breaks a tie.
fn rank(title: &str, key: &str) -> (String, String) { (chilpa_collate::natural_key(&title.to_lowercase()), key.to_string()) }

struct PartRef<'a> {
    plugin: &'a str,
    album: i64,
    disc: i64,
    number: i64,
    track: i64,
    title: &'a str,
    section_ordinal: Option<u32>,
}

struct Remote<'a> {
    first: &'a SourceItem,
    title: String,
    albums: HashSet<i64>,
    places: Vec<Place>,
    part_refs: Vec<PartRef<'a>>,
    sources: BTreeSet<&'a str>,
    tracks: usize,
    duration_ms: u64,
    classical_genre: bool,
}

fn count_recording_runs(parts: &mut [PartRef<'_>]) -> usize {
    parts.sort_by_key(|part| (part.plugin, if part.album != 0 { part.album } else { -part.track }, part.disc, part.number, part.track));
    let (mut total, mut idx) = (0usize, 0usize);
    while idx < parts.len() {
        let (plugin, album) = (parts[idx].plugin, parts[idx].album);
        if album == 0 { total += 1; idx += 1; continue; }
        total += 1;
        let mut max_ordinal = 0u32;
        while idx < parts.len() && parts[idx].plugin == plugin && parts[idx].album == album {
            if let Some(ord) = parts[idx].section_ordinal.or_else(|| chilpa_library::work_titles::top_level_part_ordinal(parts[idx].title)) {
                if ord == 1 && max_ordinal > 1 { total += 1; max_ordinal = 1; } else { max_ordinal = max_ordinal.max(ord); }
            }
            idx += 1;
        }
    }
    total
}

fn source_labels(index: &SourceIndex) -> HashMap<&str, &str> {
    index.sources.iter().filter_map(|source| Some((source.key.split_once(':')?.1, source.label.as_str()))).collect()
}

fn source_label<'a>(labels: &HashMap<&str, &'a str>, plugin: &'a str) -> &'a str {
    labels.get(plugin).copied().filter(|label| !label.is_empty()).unwrap_or(plugin)
}

fn remote<'a>(index: &'a SourceIndex, asked: &Asked<'_>, copies: &WorkCopies, classical: &Classical) -> BTreeMap<(String, String), Remote<'a>> {
    let text = fold(asked.text);
    let composer = classical::composer_key(asked.composer);
    let (resolved, labels) = (resolve_source_works(index, classical), source_labels(index));
    let mut works = BTreeMap::<(String, String), Remote<'a>>::new();
    for (idx, item) in index.items.iter().enumerate().filter(|(_, item)| item.track != 0 && !copies.hides(item.album) && !left_out(item, asked.excluded)) {
        let context = chilpa_genres::any_classical(&item.genres);
        if !composer.is_empty() && !item.composers.iter().any(|name| classical::composer_key(&classical::composer_credited_as(name, context)) == composer) { continue; }
        let Some((title, section_ordinal)) = resolved.get(&idx).cloned() else { continue };
        if !fold(&title).contains(&text) && !item.composers.iter().any(|name| fold(name).contains(&text)) { continue; }
        let at = rank(&title, &key_of(item, &title));
        let work = works.entry(at).or_insert_with(|| Remote { first: item, title: title.clone(), albums: HashSet::new(), places: Vec::new(), part_refs: Vec::new(),
            sources: BTreeSet::new(), tracks: 0, duration_ms: 0, classical_genre: false });
        if title < work.title { work.first = item; work.title = title; }
        if item.album != 0 { work.albums.insert(item.album); }
        Place { album: item.album, disc: item.disc.unwrap_or(0), number: item.number.unwrap_or(0), track: item.track, tracks: 1, duration_ms: item.duration_ms,
            plugin: item.plugin.clone(), source: source_label(&labels, &item.plugin).to_owned() }.count(&mut work.places);
        work.part_refs.push(PartRef {
            plugin: &item.plugin,
            album: item.album,
            disc: item.disc.unwrap_or(0),
            number: item.number.unwrap_or(0),
            track: item.track,
            title: item.title.as_str(),
            section_ordinal,
        });
        work.sources.insert(&item.plugin);
        work.tracks += 1;
        work.duration_ms += item.duration_ms;
        work.classical_genre |= classical.genre(&item.genres);
    }
    works
}

fn owned(((_, key), mut work): ((String, String), Remote<'_>), labels: &HashMap<&str, &str>) -> Composition {
    let recordings = count_recording_runs(&mut work.part_refs);
    Composition { key, title: work.title, composers: work.first.composers.iter().filter(|name| !chilpa_library::classical::is_placeholder_composer(name)).cloned().collect(),
        albums: work.albums.len(), album_ids: work.albums.into_iter().collect(), tracks: work.tracks, recordings, duration_ms: work.duration_ms,
        example_track: work.first.track, sources: work.sources.into_iter().map(|plugin| source_label(labels, plugin).to_owned()).collect(),
        classical_genre: work.classical_genre,
        work_type: None, catalogue_number: None, composed_year: None, instrumentation: None, has_sections: false, places: work.places }
}

/// Which works a page lists, before a period or a form narrows them.
#[derive(Clone, Copy, Default)]
pub(super) struct Asked<'a> {
    pub composer: &'a str,
    pub conductor: &'a str,
    pub ensemble: Beside<'a>,
    pub text: &'a str,
    /// Of the classical tradition only.
    pub classical: bool,
    /// With their place on each album.
    pub by_album: bool,
    pub excluded: &'a [String],
    /// The revision of the library the window shows, when a window asks.
    pub shown: Option<i32>,
}

impl Asked<'_> {
    fn key(&self) -> String {
        let beside = match self.ensemble { Beside::Group(name) => json!(name), Beside::Tracks(ids) => json!(ids) };
        // The words for periods and forms are kept with the works.
        json!([self.composer, self.conductor, beside, self.text, self.classical, self.by_album, self.excluded, chilpa_i18n::current_language()]).to_string()
    }
}

fn left_out(item: &SourceItem, excluded: &[String]) -> bool { !excluded.is_empty() && excluded.contains(&item.source_key()) }

/// The works of one list, kept while its pages are read and the library and
/// the sources stay as they are.
pub(crate) struct WorkList {
    rows: Vec<Listed>,
    copies: WorkCopies,
    sources: Vec<Value>,
    /// The albums they are recorded on, read when a page groups by them.
    titles: OnceLock<HashMap<i64, String>>,
}

/// The sources there are, by the name rows carry: empty for this computer.
fn badges(sources: &[Value]) -> HashMap<&str, Value> {
    sources.iter().map(|source| {
        let local = source["key"].as_str().is_some_and(|key| key.starts_with("local:"));
        let label = if local { "" } else { source["label"].as_str().unwrap_or_default() };
        (label, json!({"label": if local { chilpa_i18n::t("Local") } else { label.to_string() }, "icon": source["icon"], "local": local}))
    }).collect()
}

/// `names`, each once, as a row draws them: this computer first.
fn drawn<'a>(names: impl Iterator<Item = &'a str>, badges: &HashMap<&str, Value>) -> Vec<Value> {
    names.collect::<BTreeSet<_>>().into_iter().map(|name| badges.get(name).cloned().unwrap_or_else(|| {
        json!({"label": if name.is_empty() { chilpa_i18n::t("Local") } else { name.to_string() }, "icon": "", "local": name.is_empty()})
    })).collect()
}

fn push_unique(list: &mut Vec<String>, values: &[String]) {
    for value in values {
        let trimmed = value.trim();
        if !trimmed.is_empty() && !list.iter().any(|seen| seen.eq_ignore_ascii_case(trimmed)) {
            list.push(trimmed.to_string());
        }
    }
}

impl Reader {
    /// The classical genres of the library's tags and sources, and who
    /// composes in them.
    pub(super) fn classical_using(&self, index: &SourceIndex) -> (Vec<String>, Classical) {
        let tags: Vec<String> = self.discovery_names_using(false, &[], index).into_iter().map(|(name, _)| name).collect();
        let genres = super::genres::Inventory::new(&tags).matching("Classical");
        let mut found = Classical::new(&genres, self.lib.classical_composers().unwrap_or_default());
        let credited: Vec<String> = index.items.iter().filter(|item| found.genre(&item.genres))
            .flat_map(|item| item.composers.iter().map(|name| classical::composer_credited_as(name, true))
                .filter(|name| chilpa_library::classical::stands(name, &item.genres))).collect();
        found.add_composers(&credited);
        (genres, found)
    }

    #[cfg(test)]
    pub(super) fn compositions_page(&self, composer: &str, text: &str, page: usize, descending: bool, only_classical: bool, index: &SourceIndex) -> Value {
        let options = Options { order: if descending { "name-desc" } else { "name" }.into(), ..Default::default() };
        self.compositions_page_filtered(&Asked { composer, text, classical: only_classical, ..Default::default() }, page, &options, index, None)
    }

    /// The library's copies of each record and the sources', without the
    /// `excluded` ones: a source's own record gives way to the library's.
    pub(super) fn copies_using(&self, index: &SourceIndex, excluded: &[String]) -> Result<WorkCopies, String> {
        let mut copies = WorkCopies::clone(&*self.lib.work_copies(excluded).map_err(|error| error.to_string())?);
        let labels = source_labels(index);
        let mut records = BTreeMap::<(&str, i64), Edition>::new();
        for item in index.items.iter().filter(|item| item.track != 0 && item.album != 0 && !left_out(item, excluded)) {
            let record = records.entry((&item.plugin, item.album)).or_insert_with(|| Edition { title: item.album_title.clone(), artist: item.album_artist.clone(), tracks: 0, duration_ms: 0 });
            record.tracks += 1;
            record.duration_ms += item.duration_ms;
        }
        for ((plugin, album), edition) in records { copies.add(album, plugin, source_label(&labels, plugin), &edition); }
        Ok(copies.counted())
    }

    /// Every work `asked` for, by name: read once for all the pages of it.
    fn work_list(&self, asked: &Asked<'_>, index: &SourceIndex, stamp: Option<&crate::library_sources::Stamp>) -> Result<Arc<WorkList>, String> {
        let read = || {
            let (genres, classical) = self.classical_using(index);
            self.read_ahead_classical_records(index, &classical);
            let copies = self.copies_using(index, asked.excluded)?;
            let rows = self.compositions_ordered_using(asked, &copies, index, &genres, &classical)?
                .into_iter().map(|(work, of_genre)| Listed::new(work, of_genre)).collect();
            Ok(Arc::new(WorkList { rows, copies, sources: self.discovery_sources_using(index), titles: OnceLock::new() }))
        };
        match stamp { Some(stamp) => self.cached_works(asked.key(), asked.shown, stamp, read), None => read() }
    }

    pub(super) fn compositions_page_filtered(&self, asked: &Asked<'_>, page: usize, options: &Options, index: &SourceIndex, stamp: Option<&crate::library_sources::Stamp>) -> Value {
        let list = match self.work_list(asked, index, stamp) {
            Ok(list) => list,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let (order, group) = (options.order.as_str(), options.group.as_str());
        let chosen = Chosen { periods: &options.periods, forms: &options.forms };
        let mut works: Vec<&Listed> = list.rows.iter().filter(|work| chosen.keeps(work)).collect();
        let count = works.len();
        // Whether any work of the whole result has them: empty columns stay hidden.
        let columns = json!({"date": works.iter().any(|row| row.work.composed_year.is_some()),
            "instrumentation": works.iter().any(|row| row.work.instrumentation.as_deref().is_some_and(|text| !text.trim().is_empty()))});
        let ungrouped = HashMap::new();
        let titles = if group == "album" { list.titles.get_or_init(|| self.recorded_album_titles(&list.rows, index)) } else { &ungrouped };
        let groups = work_order::arrange(&mut works, order, group, !asked.composer.is_empty(), titles, |row| &row.work);
        let window = page.saturating_mul(PAGE)..page.saturating_add(1).saturating_mul(PAGE);
        let mut heads = BTreeMap::new();
        let mut shown = Vec::with_capacity(PAGE);
        let mut total = count;
        if groups.is_empty() {
            shown.extend(works.iter().skip(window.start).take(PAGE).map(|row| (row.work.clone(), row.classical)));
        } else {
            total = 0;
            for found in groups {
                if window.contains(&total) { heads.insert(total - window.start, self.group_head(group, &found, index)); }
                total += 1;
                for at in found.works {
                    let row = works[at];
                    if window.contains(&total) { shown.push((if group == "album" { work_order::on_album(&row.work, found.album) } else { row.work.clone() }, row.classical)); }
                    total += 1;
                }
            }
        }
        let (artwork, example_albums) = self.composition_examples(shown.iter().map(|(work, _)| work.example_track));
        let badges = badges(&list.sources);
        let mut items: Vec<_> = shown.into_iter().map(|(work, is_classical)| {
            let facts = work_facts(&work);
            // Under an album a row is what that album has of the work.
            let place = work.places.first().filter(|_| group == "album");
            let albums = place.map_or(work.album_ids.as_slice(), |place| std::slice::from_ref(&place.album));
            let sources = drawn(work.sources.iter().map(String::as_str).chain(albums.iter().flat_map(|album| list.copies.also(*album)).map(String::as_str)), &badges);
            json!({"kind":"work","recording":place.map(Place::recording),"recordingTitle":place.and_then(|place| titles.get(&place.album)),
                "name":work.title,"work":work.key,"composers":work.composers,
                "albums":work.albums,"album":example_albums.get(&work.example_track).copied().unwrap_or(0),
                "tracks":work.tracks,"recordings":work.recordings,"duration":work.duration_ms,
                "sources":sources,"artwork":artwork.get(&work.example_track),"classical":is_classical,
                "form":facts.form,"period":facts.period,"date":facts.date,"instrumentation":facts.instrumentation,
                "workType":work.work_type,"catalogueNumber":work.catalogue_number,"hasSections":work.has_sections})
        }).collect();
        for (at, head) in heads { items.insert(at, head); }
        let about = classical::person_composer(asked.composer).map(|known| json!({
            "name":known.name,"years":known.years(),"period":classical::period_label(known.period)}));
        let mut filters = chosen.choices(&list.rows);
        filters["sources"] = json!(list.sources);
        json!({"total":total,"works":count,"items":items,"classical":asked.classical,"composer":about,"columns":columns,"filters":filters})
    }

    /// The titles of the albums these works are recorded on.
    fn recorded_album_titles(&self, works: &[Listed], index: &SourceIndex) -> HashMap<i64, String> {
        let wanted: BTreeSet<i64> = works.iter().flat_map(|row| row.work.album_ids.iter().copied()).collect();
        let mut titles: HashMap<i64, String> = index.items.iter().filter(|item| item.album < 0 && !item.album_title.is_empty() && wanted.contains(&item.album))
            .map(|item| (item.album, item.album_title.clone())).collect();
        let local: Vec<i64> = wanted.into_iter().filter(|id| *id > 0).collect();
        for ids in local.chunks(500) {
            titles.extend(self.lib.albums_by_ids(ids).unwrap_or_default().into_iter().map(|(album, _)| (album.id, album.title)));
        }
        titles
    }

    /// The row that opens a group: a composer with the years and period the
    /// table knows, or an album with its artist and cover.
    fn group_head(&self, kind: &str, group: &work_order::Group, index: &SourceIndex) -> Value {
        let mut head = json!({"kind":"group","group":kind,"name":group.name,"album":group.album,"count":group.works.len(),"detail":"","artwork":""});
        if kind == "composer" && !group.name.is_empty() {
            let known = classical::person_composer(&group.name);
            head["detail"] = json!(known.map(|known| [known.years(), classical::period_label(known.period)].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" \u{00b7} ")).unwrap_or_default());
            head["artwork"] = json!(self.lib.artist_artwork(&group.name).ok().flatten().unwrap_or_default());
        } else if group.album > 0 {
            if let Some((album, _)) = self.lib.albums_by_ids(&[group.album]).unwrap_or_default().into_iter().next() {
                head["detail"] = json!(album.album_artist);
                head["artwork"] = json!(album.artwork_path.unwrap_or_default());
            }
        } else if group.album < 0 {
            head["detail"] = json!(index.items.iter().find(|item| item.album == group.album && !item.album_artist.is_empty()).map(|item| item.album_artist.as_str()).unwrap_or_default());
            head["artwork"] = json!(self.catalog.as_ref().and_then(|catalog| catalog.card(group.album)).map(|card| card.image).unwrap_or_default());
        }
        head
    }

    /// Saved source records of a classical genre whose tracks were never
    /// read carry no works yet: their tracks are read ahead while a work
    /// page is shown, 16 records per request.
    pub(super) fn read_ahead_classical_records(&self, index: &SourceIndex, classical: &Classical) {
        let Some(catalog) = &self.catalog else { return };
        let records: Vec<i64> = index.items.iter().filter(|item| item.track == 0 && item.album < 0 && classical.genre(&item.genres))
            .map(|item| item.album).take(16).collect();
        if !records.is_empty() { catalog.read_ahead_tracks(&records); }
    }

    fn composition_examples(&self, ids: impl Iterator<Item = i64>) -> (HashMap<i64, String>, HashMap<i64, i64>) {
        let (local, remote): (Vec<_>, _) = ids.partition(|id| *id > 0);
        let mut covers = HashMap::new();
        let mut albums = HashMap::new();
        for track in self.lib.tracks_by_ids(&local).unwrap_or_default() {
            if let Some(cover) = track.artwork_path { covers.insert(track.id, cover); }
            if let Some(album) = track.album_id.filter(|&id| id != 0) { albums.insert(track.id, album); }
        }
        if let Some(catalog) = &self.catalog {
            for (track, cover) in catalog.tracks_by_ids(&remote) {
                if !cover.is_empty() { covers.insert(track.id, cover); }
                if track.album_id != 0 { albums.insert(track.id, track.album_id); }
            }
        }
        (covers, albums)
    }

    fn composition_artwork(&self, ids: impl Iterator<Item = i64>) -> HashMap<i64, String> {
        self.composition_examples(ids).0
    }

    #[cfg(test)]
    pub(super) fn discovery_compositions_using(&self, composer: &str, text: &str, page: usize, index: &SourceIndex) -> Result<(Vec<Composition>, usize), String> {
        let rows = self.compositions_ordered_using(&Asked { composer, text, ..Default::default() }, &self.copies_using(index, &[])?, index, &[], &Classical::default())?;
        let total = rows.len();
        Ok((rows.into_iter().map(|(work, _)| work).skip(page * PAGE).take(PAGE).collect(), total))
    }

    /// The library's works and the sources', merged by name, and whether each
    /// has a track of a classical genre.
    pub(super) fn compositions_ordered_using(&self, asked: &Asked<'_>, copies: &WorkCopies, index: &SourceIndex, genres: &[String], classical: &Classical) -> Result<Vec<(Composition, bool)>, String> {
        let labels = source_labels(index);
        let role_filtered = !asked.conductor.trim().is_empty() || !asked.ensemble.is_empty();
        let extra = if role_filtered { BTreeMap::new() } else { remote(index, asked, copies, classical) };
        let mut extra = extra.into_iter().peekable();
        let mut rows = Vec::new();
        let mut take = |work: Composition| {
            let is_classical = work.classical_genre;
            if !asked.classical || is_classical { rows.push((work, is_classical)); }
        };
        let scope = WorkScope { excluded: asked.excluded, every_copy: false };
        self.lib.visit_compositions_filtered(scope, asked.composer, asked.conductor, asked.ensemble, asked.text, false, genres, asked.by_album, |mut local| {
            let at = rank(&local.title, &local.key);
            while extra.peek().is_some_and(|(remote, _)| *remote < at) { take(owned(extra.next().unwrap(), &labels)); }
            if extra.peek().is_some_and(|(remote, _)| *remote == at) {
                let mut remote = extra.next().unwrap().1;
                local.albums += remote.albums.len();
                local.album_ids.extend(remote.albums.iter().copied());
                local.places.append(&mut remote.places);
                local.tracks += remote.tracks;
                local.recordings += count_recording_runs(&mut remote.part_refs);
                local.duration_ms += remote.duration_ms;
                local.classical_genre |= remote.classical_genre;
                local.sources.extend(remote.sources.into_iter().map(|plugin| source_label(&labels, plugin).to_owned()));
            }
            take(local);
        }).map_err(|error| error.to_string())?;
        for work in extra { take(owned(work, &labels)); }
        Ok(rows)
    }

    fn work_parts(&self, selected: &Selection) -> Result<Vec<Part>, String> {
        self.work_parts_using(selected, &self.source_index().1)
    }

    fn part_from_composition(
        work_key: String,
        work_title: String,
        composers: Vec<String>,
        row: chilpa_library::store::compositions::CompositionPart,
        local: &str,
    ) -> Part {
        Part {
            id: row.id, album: row.album, name: row.name, artist: row.artist.clone(), album_artist: row.album_artist,
            track_artists: (!row.artist.trim().is_empty()).then(|| vec![row.artist]).unwrap_or_default(),
            track_title: row.track_title, disc: row.disc, number: row.number, duration: row.duration_ms,
            source: "library".into(), source_name: if row.source.is_empty() { local.to_string() } else { row.source },
            year: row.year, recording_key: String::new(),
            work_key, work_title, composers,
            section_title: row.section_title,
            section_ordinal: row.section_ordinal,
            movement_number: row.movement_number,
            movement_total: row.movement_total,
            part_title: row.part_title,
            conductors: row.conductors,
            ensembles: row.ensembles,
            soloists: row.soloists,
        }
    }

    fn work_parts_using(&self, selected: &Selection, index: &SourceIndex) -> Result<Vec<Part>, String> {
        let local = chilpa_i18n::t("Local");
        let labels = source_labels(index);
        let (genres, classical) = self.classical_using(index);
        let mut parts: Vec<Part> = if performers::is_person(&selected.kind) && selected.work.is_empty() {
            self.lib.role_credit_parts(&self.credited_tracks(selected, index)?, &genres).map_err(|error| error.to_string())?.into_iter()
                .map(|row| Self::part_from_composition(row.work_key, row.work_title, row.composers, row.part, &local))
                .collect()
        } else {
            let work_id = chilpa_library::store::compositions::canonical_work_key(&selected.work);
            let resolved = resolve_source_works(index, &classical);
            // A recording is opened by its own key, whichever copy that names.
            let every_copy = !selected.recording.is_empty();
            let copies = if every_copy { WorkCopies::default() } else { self.copies_using(index, &selected.excluded_sources)? };
            let mut list: Vec<Part> = self.lib
                .composition_parts_filtered(WorkScope { excluded: &selected.excluded_sources, every_copy }, &work_id, &genres, &selected.conductor, &selected.ensemble)
                .map_err(|error| error.to_string())?
                .into_iter()
                .map(|row| Self::part_from_composition(String::new(), String::new(), Vec::new(), row, &local))
                .collect();
            if selected.conductor.is_empty() && selected.ensemble.is_empty() {
                for (idx, item) in index.items.iter().enumerate().filter(|(idx, item)| {
                    item.track != 0 && !copies.hides(item.album) && !left_out(item, &selected.excluded_sources) && resolved.get(idx).is_some_and(|(work, _)| key_of(item, work) == work_id)
                }) {
                    let section_ordinal = resolved.get(&idx).and_then(|(_, ord)| *ord).map(i64::from);
                    list.push(Part {
                        id: item.track, album: item.album,
                        name: if item.album_title.is_empty() { item.title.clone() } else { item.album_title.clone() },
                        artist: item.artists.first().cloned().unwrap_or_default(), album_artist: item.album_artist.clone(),
                        track_artists: item.artists.clone(), track_title: item.title.clone(),
                        disc: item.disc.unwrap_or(0), number: item.number.unwrap_or(0),
                        duration: item.duration_ms, source: format!("source:{}", item.plugin),
                        source_name: source_label(&labels, &item.plugin).to_owned(), year: item.year,
                        recording_key: String::new(), work_key: String::new(), work_title: String::new(),
                        composers: Vec::new(), section_title: None, section_ordinal,
                        movement_number: None, movement_total: None, part_title: None,
                        conductors: Vec::new(), ensembles: Vec::new(), soloists: Vec::new(),
                    });
                }
            }
            list
        };
        assign_recording_runs(&mut parts);
        // A key saved by an older version ends in the artist's name: it names the album alone.
        let old_key = serde_json::from_str::<Vec<Value>>(&selected.recording).ok()
            .filter(|key| key.len() == 3 && key[2].is_string() && key[0].is_string() && key[1].is_i64());
        parts.retain(|part| match &old_key {
            Some(key) => key[0].as_str() == Some(part.source.as_str()) && key[1].as_i64() == Some(if part.album != 0 { part.album } else { -part.id }),
            None => selected.recording.is_empty() || part.recording() == selected.recording,
        });
        parts.sort_by(|a, b| chilpa_collate::natural(&a.name, &b.name).then_with(|| (a.album, a.disc, a.number, a.id).cmp(&(b.album, b.disc, b.number, b.id))));
        Ok(parts)
    }

    pub(super) fn work_snapshot(&self, selected: &Selection) -> Snapshot {
        snapshot(self.work_parts(selected).unwrap_or_default())
    }

    /// Recording parts for `DiscoveryTracks`, emitting level-2 section headers
    /// (`depth: 1`) with section duration when parts carry `section_title`.
    pub(super) fn work_found_tracks(&self, selected: &Selection) -> crate::FoundTracks {
        let parts = self.work_parts(selected).unwrap_or_default();
        let has_sections = parts.iter().any(|part| part.section_title.as_deref().is_some_and(|s| !s.trim().is_empty()));
        if !has_sections {
            return crate::FoundTracks { snapshot: snapshot(parts), ..Default::default() };
        }
        let ids: Vec<i64> = parts.iter().map(|p| p.id).collect();
        let (local_ids, remote_ids): (Vec<_>, _) = ids.iter().copied().partition(|id| *id > 0);
        let mut rows: HashMap<i64, crate::TrackRow> = self.lib.tracks_by_ids(&local_ids).unwrap_or_default()
            .into_iter().map(crate::browse::row_of).map(|row| (row.id, row)).collect();
        if let Some(catalog) = &self.catalog {
            rows.extend(catalog.tracks_by_ids(&remote_ids).into_iter()
                .map(|(track, art)| (track.id, crate::source_catalog::view::row_of(&track, art))));
        }
        let mut entries = Vec::with_capacity(parts.len() + 4);
        let mut previous_section: Option<&str> = None;
        for (idx, part) in parts.iter().enumerate() {
            let section = part.section_title.as_deref().map(str::trim).unwrap_or("");
            if !section.is_empty() && previous_section != Some(section) {
                let section_ms: u64 = parts[idx..]
                    .iter()
                    .take_while(|next| next.section_title.as_deref().map(str::trim).unwrap_or("") == section)
                    .map(|next| next.duration)
                    .sum();
                entries.push(crate::TrackEntry::Header(crate::GroupHeader {
                    label: section.to_string(),
                    meta: if section_ms > 0 { crate::format::clock(section_ms) } else { String::new() },
                    work: true,
                    depth: 1,
                    ..Default::default()
                }));
                previous_section = Some(section);
            } else if section.is_empty() {
                previous_section = None;
            }
            if let Some(row) = rows.get(&part.id).cloned() {
                entries.push(crate::TrackEntry::Track(row));
            }
        }
        crate::FoundTracks {
            snapshot: snapshot(parts),
            entries: Some(entries),
            ..Default::default()
        }
    }

    pub(super) fn recordings_page_ordered(&self, selected: &Selection, text: &str, page: usize, descending: bool, index: &SourceIndex) -> Value {
        let parts = match self.work_parts_using(selected, index) {
            Ok(parts) => parts,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let (rows, total) = recordings_ordered(parts, text, page, descending, &selected.composers);
        let artwork = self.composition_artwork(rows.iter().map(|(_, row)| row.first.id));
        let copies = match self.copies_using(index, &selected.excluded_sources) {
            Ok(copies) => copies,
            Err(error) => return json!({"error":error,"items":[],"total":0}),
        };
        let (sources, local) = (self.discovery_sources_using(index), chilpa_i18n::t("Local"));
        let badges = badges(&sources);
        let items: Vec<_> = rows.into_iter().map(|(key, row)| {
            let first = row.first;
            let composers = if first.composers.is_empty() { &selected.composers } else { &first.composers };
            let mut structured = Vec::new();
            push_unique(&mut structured, &row.conductors);
            push_unique(&mut structured, &row.ensembles);
            push_unique(&mut structured, &row.soloists);
            let performers = if !structured.is_empty() {
                structured
            } else {
                recording_performers(&first.album_artist, &row.track_artists, composers)
            };
            let display_artist = if !row.conductors.is_empty() || !row.ensembles.is_empty() || !row.soloists.is_empty() {
                performers.join(" \u{00b7} ")
            } else {
                performers.join(", ")
            };
            let mut entry = json!({
                "kind": "recording",
                "recording": key,
                "name": first.name,
                "artist": display_artist,
                "performers": performers,
                "conductors": row.conductors,
                "ensembles": row.ensembles,
                "soloists": row.soloists,
                "section_title": first.section_title,
                "movement_number": first.movement_number,
                "movement_total": first.movement_total,
                "sections": row.sections,
                "album": first.album,
                "sources": drawn(row.sources.iter().map(|name| if *name == local { "" } else { name.as_str() })
                    .chain(copies.also(first.album).iter().map(String::as_str)), &badges),
                "source": row.sources.into_iter().collect::<Vec<_>>().join(", "),
                "year": first.year,
                "tracks": row.tracks,
                "duration": row.duration,
                "artwork": artwork.get(&first.id),
            });
            if !first.work_key.is_empty() {
                entry["work"] = json!(first.work_key);
                entry["workTitle"] = json!(first.work_title);
                entry["composers"] = json!(first.composers);
            }
            entry
        }).collect();
        // A person's recordings are those they are credited on, in any source.
        let choices = if performers::is_person(&selected.kind) && selected.work.is_empty() { Vec::new() } else { sources };
        json!({"total":total,"items":items,"filters":{"sources":choices}})
    }
}

struct Part {
    id:i64, album:i64, name:String, artist:String, album_artist:String, track_artists:Vec<String>, track_title:String,
    disc:i64, number:i64, duration:u64, source:String, source_name:String, year:Option<i32>, recording_key:String,
    work_key: String, work_title: String, composers: Vec<String>,
    section_title: Option<String>, section_ordinal: Option<i64>,
    movement_number: Option<i64>, movement_total: Option<i64>, part_title: Option<String>,
    conductors: Vec<String>, ensembles: Vec<String>, soloists: Vec<String>,
}
impl Part {
    fn recording(&self) -> &str { &self.recording_key }
}

fn assign_recording_runs(parts: &mut [Part]) {
    parts.sort_by(|a, b| {
        let (aa, ba) = (if a.album != 0 { a.album } else { -a.id }, if b.album != 0 { b.album } else { -b.id });
        a.work_key.cmp(&b.work_key)
            .then(a.source.cmp(&b.source))
            .then(aa.cmp(&ba))
            .then(a.disc.cmp(&b.disc))
            .then(a.number.cmp(&b.number))
            .then(a.id.cmp(&b.id))
    });
    let mut idx = 0;
    while idx < parts.len() {
        let (work_key, source, album) = (parts[idx].work_key.clone(), parts[idx].source.clone(), parts[idx].album);
        if album == 0 {
            let id = parts[idx].id;
            parts[idx].recording_key = json!([source, -id, 0]).to_string();
            idx += 1;
            continue;
        }
        let (mut run, mut max_ordinal) = (0usize, 0u32);
        while idx < parts.len() && parts[idx].work_key == work_key && parts[idx].source == source && parts[idx].album == album {
            let ord = parts[idx].section_ordinal
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n > 0)
                .or_else(|| parts[idx].movement_number
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n > 0))
                .or_else(|| chilpa_library::work_titles::top_level_part_ordinal(&parts[idx].track_title));
            if let Some(ord) = ord {
                if ord == 1 && max_ordinal > 1 { run += 1; max_ordinal = 1; } else { max_ordinal = max_ordinal.max(ord); }
            }
            parts[idx].recording_key = json!([source, album, run]).to_string();
            idx += 1;
        }
    }
}

fn recording_performers(album_artist: &str, track_artists: &[String], composers: &[String]) -> Vec<String> {
    let is_composer = |name: &str| composers.iter().any(|c| c.trim().eq_ignore_ascii_case(name));
    let mut list = Vec::new();
    let mut seen = HashSet::new();
    for candidate in std::iter::once(album_artist).chain(track_artists.iter().map(String::as_str)) {
        let trimmed = candidate.trim();
        if !trimmed.is_empty() && !is_composer(trimmed) && seen.insert(trimmed.to_lowercase()) {
            list.push(trimmed.to_string());
        }
    }
    if list.is_empty() {
        return std::iter::once(album_artist).chain(track_artists.iter().map(String::as_str))
            .map(str::trim).find(|name| !name.is_empty()).map(str::to_string).into_iter().collect();
    }
    list
}

fn format_recording_performers(album_artist: &str, track_artists: &[String], composers: &[String]) -> String {
    recording_performers(album_artist, track_artists, composers).join(", ")
}

fn snapshot(parts: Vec<Part>) -> Snapshot {
    let mut seen = HashSet::new();
    let album_ids: Vec<_> = parts.iter().map(|part| part.album).filter(|id| *id != 0 && seen.insert(*id)).collect();
    Snapshot { totals: Totals { albums:album_ids.len(), tracks:parts.len(), duration_ms:parts.iter().map(|part| part.duration).sum() },
        ids:parts.into_iter().map(|part| part.id).collect(), album_ids }
}

struct Recording {
    first: Part,
    track_artists: Vec<String>,
    conductors: Vec<String>,
    ensembles: Vec<String>,
    soloists: Vec<String>,
    sections: Vec<String>,
    sources: BTreeSet<String>,
    tracks: usize,
    duration: u64,
}

fn recordings_ordered(parts: Vec<Part>, text: &str, page: usize, descending: bool, composers: &[String]) -> (Vec<(String, Recording)>, usize) {
    use std::collections::btree_map::Entry;
    let mut found = BTreeMap::<(String, String), Recording>::new();
    for mut part in parts {
        let source = std::mem::take(&mut part.source_name);
        let artists = std::mem::take(&mut part.track_artists);
        let conductors = std::mem::take(&mut part.conductors);
        let ensembles = std::mem::take(&mut part.ensembles);
        let soloists = std::mem::take(&mut part.soloists);
        let section = part.section_title.clone();
        let group_key = (part.work_key.clone(), part.recording().to_string());
        match found.entry(group_key) {
            Entry::Occupied(mut entry) => {
                let row = entry.get_mut();
                row.tracks += 1;
                row.duration += part.duration;
                row.sources.insert(source);
                row.track_artists.extend(artists);
                push_unique(&mut row.conductors, &conductors);
                push_unique(&mut row.ensembles, &ensembles);
                push_unique(&mut row.soloists, &soloists);
                if let Some(sec) = section.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    if !row.sections.iter().any(|seen| seen.eq_ignore_ascii_case(sec)) {
                        row.sections.push(sec.to_string());
                    }
                }
            }
            Entry::Vacant(entry) => {
                let mut sections = Vec::new();
                if let Some(sec) = section.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
                    sections.push(sec.to_string());
                }
                entry.insert(Recording {
                    duration: part.duration, first: part, track_artists: artists,
                    conductors, ensembles, soloists, sections,
                    sources: BTreeSet::from([source]), tracks: 1,
                });
            }
        }
    }
    let mut rows: Vec<_> = found.into_iter().filter(|(_, row)| {
        if text.is_empty() { return true; }
        let first = &row.first;
        let year = first.year.map(|year| year.to_string()).unwrap_or_default();
        let row_composers = if first.composers.is_empty() { composers } else { &first.composers };
        let performers = format_recording_performers(&first.album_artist, &row.track_artists, row_composers);
        let structured = format!("{} {} {}", row.conductors.join(" "), row.ensembles.join(" "), row.soloists.join(" "));
        fold(&format!("{} {} {} {} {} {} {year}", first.name, first.work_title, first.artist, performers, structured, row.sections.join(" "))).contains(text)
            || row.sources.iter().any(|source| fold(source).contains(text))
    }).map(|((_, recording_key), row)| (recording_key, row)).collect();
    // The BTreeMap already uses the recording identity to break title ties.
    rows.sort_by(|(_, a), (_, b)| chilpa_collate::natural(&a.first.name, &b.first.name).then_with(|| chilpa_collate::natural(&a.first.work_title, &b.first.work_title)));
    if descending { rows.reverse(); }
    let total = rows.len();
    (rows.into_iter().skip(page.saturating_mul(PAGE)).take(PAGE).collect(), total)
}

#[cfg(test)]
mod tests;
