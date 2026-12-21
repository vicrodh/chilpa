//! Whether what a file holds says it is another track or another release
//! than the one a lookup offers for it.
//!
//! Every path of the tagger asks this before filling a file's empty fields,
//! with what the file would say once saved: its pending values, not only
//! what is on disk. Ids compare in any case. Positions and totals compare
//! the same way everywhere. An empty id and a zero say nothing.
//!
//! [`decide`] answers for a whole album: the batch and the editor ask it
//! the same question and write nothing it does not allow.

use std::collections::BTreeSet;

/// The record's fields a release fills, by the names the tags give them:
/// they reach every file of the record.
pub const RECORD: [&str; 12] = [
    "musicbrainz_release_id",
    "musicbrainz_release_group_id",
    "discogs_release_id",
    "musicbrainz_album_artist_ids",
    "album",
    "album_artist",
    "album_artists",
    "date",
    "label",
    "catalog_number",
    "genres",
    "album_composers",
];

/// What names the record a file holds and its place in it.
pub const IDENTITY: [&str; 9] = [
    "musicbrainz_release_id",
    "musicbrainz_release_group_id",
    "discogs_release_id",
    "musicbrainz_recording_id",
    "musicbrainz_track_id",
    "disc_number",
    "disc_total",
    "track_number",
    "track_total",
];

/// Two ids are one in any case and with spaces around them.
pub fn same_id(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// An id as it is compared: trimmed and in lower case.
pub fn id_key(id: &str) -> String {
    id.trim().to_ascii_lowercase()
}

/// Whether a field holds a value, filling empty fields only. Blank text,
/// an empty list and a zero say nothing here, as they say nothing in a
/// [`Claim`]. The batch and the editor both ask this.
pub fn holds(value: &serde_json::Value) -> bool {
    use serde_json::Value;
    match value {
        Value::Null => false,
        Value::String(text) => !text.trim().is_empty(),
        Value::Array(values) => values.iter().any(holds),
        Value::Number(number) => number.as_u64() != Some(0),
        Value::Bool(_) | Value::Object(_) => true,
    }
}

/// What a file says it is.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Claim {
    pub release: String,
    pub release_group: String,
    pub recording: String,
    pub track: String,
    pub disc: u32,
    pub disc_total: u32,
    pub number: u32,
    pub track_total: u32,
}

/// One track of an offered release.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Place {
    pub disc: u32,
    pub number: u32,
    pub recording: String,
    pub track: String,
}

/// A release a lookup offers, in the ids of the provider it came from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offer {
    pub release: String,
    pub release_group: String,
    /// What it declares, or its highest disc when that is more.
    pub discs: u32,
    pub tracks: Vec<Place>,
    /// How many tracks each disc says it has, in disc order, its pregap
    /// counted as a tagger counts it. Empty, or a zero, counts the tracks.
    pub lengths: Vec<u32>,
    /// The discs with a pregap, a hidden track before their first.
    pub pregap_discs: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing the file holds says otherwise.
    Agrees,
    /// The file is another track of the release, or a track of a disc or
    /// a set of another length.
    OtherTrack,
    /// The file names another release: its id, its group, or a track id
    /// none of the release's tracks has.
    OtherRelease,
}

impl Verdict {
    pub fn contradicts(self) -> bool {
        self != Self::Agrees
    }
}

fn differs(held: &str, offered: &str) -> bool {
    !held.trim().is_empty() && !offered.trim().is_empty() && !same_id(held, offered)
}

fn number_differs(held: u32, offered: u32) -> bool {
    held > 0 && offered > 0 && held != offered
}

impl Offer {
    pub fn new(release: &str, release_group: &str, discs: u32, tracks: Vec<Place>) -> Self {
        let highest = tracks.iter().map(|track| track.disc).max().unwrap_or(0);
        Self { release: release.into(), release_group: release_group.into(), discs: discs.max(highest), tracks, lengths: Vec::new(), pregap_discs: Vec::new() }
    }

    /// The same offer, with the discs that have a pregap.
    pub fn pregap_discs(mut self, discs: Vec<u32>) -> Self {
        self.pregap_discs = discs;
        self
    }

    /// The same offer, with what each disc says of its own length.
    pub fn lengths(mut self, lengths: Vec<u32>) -> Self {
        self.lengths = lengths;
        self
    }

