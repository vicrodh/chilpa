//! Volume normalization's own settings, QBZ's (`settings_qt.rs`,
//! `NORMALIZATION_TARGETS`): the loudness every track is aligned to and the
//! clipping guard. They live here and reach the player through the facade,
//! so the bridge learns no key (frontend ADR-0015). The switch itself is
//! `playback.normalize`, in the queue.

use crate::Chilpa;

pub const TARGET: &str = "playback.normalizeTarget";
pub const PREVENT_CLIPPING: &str = "playback.preventClipping";
/// Which loudness a track starts at: what Chilpa measured, or what the
/// music says about itself (#55, #62).
pub const SOURCE: &str = "playback.normalizeFrom";

/// Where a track's loudness comes from, value and label. "auto" is the
/// album's figure for an album played in order, the track's otherwise.
pub const SOURCE_CHOICES: [(&str, &str); 4] = [
    ("measured", chilpa_i18n::mark("Measured by Chilpa")),
    ("track", chilpa_i18n::mark("Track gain from the music")),
    ("album", chilpa_i18n::mark("Album gain from the music")),
    ("auto", chilpa_i18n::mark("Auto (default)")),
];
const DEFAULT_SOURCE: &str = "auto";

/// The targets offered, value and label, loudest first: QBZ's five and the
/// 2 dB steps between -12 and -26 LUFS. A label names a use, never a
/// service (ADR-004).
pub const TARGET_CHOICES: [(&str, &str); 10] = [
    ("-11", chilpa_i18n::mark("-11 LUFS · Loud")),
    ("-12", chilpa_i18n::mark("-12 LUFS")),
    ("-14", chilpa_i18n::mark("-14 LUFS · Streaming (default)")),
    ("-16", chilpa_i18n::mark("-16 LUFS")),
    ("-18", chilpa_i18n::mark("-18 LUFS · ReplayGain")),
    ("-20", chilpa_i18n::mark("-20 LUFS")),
    ("-22", chilpa_i18n::mark("-22 LUFS")),
    ("-23", chilpa_i18n::mark("-23 LUFS · Broadcast (EBU R128)")),
    ("-24", chilpa_i18n::mark("-24 LUFS")),
    ("-26", chilpa_i18n::mark("-26 LUFS · Very quiet")),
];

impl Chilpa {
    /// The loudness tracks are aligned to, in LUFS.
    pub fn normalize_target(&self) -> f32 {
        self.preference(TARGET)
            .filter(|value| TARGET_CHOICES.iter().any(|(choice, _)| choice == value))
            .and_then(|value| value.parse().ok())
            .unwrap_or(chilpa_core::loudness::DEFAULT_TARGET)
    }

    /// Whether a boost stops where the loudest peak would pass full scale.
    pub fn prevent_clipping(&self) -> bool {
        self.preference(PREVENT_CLIPPING).as_deref() != Some("false")
    }

    /// Where a track's loudness comes from, as chosen.
    fn normalize_source(&self) -> String {
        self.preference(SOURCE)
            .filter(|value| SOURCE_CHOICES.iter().any(|(choice, _)| choice == value))
            .unwrap_or_else(|| DEFAULT_SOURCE.to_string())
    }

    /// The figure the next track to start takes. Automatic, an album played
    /// in order keeps its tracks' levels against each other; a playlist, a
    /// search, shuffle or the mix brings each track to the target on its
    /// own. The player reads it as each track starts, and it moves on by
    /// itself to the one after the one playing: that is the one asked for,
    /// found the way the player walks the queue, past removed rows.
    pub fn normalize_prefer(&self) -> chilpa_core::loudness::Prefer {
        let at = self.now.index;
        let upcoming = if self.repeat == crate::Repeat::One {
            at
        } else {
            let removed = self.removed_for_player();
            let gone = |index: usize| removed.get(index).copied().unwrap_or(false);
            super::unavailable::walk(&self.full_queue_order(), at, false, self.repeat == crate::Repeat::All, None, gone, |_| false).target.unwrap_or(at)
        };
        self.normalize_prefer_at(upcoming)
    }

