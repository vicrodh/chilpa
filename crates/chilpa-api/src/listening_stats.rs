//! The listening screens' documents: `chilpa_listening` reads them from the
//! library, and the catalog says what the sources know of their listens.

use std::path::Path;

use chilpa_i18n as i18n;
use chilpa_listening::{export, mosaic, ranking, recap, report, SourceRecord, SourceTrack, Sources};

use crate::source_opener::{entry_of, PROVIDER};

impl Sources for crate::source_catalog::Catalog {
    fn record(&self, provider: &str, plugin: &str, reference: &str) -> Option<SourceRecord> {
        if provider != PROVIDER { return None; }
        let card = self.card_by_identity(plugin, reference)?;
        Some(SourceRecord { id: card.id, title: card.title, artist: card.artist, art: card.art })
    }

    fn track(&self, provider: &str, plugin: &str, reference: &str) -> Option<SourceTrack> {
        if provider != PROVIDER { return None; }
        let path = entry_of(plugin, reference);
        let track = self.track_by_path(&path).map(|(track, art)| SourceTrack { artist: track.artist, art });
        if track.as_ref().is_none_or(|track| track.art.is_empty()) { self.want_art_of(&path); }
        track
    }
}

impl crate::Chilpa {
    /// The report of the period of `kind` that holds `anchor`, with weeks
    /// starting on `first_day` as Qt counts it, Monday 1 to Sunday 7.
    pub fn stats_report_json(&mut self, kind: &str, anchor: &str, first_day: i64) -> String {
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| "{}".into(), |lib| report::period(lib, &*catalog, kind, anchor, first_day))
    }

    /// The history a page at a time, newest first.
    pub fn listening_history_json(&mut self, page: i64, per_page: i64, search: &str, from: &str, to: &str, with_skipped: bool) -> String {
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| "{}".into(), |lib| report::history(lib, &*catalog, page, per_page, search, from, to, with_skipped))
    }

    /// One page of the ranking of `kind`, "artists", "albums" or "genres".
    pub fn listening_ranking_json(&mut self, kind: &str, from: &str, to: &str, page: i64, per_page: i64) -> String {
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| "{}".into(), |lib| ranking::page(lib, &*catalog, kind, from, to, page, per_page))
    }

    /// The mosaic of the year that holds `anchor`, `back` years before it.
    pub fn stats_mosaic_json(&mut self, anchor: &str, back: i64, first_day: i64) -> String {
        self.library().map_or_else(|| "{}".into(), |lib| mosaic::year(lib, anchor, back, first_day))
    }

    /// The recap of a month (`month` 1 to 12) or of a whole year (0).
    pub fn recap_json(&mut self, year: i64, month: i64) -> String {
        let catalog = self.catalog.clone();
        self.library().map_or_else(|| "{}".into(), |lib| recap::card(lib, &*catalog, year, month))
    }

    /// Writes every listen to `to` and says how many went; on failure the
    /// window's error says why.
    pub fn export_listening_history(&mut self, to: &Path) -> Option<String> {
        let Some(count) = self.library().and_then(|lib| export::history(lib, to)) else {
            self.now.error = i18n::t("The listening history could not be saved");
            return None;
        };
        Some(i18n::tf("{} listen saved", "{} listens saved", count as i64, &[&count.to_string()]))
    }

    /// Where the stats screen leaves its picture before asking where it
    /// goes.
    pub fn stats_picture_path(&self) -> std::path::PathBuf {
        chilpa_dirs::cache().join("listening-stats.png")
    }
}