    /// How many tracks its disc `disc` has.
    pub fn disc_length(&self, disc: u32) -> u32 {
        self.tracks.iter().filter(|track| track.disc == disc).count() as u32
    }

    /// Whether `number` is the place of `place` on its disc, or for a set
    /// of discs numbered straight through, the discs before it counted.
    fn holds_number(&self, number: u32, place: &Place) -> bool {
        !number_differs(number, place.number)
            || self.discs > 1 && place.disc > 1 && number == offset(self.tracks.iter().map(|track| track.disc), place.disc) + place.number
    }

    /// Whether `total` is a track total a file of disc `disc` may hold:
    /// the disc's tracks, its pregap counted or not, or for a set of discs
    /// every track of the set, as taggers that number a set straight
    /// through write it.
    fn holds_total(&self, total: u32, disc: u32) -> bool {
        let declared = disc.checked_sub(1).and_then(|at| self.lengths.get(at as usize)).copied().unwrap_or(0);
        total == 0
            || total == self.disc_length(disc)
            || total == declared
            || self.discs > 1 && total == self.tracks.len() as u32
    }

    /// Judges a file against the release, and against the track at
    /// `paired` when the file was paired with one.
    ///
    /// In order: a file that names a release is judged by its id, and the
    /// group counts only when it names none, since a group can be merged
    /// into another after the file was tagged. A track id the release does
    /// not have names another release, or in a file that names this one,
    /// a track id of an older tracklist. Then the place: the disc, the
    /// number, the totals and the ids of the paired track.
    pub fn judge(&self, claim: &Claim, paired: Option<usize>) -> Verdict {
        let names_one = !claim.release.trim().is_empty() && !self.release.trim().is_empty();
        if names_one && !same_id(&claim.release, &self.release)
            || !names_one && differs(&claim.release_group, &self.release_group)
        {
            return Verdict::OtherRelease;
        }
        let known_tracks = self.tracks.iter().any(|track| !track.track.trim().is_empty());
        let unknown_track = !claim.track.trim().is_empty()
            && known_tracks
            && !self.tracks.iter().any(|track| same_id(&track.track, &claim.track));
        if unknown_track {
            return if names_one { Verdict::OtherTrack } else { Verdict::OtherRelease };
        }
        if number_differs(claim.disc_total, self.discs) {
            return Verdict::OtherTrack;
        }
        let Some(place) = paired.and_then(|at| self.tracks.get(at)) else {
            return Verdict::Agrees;
        };
        if differs(&claim.recording, &place.recording)
            || differs(&claim.track, &place.track)
            || number_differs(claim.disc, place.disc)
            || !self.holds_number(claim.number, place)
            || !self.holds_total(claim.track_total, place.disc)
        {
            return Verdict::OtherTrack;
        }
        Verdict::Agrees
    }
}

/// Where a set of discs numbered straight through starts counting disc
/// `disc`: how many of the tracks, given by their discs, come before it.
pub fn offset(discs: impl IntoIterator<Item = u32>, disc: u32) -> u32 {
    discs.into_iter().filter(|other| *other < disc).count() as u32
}

impl From<&crate::Release> for Offer {
    /// A release as found, its ids compared only when they are of the
    /// provider the file's ids are: MusicBrainz.
    fn from(release: &crate::Release) -> Self {
        let from_musicbrainz = release.provider == crate::Provider::MusicBrainz;
        let id = |id: &String| if from_musicbrainz { id.clone() } else { String::new() };
        let tracks = release
            .tracks
            .iter()
            .map(|track| Place { disc: track.disc.into(), number: track.number.into(), recording: id(&track.recording_id), track: id(&track.track_id) })
            .collect();
        Offer::new(&release.id, &id(&release.release_group_id), release.discs.into(), tracks)
            .lengths(release.media_lengths.iter().map(|&length| u32::from(length)).collect())
            .pregap_discs(release.pregap_discs.iter().map(|&disc| u32::from(disc)).collect())
    }
}

impl From<&crate::beets::Release> for Offer {
    /// A release beets scored. It says nothing of the discs' lengths or
    /// pregap discs.
    fn from(release: &crate::beets::Release) -> Self {
        let tracks = release
            .tracks
            .iter()
            .map(|track| Place { disc: track.disc.into(), number: track.number.into(), recording: track.recording_id.clone(), track: track.track_id.clone() })
            .collect();
        Offer::new(&release.id, &release.release_group_id, release.discs.into(), tracks)
    }
}

