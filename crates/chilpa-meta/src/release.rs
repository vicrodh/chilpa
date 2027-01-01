//! What every provider is turned into.
//!
//! What a provider does not say is an empty text or a zero, never a
//! missing field: this is what crosses to the window.

#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    MusicBrainz,
    Discogs,
}

impl Provider {
    pub fn name(self) -> &'static str {
        match self {
            Provider::MusicBrainz => "musicbrainz",
            Provider::Discogs => "discogs",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "musicbrainz" => Some(Provider::MusicBrainz),
            "discogs" => Some(Provider::Discogs),
            _ => None,
        }
    }
}

/// One name of a credit, with what joins it to the next.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct Credit {
    pub name: String,
    /// " feat. ", " & ", or nothing after the last.
    pub join: String,
    /// The provider's own id for the artist.
    pub id: String,
}

/// A row of a search.
#[derive(Clone, PartialEq, Eq, Debug, serde::Serialize)]
pub struct Hit {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub artist: String,
    pub date: String,
    pub tracks: u16,
    pub country: String,
    pub label: String,
    pub catalog_number: String,
    pub format: String,
    /// 0 to 100; zero when the provider gives none.
    pub score: u8,
    /// MusicBrainz only.
    pub release_group_id: String,
    /// The release's discs a score speaks of, when it speaks of some only.
    pub discs: Vec<u16>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, serde::Serialize)]
pub struct ReleaseTrack {
    pub disc: u16,
    pub number: u16,
    pub title: String,
    pub duration_ms: u32,
    /// Empty when the provider credits nobody on this track in particular.
    pub credits: Vec<Credit>,
    pub recording_id: String,
    pub track_id: String,
    pub work: String,
    pub section: String,
    pub movement: String,
    pub movement_number: u16,
    pub movement_total: u16,
    pub work_type: String,
    pub opus: String,
    pub work_id: String,
    pub recording_work_id: String,
    pub composers: Vec<String>,
    pub composer_sort: Vec<String>,
    pub composer_ids: Vec<String>,
    pub lyricists: Vec<String>,
    pub arrangers: Vec<String>,
    pub conductors: Vec<String>,
    pub orchestras: Vec<String>,
    pub ensembles: Vec<String>,
    pub choirs: Vec<String>,
    pub performers: Vec<String>,
}

#[derive(Clone, Default, PartialEq, Eq, Debug, serde::Serialize)]
pub struct Release {
    pub provider: Provider,
    pub id: String,
    pub title: String,
    pub credits: Vec<Credit>,
    /// As the provider gives it: a year, or a whole date.
    pub date: String,
    pub genres: Vec<String>,
    pub label: String,
    pub catalog_number: String,
    /// One catalogue number per medium when a numbered run supports that mapping.
    pub catalog_numbers: Vec<String>,
    pub country: String,
    pub barcode: String,
    pub discs: u16,
    /// The names printed on the media, in disc order when available.
    pub media_titles: Vec<String>,
    /// How many tracks each medium has, in disc order, a pregap counted:
    /// the disc's track total a tagger writes. Empty when not given.
    pub media_lengths: Vec<u16>,
    /// The discs with a pregap, a hidden track before their first, by
    /// number. Empty when nothing says.
    pub pregap_discs: Vec<u16>,
    pub release_group_id: String,
    /// Its page, for somebody to open.
    pub url: String,
    pub album_composers: Vec<String>,
    pub tracks: Vec<ReleaseTrack>,
}

impl Default for Provider {
    fn default() -> Self {
        Provider::MusicBrainz
    }
}

impl Release {
    /// Takes the works and the credits `whole` says of the same release,
    /// track by track, and leaves everything else as it is. What `whole`
    /// does not say is not taken away.
    pub fn take_works(&mut self, whole: &Release) {
        fn text(mine: &mut String, theirs: &str) { if !theirs.is_empty() { *mine = theirs.to_string(); } }
        fn list(mine: &mut Vec<String>, theirs: &[String]) { if !theirs.is_empty() { *mine = theirs.to_vec(); } }
        fn number(mine: &mut u16, theirs: u16) { if theirs > 0 { *mine = theirs; } }
        list(&mut self.album_composers, &whole.album_composers);
        for track in &mut self.tracks {
            let same = |of: &dyn Fn(&ReleaseTrack) -> bool| whole.tracks.iter().find(|other| of(other));
            let found = if !track.track_id.is_empty() {
                same(&|other| other.track_id.eq_ignore_ascii_case(&track.track_id))
            } else {
                None
            }
            // A recording can be on the release twice: its place decides.
            .or_else(|| same(&|other| other.disc == track.disc && other.number == track.number
                && (track.recording_id.is_empty() || other.recording_id.eq_ignore_ascii_case(&track.recording_id))));
            let Some(other) = found else { continue };
            text(&mut track.work, &other.work);
            text(&mut track.section, &other.section);
            text(&mut track.movement, &other.movement);
            number(&mut track.movement_number, other.movement_number);
            number(&mut track.movement_total, other.movement_total);
            text(&mut track.work_type, &other.work_type);
            text(&mut track.opus, &other.opus);
            text(&mut track.work_id, &other.work_id);
            text(&mut track.recording_work_id, &other.recording_work_id);
            list(&mut track.composers, &other.composers);
            list(&mut track.composer_sort, &other.composer_sort);
            list(&mut track.composer_ids, &other.composer_ids);
            list(&mut track.lyricists, &other.lyricists);
            list(&mut track.arrangers, &other.arrangers);
            list(&mut track.conductors, &other.conductors);
            list(&mut track.orchestras, &other.orchestras);
            list(&mut track.ensembles, &other.ensembles);
            list(&mut track.choirs, &other.choirs);
            list(&mut track.performers, &other.performers);
        }
    }
}