    /// The figure the track at `index` of the queue starts at.
    pub(crate) fn normalize_prefer_at(&self, index: usize) -> chilpa_core::loudness::Prefer {
        let screen = self.queue_origins.get(index).and_then(Option::as_ref).map(|origin| origin.screen.as_str());
        prefer(&self.normalize_source(), self.shuffle || self.mix, screen)
    }

    /// Hands the player what it reads as each track starts.
    pub(crate) fn apply_normalization(&self) {
        if let Some(player) = &self.player {
            player.set_normalization(self.normalize_target(), self.prevent_clipping(), self.normalize_prefer());
        }
    }

    /// The targets as the playback options offer them under the switch: the
    /// values, their labels and the one chosen, the same Settings keeps.
    pub fn normalize_targets(&self) -> serde_json::Value {
        serde_json::json!({
            "value": format!("{}", self.normalize_target()),
            "values": TARGET_CHOICES.iter().map(|(value, _)| *value).collect::<Vec<_>>(),
            "options": TARGET_CHOICES.iter().map(|(_, label)| chilpa_i18n::t(label)).collect::<Vec<_>>(),
        })
    }

    /// The target chosen from the playback options; one not offered is refused.
    pub fn choose_normalize_target(&mut self, value: &str) -> bool {
        TARGET_CHOICES.iter().any(|(choice, _)| *choice == value) && self.normalization_setting(TARGET, value)
    }

    pub(crate) fn normalization_setting(&mut self, key: &str, value: &str) -> bool {
        let valid = match key {
            TARGET => TARGET_CHOICES.iter().any(|(choice, _)| *choice == value),
            SOURCE => SOURCE_CHOICES.iter().any(|(choice, _)| *choice == value),
            PREVENT_CLIPPING => matches!(value, "true" | "false"),
            _ => return false,
        };
        if valid {
            self.remember_preference(key, value);
            self.apply_playback_options(false);
        }
        true
    }

    /// Its rows, shown only while normalization is on, as in QBZ.
    pub(crate) fn normalization_row(&self, row: &mut crate::SettingsRow) -> bool {
        if row.key != TARGET && row.key != PREVENT_CLIPPING && row.key != SOURCE {
            return false;
        }
        if !self.normalize() {
            row.control = String::new();
            return true;
        }
        if row.key == TARGET {
            for (value, label) in TARGET_CHOICES {
                row.values.push(value.to_string());
                row.options.push(chilpa_i18n::t(label));
            }
            row.value = format!("{}", self.normalize_target());
        } else if row.key == SOURCE {
            for (value, label) in SOURCE_CHOICES {
                row.values.push(value.to_string());
                row.options.push(chilpa_i18n::t(label));
            }
            row.value = self.normalize_source();
        } else {
            row.value = self.prevent_clipping().to_string();
        }
        true
    }
}