/// One file of an album as a decision sees it: what it says with its
/// pending edits, the fields it holds a value for, by the names of
/// [`RECORD`] and the tags, and the track of the release it was paired
/// with.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub claim: Claim,
    pub held: BTreeSet<String>,
    pub pair: Option<usize>,
    /// Its track number is written, and it is zero.
    pub zero: bool,
}

/// What a file of the album may take from the release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reach {
    Nothing,
    /// The record's fields only: a pregap is no track of the release.
    Record,
    Whole,
}

/// What a release may fill in an album.
#[derive(Clone, Debug)]
pub struct Decision {
    pub verdicts: Vec<Verdict>,
    /// The first file that names another release: nothing is filled.
    pub blocked: Option<usize>,
    pub reach: Vec<Reach>,
    held: Vec<BTreeSet<String>>,
}

/// Decides, for every file of an album, what `offer` may fill in it,
/// filling empty fields only. `scope` is every file the library puts in
/// the album, selected or not: one that names another release keeps the
/// release out of all of them. One that says it is another track, or has
/// no track of the release, takes nothing. The rest take every field they
/// hold nothing for; the ids they hold are the release's, or the judge
/// would have refused them, so their identity ends up whole. A zero on a
/// disc with a pregap is that pregap: it takes the record's fields.
pub fn decide(scope: Vec<Member>, offer: &Offer) -> Decision {
    let paired = |member: &Member| member.pair.filter(|at| *at < offer.tracks.len());
    let verdicts: Vec<Verdict> = scope.iter().map(|member| offer.judge(&member.claim, paired(member))).collect();
    let blocked = verdicts.iter().position(|verdict| *verdict == Verdict::OtherRelease);
    let reach = scope
        .iter()
        .zip(&verdicts)
        .map(|(member, verdict)| {
            if blocked.is_some() || verdict.contradicts() {
                Reach::Nothing
            } else if paired(member).is_some() {
                Reach::Whole
            } else if member.zero && offer.pregap_discs.contains(&member.claim.disc.max(1)) {
                Reach::Record
            } else {
                Reach::Nothing
            }
        })
        .collect();
    Decision { verdicts, blocked, reach, held: scope.into_iter().map(|member| member.held).collect() }
}

impl Decision {
    /// Whether the file at `member` may take `field` from the release.
    pub fn allows(&self, member: usize, field: &str) -> bool {
        let open = match self.reach.get(member) {
            Some(Reach::Whole) => true,
            Some(Reach::Record) => RECORD.contains(&field),
            _ => false,
        };
        open && !self.held[member].contains(field)
    }