/// Computes `album_composers` from a release's tracks: excludes placeholder
/// names (`[anonymous]`, `[traditional]`, `[unknown]`, `Non-applicable`,
/// `Not Applicable`, `N/A`, `Various Composers`, etc.); if composers appearing
/// on more than one track cover at least half of all tracks (`covered * 2 >= total`),
/// keeps only those, otherwise keeps all.
pub fn rollup_album_composers(tracks: &[ReleaseTrack]) -> Vec<String> {
    use std::collections::{HashMap, HashSet};
    let excluded = |name: &str| {
        let mut trimmed = name.trim();
        if let Some(inner) = trimmed.strip_prefix('[').and_then(|rest| rest.strip_suffix(']')) {
            trimmed = inner.trim();
        }
        let normalized = trimmed.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
        let plain = normalized.trim_matches(|c: char| !c.is_alphanumeric());
        matches!(
            normalized.as_str(),
            "unknown"
                | "unknown composer"
                | "unknown artist"
                | "non-applicable"
                | "non applicable"
                | "not-applicable"
                | "not applicable"
                | "n/a"
                | "n.a."
                | "various composers"
                | "various artists"
                | "various"
        ) || matches!(plain, "anonymous" | "anonyme" | "anonymus" | "anonym" | "traditional" | "trad")
    };
    let mut by_key: HashMap<String, (String, HashSet<usize>)> = HashMap::new();
    let mut all_tracks: HashSet<usize> = HashSet::new();
    for (index, track) in tracks.iter().enumerate() {
        for raw in &track.composers {
            let name = raw.trim();
            if name.is_empty() || excluded(name) {
                continue;
            }
            all_tracks.insert(index);
            let key = name.to_lowercase();
            by_key.entry(key).or_insert_with(|| (name.to_string(), HashSet::new())).1.insert(index);
        }
    }
    let total = all_tracks.len();
    let multi_tracks: HashSet<usize> = by_key
        .values()
        .filter(|(_, seen)| seen.len() > 1)
        .flat_map(|(_, seen)| seen.iter().copied())
        .collect();
    let multi_only = !multi_tracks.is_empty() && multi_tracks.len() * 2 >= total;
    let mut chosen: Vec<(String, usize)> = by_key
        .into_values()
        .filter(|(_, seen)| !multi_only || seen.len() > 1)
        .map(|(name, seen)| (name, seen.len()))
        .collect();
    chosen.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    chosen.into_iter().map(|(name, _)| name).collect()
}

/// A credit on one line: names and joins, one after another.
pub fn display(credits: &[Credit]) -> String {
    let mut out = String::new();
    for credit in credits {
        out.push_str(&credit.name);
        out.push_str(&credit.join);
    }
    out.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_credit_reads_as_it_is_written_on_the_sleeve() {
        let credits = [
            Credit { name: "Alpha".into(), join: " feat. ".into(), id: "a".into() },
            Credit { name: "Beta".into(), join: String::new(), id: "b".into() },
        ];
        assert_eq!(display(&credits), "Alpha feat. Beta");
        assert_eq!(display(&[]), "");
    }

    #[test]
    fn a_release_takes_its_works_from_a_fuller_reading_of_itself() {
        let track = |disc, number, recording: &str| ReleaseTrack { disc, number, title: format!("{disc}.{number}"), recording_id: recording.into(), ..ReleaseTrack::default() };
        // The same recording is on it twice.
        let mut shown = Release { title: "As shown".into(), tracks: vec![track(1, 1, "r1"), track(2, 1, "R1"), track(1, 2, "other")], ..Release::default() };
        shown.tracks[0].composers = vec!["Kept".into()];
        let mut whole = Release { title: "Another".into(), album_composers: vec!["Alpha".into()], tracks: vec![track(1, 1, "r1"), track(2, 1, "r1"), track(1, 2, "r2")], ..Release::default() };
        whole.tracks[1].work = "Suite".into();
        whole.tracks[1].movement_number = 3;
        whole.tracks[1].conductors = vec!["Beta".into()];
        whole.tracks[2].work = "Of another recording".into();
        shown.take_works(&whole);
        assert_eq!((shown.title.as_str(), shown.album_composers.as_slice()), ("As shown", ["Alpha".to_string()].as_slice()));
        assert_eq!(shown.tracks[0].composers, ["Kept"], "nothing said takes nothing away");
        assert_eq!((shown.tracks[1].work.as_str(), shown.tracks[1].movement_number, shown.tracks[1].conductors.as_slice()), ("Suite", 3, ["Beta".to_string()].as_slice()));
        assert_eq!((shown.tracks[0].work.as_str(), shown.tracks[2].work.as_str()), ("", ""));
    }

    #[test]
    fn a_provider_goes_by_its_name() {
        assert_eq!(Provider::from_name("discogs"), Some(Provider::Discogs));
        assert_eq!(Provider::from_name("Discogs"), None);
        assert_eq!(Provider::MusicBrainz.name(), "musicbrainz");
        assert_eq!(serde_json::to_string(&Provider::MusicBrainz).unwrap(), r#""musicbrainz""#);
    }

    #[test]
    fn rollup_excludes_non_applicable_and_various_placeholder_composers() {
        let track = |composers: &[&str]| ReleaseTrack {
            composers: composers.iter().map(|name| (*name).to_string()).collect(),
            ..ReleaseTrack::default()
        };
        let rolled = rollup_album_composers(&[
            track(&["Non-applicable"]),
            track(&["Not Applicable"]),
            track(&["[n/a]"]),
            track(&["Various Composers"]),
            track(&["Gustav Mahler"]),
        ]);
        assert_eq!(rolled, ["Gustav Mahler"]);
    }
}
