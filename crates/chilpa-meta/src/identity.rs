//! Whether what a file holds says it is another track or another release
//! than the one a lookup offers for it.
//!
//! Every path of the tagger asks this before filling a file's empty fields,
//! with what the file would say once saved: its pending values, not only
//! what is on disk. Ids compare in any case. Positions and totals compare
//! the same way everywhere. An empty id and a zero say nothing.

/// Two ids are one in any case and with spaces around them.
pub fn same_id(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// An id as it is compared: trimmed and in lower case.
pub fn id_key(id: &str) -> String {
    id.trim().to_ascii_lowercase()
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
    pub fn judge(&self, claim: &Claim, paired: Option<usize>) -> Verdict {
        let known_tracks = self.tracks.iter().any(|track| !track.track.trim().is_empty());
        let unknown_track = !claim.track.trim().is_empty()
            && known_tracks
            && !self.tracks.iter().any(|track| same_id(&track.track, &claim.track));
        // A track id the release no longer has, in a file that names the
        // release, is a stale id: its tracklist was edited since.
        let names_it = !claim.release.trim().is_empty() && same_id(&claim.release, &self.release);
        if differs(&claim.release, &self.release) || differs(&claim.release_group, &self.release_group) || unknown_track && !names_it {
            return Verdict::OtherRelease;
        }
        if unknown_track || number_differs(claim.disc_total, self.discs) {
            return Verdict::OtherTrack;
        }
        let Some(place) = paired.and_then(|at| self.tracks.get(at)) else {
            return Verdict::Agrees;
        };
        if differs(&claim.recording, &place.recording)
            || differs(&claim.track, &place.track)
            || number_differs(claim.disc, place.disc)
            || number_differs(claim.number, place.number)
            || !self.holds_total(claim.track_total, place.disc)
        {
            return Verdict::OtherTrack;
        }
        Verdict::Agrees
    }
}

/// One file of an album as a decision sees it: what it says with its
/// pending edits, the fields it holds a value for, and the track of the
/// release it was paired with.
#[derive(Clone, Debug, Default)]
pub struct Member {
    pub claim: Claim,
    pub held: std::collections::BTreeSet<String>,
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
    held: Vec<std::collections::BTreeSet<String>>,
}

/// Decides, for every file of an album, what `offer` may fill in it.
pub fn decide(scope: Vec<Member>, offer: &Offer) -> Decision {
    let _ = (scope, offer);
    unimplemented!()
}

impl Decision {
    /// Whether the file at `member` may take `field` from the release.
    pub fn allows(&self, member: usize, field: &str) -> bool {
        let _ = (&self.held, member, field);
        unimplemented!()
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
}