    /// Whether every file may take `field`: what has one value for the
    /// whole record is written only then.
    pub fn allows_every(&self, field: &str) -> bool {
        (0..self.reach.len()).all(|member| self.allows(member, field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const R1: &str = "00000000-0000-4000-8000-000000000001";

    fn offer() -> Offer {
        let tracks = (1..=2)
            .flat_map(|disc| {
                (1..=3).map(move |number| Place {
                    disc,
                    number,
                    recording: format!("rec-{disc}-{number}"),
                    track: format!("trk-{disc}-{number}"),
                })
            })
            .collect();
        Offer::new(R1, "group-1", 2, tracks)
    }

    #[test]
    fn blank_text_an_empty_list_and_a_zero_hold_nothing() {
        use serde_json::json;
        for value in [json!(null), json!(""), json!("  "), json!([]), json!([""]), json!(0)] {
            assert!(!holds(&value), "{value}");
        }
        for value in [json!("0"), json!(["A"]), json!(3), json!(false)] {
            assert!(holds(&value), "{value}");
        }
    }

    #[test]
    fn a_file_that_says_nothing_agrees() {
        assert_eq!(offer().judge(&Claim::default(), Some(0)), Verdict::Agrees);
        assert_eq!(offer().judge(&Claim::default(), None), Verdict::Agrees);
    }

    #[test]
    fn an_id_in_another_case_is_the_same_id() {
        let claim = Claim { release: R1.to_uppercase(), track: "TRK-1-1".into(), recording: " rec-1-1 ".into(), ..Claim::default() };
        assert_eq!(offer().judge(&claim, Some(0)), Verdict::Agrees);
        assert!(same_id("Ab ", "aB"));
        assert_eq!(id_key(" AB "), "ab");
    }

    #[test]
    fn another_release_group_or_unknown_track_names_another_release() {
        for claim in [
            Claim { release: "00000000-0000-4000-8000-000000000002".into(), ..Claim::default() },
            Claim { release_group: "group-2".into(), ..Claim::default() },
            Claim { track: "trk-9-9".into(), ..Claim::default() },
        ] {
            assert_eq!(offer().judge(&claim, Some(0)), Verdict::OtherRelease, "{claim:?}");
            assert_eq!(offer().judge(&claim, None), Verdict::OtherRelease, "{claim:?}");
        }
    }

    #[test]
    fn another_place_or_length_names_another_track() {
        for claim in [
            Claim { number: 2, ..Claim::default() },
            Claim { disc: 2, ..Claim::default() },
            Claim { recording: "rec-1-2".into(), ..Claim::default() },
            Claim { track: "trk-2-1".into(), ..Claim::default() },
            Claim { track_total: 5, ..Claim::default() },
            Claim { disc_total: 1, ..Claim::default() },
        ] {
            assert_eq!(offer().judge(&claim, Some(0)), Verdict::OtherTrack, "{claim:?}");
        }
        let held = Claim { disc: 1, number: 1, track_total: 3, disc_total: 2, ..Claim::default() };
        assert_eq!(offer().judge(&held, Some(0)), Verdict::Agrees);
    }

    #[test]
    fn a_stale_track_id_of_the_same_release_is_another_track() {
        let stale = Claim { release: R1.into(), track: "trk-9-9".into(), ..Claim::default() };
        assert_eq!(offer().judge(&stale, Some(0)), Verdict::OtherTrack);
        assert_eq!(offer().judge(&stale, None), Verdict::OtherTrack);
    }

    #[test]
    fn a_total_of_the_whole_set_or_with_the_pregap_fits() {
        // Two discs of three: a total of six counts the set straight through.
        let set = Claim { track_total: 6, ..Claim::default() };
        assert_eq!(offer().judge(&set, Some(3)), Verdict::Agrees);
        let single = Offer::new(R1, "", 1, offer().tracks.into_iter().filter(|track| track.disc == 1).collect());
        assert_eq!(single.judge(&set, Some(0)), Verdict::OtherTrack, "one disc has no set to count");
        // Disc 1 has a hidden track before its first.
        let pregap = offer().lengths(vec![4, 3]);
        for total in [3, 4, 6] {
            assert_eq!(pregap.judge(&Claim { track_total: total, ..Claim::default() }, Some(0)), Verdict::Agrees, "{total}");
        }
        assert_eq!(pregap.judge(&Claim { track_total: 4, ..Claim::default() }, Some(3)), Verdict::OtherTrack, "disc 2 has none");
    }

    #[test]
    fn a_disc_of_more_tracks_than_declared_counts() {
        let offer = Offer::new(R1, "", 1, vec![Place { disc: 2, number: 1, ..Place::default() }]);
        assert_eq!(offer.discs, 2);
        assert_eq!(offer.judge(&Claim { disc_total: 2, ..Claim::default() }, Some(0)), Verdict::Agrees);
    }
    #[test]
    fn a_merged_group_with_the_same_release_agrees() {
        // The release went to another group after the file was tagged.
        let merged = Claim { release: R1.into(), release_group: "group-old".into(), ..Claim::default() };
        assert_eq!(offer().judge(&merged, Some(0)), Verdict::Agrees);
        assert_eq!(offer().judge(&merged, None), Verdict::Agrees);
        let unnamed = Claim { release_group: "group-old".into(), ..Claim::default() };
        assert_eq!(offer().judge(&unnamed, Some(0)), Verdict::OtherRelease, "without its release the group still counts");
    }

    /// Two discs of twelve tracks, with no ids.
    fn set_of_two() -> Offer {
        let tracks = (1..=2).flat_map(|disc| (1..=12).map(move |number| Place { disc, number, ..Place::default() })).collect();
        Offer::new(R1, "", 2, tracks)
    }

    #[test]
    fn a_set_numbered_straight_through_agrees() {
        // The first track of disc 2, numbered on from the first disc.
        let first_of_two = Some(12);
        for (number, verdict) in [(13, Verdict::Agrees), (1, Verdict::Agrees), (14, Verdict::OtherTrack), (12, Verdict::OtherTrack)] {
            let claim = Claim { disc: 2, number, track_total: 24, ..Claim::default() };
            assert_eq!(set_of_two().judge(&claim, first_of_two), verdict, "{number}");
        }
        let one = Offer::new(R1, "", 1, set_of_two().tracks.into_iter().filter(|track| track.disc == 1).collect());
        assert_eq!(one.judge(&Claim { disc: 1, number: 13, ..Claim::default() }, Some(0)), Verdict::OtherTrack, "one disc has no offset");
    }

    #[test]
    fn track_zero_pairs_with_the_pregap() {
        let zero = Member { claim: Claim { disc: 1, ..Claim::default() }, zero: true, ..Member::default() };
        let first = Member { claim: Claim { disc: 1, number: 1, ..Claim::default() }, pair: Some(0), ..Member::default() };
        let decision = decide(vec![zero.clone(), first.clone()], &offer().pregap_discs(vec![1]));
        assert_eq!(decision.blocked, None);
        for field in ["label", "musicbrainz_release_id", "album"] {
            assert!(decision.allows(0, field), "the pregap takes the record's {field}");
        }
        for field in ["title", "musicbrainz_recording_id", "track_number"] {
            assert!(!decision.allows(0, field), "the pregap is no track of the release: {field}");
        }
        let without = decide(vec![zero.clone(), first.clone()], &offer());
        assert!(!without.allows(0, "label"), "without a pregap a zero pairs with nothing");
        let elsewhere = Member { claim: Claim { disc: 2, ..Claim::default() }, ..zero };
        assert!(!decide(vec![elsewhere, first], &offer().pregap_discs(vec![1])).allows(0, "label"), "disc 2 has no pregap");
    }
    fn member(claim: Claim, pair: Option<usize>) -> Member {
        Member { claim, pair, ..Member::default() }
    }

    #[test]
    fn another_track_takes_nothing() {
        let file = member(Claim { number: 1, track_total: 3, ..Claim::default() }, Some(1));
        let five = Offer::new(R1, "", 1, (1..=5).map(|number| Place { disc: 1, number, ..Place::default() }).collect());
        let decision = decide(vec![file], &five);
        assert_eq!(decision.verdicts, [Verdict::OtherTrack]);
        for field in ["title", "label", "musicbrainz_release_id", "musicbrainz_recording_id"] {
            assert!(!decision.allows(0, field), "{field}");
        }
    }

    #[test]
    fn one_file_of_another_release_blocks_the_album() {
        let mut scope: Vec<Member> = (0..9).map(|at| member(Claim::default(), Some(at % 6))).collect();
        scope.push(member(Claim { release: "00000000-0000-4000-8000-000000000002".into(), ..Claim::default() }, None));
        let decision = decide(scope, &offer());
        assert_eq!(decision.blocked, Some(9));
        assert!((0..10).all(|at| !decision.allows(at, "label") && !decision.allows(at, "title")));
    }

    #[test]
    fn an_unpaired_file_takes_no_album_field() {
        // A deluxe edition of thirteen against the ten of the normal one.
        let ten = Offer::new(R1, "", 1, (1..=10).map(|number| Place { disc: 1, number, ..Place::default() }).collect());
        let scope: Vec<Member> = (0..13).map(|at| member(Claim { number: at + 1, ..Claim::default() }, (at < 10).then_some(at as usize))).collect();
        let decision = decide(scope, &ten);
        assert_eq!(decision.blocked, None);
        assert!(decision.allows(0, "label") && decision.allows(9, "title"), "the covered files take it");
        assert!(!decision.allows(12, "label") && !decision.allows(12, "title"), "the others take nothing");
        assert!(!decision.allows_every("label"), "the record's one cell is not for all of them");
    }

    #[test]
    fn identity_is_written_whole() {
        // The file names the release in capitals and holds no recording.
        let claim = Claim { release: R1.to_uppercase(), number: 1, ..Claim::default() };
        let held = ["musicbrainz_release_id", "track_number"].map(String::from).into_iter().collect();
        let decision = decide(vec![Member { claim, held, pair: Some(0), zero: false }], &offer());
        assert_eq!(decision.verdicts, [Verdict::Agrees]);
        for field in ["musicbrainz_release_group_id", "musicbrainz_recording_id", "musicbrainz_track_id", "disc_number", "disc_total", "track_total"] {
            assert!(decision.allows(0, field), "{field} is filled");
        }
        assert!(!decision.allows(0, "musicbrainz_release_id") && !decision.allows(0, "track_number"), "what it holds stays");
    }
}