/// Which figure a track starts at, for the choice made in Settings, whether
/// shuffle is on and the screen the playing track was started from.
fn prefer(source: &str, shuffle: bool, screen: Option<&str>) -> chilpa_core::loudness::Prefer {
    use chilpa_core::loudness::Prefer;
    match source {
        "measured" => Prefer::Measured,
        "track" => Prefer::Track,
        "album" => Prefer::Album,
        _ if !shuffle && screen == Some("album") => Prefer::Album,
        _ => Prefer::Track,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_core::loudness::Prefer;

    #[test]
    fn automatic_keeps_an_album_in_order_at_its_own_levels_and_brings_the_rest_to_the_target() {
        assert_eq!(prefer("auto", false, Some("album")), Prefer::Album);
        assert_eq!(prefer("auto", true, Some("album")), Prefer::Track, "shuffled, the album's levels mean nothing");
        assert_eq!(prefer("auto", false, Some("playlist")), Prefer::Track);
        assert_eq!(prefer("auto", false, None), Prefer::Track);
        assert_eq!(prefer("album", true, Some("search")), Prefer::Album, "a fixed choice is kept");
        assert_eq!(prefer("track", false, Some("album")), Prefer::Track);
        assert_eq!(prefer("measured", false, Some("album")), Prefer::Measured);
        assert!(SOURCE_CHOICES.iter().any(|(value, _)| *value == DEFAULT_SOURCE));
    }

    #[test]
    fn automatic_asks_for_the_track_that_starts_next_not_the_one_that_played() {
        use crate::queue_origin::QueueOrigin;
        let mut app = Chilpa::new();
        // The tests of a process share a profile: the session an earlier one
        // left there is restored, with an order and rows of its own.
        app.listen = Default::default();
        app.removed = Vec::new();
        (app.shuffle, app.mix, app.repeat) = (false, false, crate::Repeat::Off);
        let from = |screen: &str| Some(QueueOrigin { screen: screen.into(), ..Default::default() });
        app.queue = vec!["a1".into(), "a2".into(), "p1".into()];
        app.queue_origins = vec![from("album"), from("album"), from("playlist")];
        // Left over from a longer playlist that played before the album.
        app.now.index = 15;
        assert_eq!(app.normalize_prefer_at(0), Prefer::Album, "a launch asks for the track it starts");
        app.now.index = 0;
        assert_eq!(app.normalize_prefer(), Prefer::Album, "the album's second track is next");
        app.now.index = 1;
        assert_eq!(app.normalize_prefer(), Prefer::Track, "next comes the playlist's");
        app.mix = true;
        app.now.index = 0;
        assert_eq!(app.normalize_prefer(), Prefer::Track, "the mix is not the album's order");
        app.mix = false;
        // The album's second track was removed: the playlist's is next.
        app.removed = vec![false, true, false];
        assert_eq!(app.normalize_prefer(), Prefer::Track, "a removed row is passed, as the player passes it");
        // "Play next" put the playlist's track right after the album's first.
        app.removed = vec![false; 3];
        let active = app.listen.active;
        app.listen.buffers.iter_mut().find(|b| b.id == active).expect("the active buffer").order = vec![0, 2, 1];
        assert_eq!(app.normalize_prefer(), Prefer::Track, "next in the walk, not in the list");
        app.now.index = 2;
        assert_eq!(app.normalize_prefer(), Prefer::Album, "and then the album goes on");
        app.listen.buffers.iter_mut().find(|b| b.id == active).expect("the active buffer").order.clear();
        // Repeat all, at the last track: the album's first comes round.
        app.repeat = crate::Repeat::All;
        app.now.index = 2;
        assert_eq!(app.normalize_prefer(), Prefer::Album);
    }

    #[test]
    fn the_playback_options_offer_and_keep_the_targets_settings_keeps() {
        let mut app = Chilpa::new();
        let offered = app.normalize_targets();
        assert_eq!(offered["values"].as_array().map(Vec::len), Some(TARGET_CHOICES.len()));
        assert_eq!(offered["options"].as_array().map(Vec::len), Some(TARGET_CHOICES.len()));
        assert!(app.choose_normalize_target("-18"));
        assert_eq!(app.normalize_target(), -18.0);
        assert_eq!(app.normalize_targets()["value"], "-18", "the choice reads back as one of the values");
        assert!(!app.choose_normalize_target("-99"), "a target not offered is refused");
        assert_eq!(app.normalize_target(), -18.0);
    }

    #[test]
    fn every_target_offered_is_one_the_player_knows() {
        for (value, _) in TARGET_CHOICES {
            let lufs: f32 = value.parse().unwrap();
            assert!(chilpa_core::loudness::TARGETS.contains(&lufs), "{value}");
            assert_eq!(format!("{lufs}"), value, "the row reads back what it offered");
        }
    }
}
