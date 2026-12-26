//! The order a mood plays in.

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::hash::Hash;

/// In any `WINDOW` tracks in a row, at most this many by one artist.
const PER_ARTIST: usize = 4;
const WINDOW: usize = 25;

/// Numbers that look random and are the same for the same seed.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        ((x ^ (x >> 31)) % limit.max(1) as u64) as usize
    }
}

/// `tracks`, each with its artist, shuffled so that no artist fills a stretch.
/// When one has too many for that, what is left of them goes at the end.
pub(crate) fn shuffled<Artist: Eq + Hash>(tracks: &[(i64, Artist)], seed: u64) -> Vec<i64> {
    let mut random = Random(seed);
    let mut order: Vec<usize> = (0..tracks.len()).collect();
    for at in (1..order.len()).rev() {
        order.swap(at, random.below(at + 1));
    }
    // Each artist's tracks, by their place in the shuffle.
    let mut numbers: HashMap<&Artist, usize> = HashMap::new();
    let mut waiting: Vec<VecDeque<usize>> = Vec::new();
    for (place, at) in order.iter().enumerate() {
        let next = waiting.len();
        let artist = *numbers.entry(&tracks[*at].1).or_insert(next);
        if artist == next {
            waiting.push(VecDeque::new());
        }
        waiting[artist].push_back(place);
    }
    // The artists who may come next, by their next track and by how many
    // they have left.
    let mut soonest: BTreeSet<(usize, usize)> = waiting.iter().enumerate().map(|(artist, places)| (places[0], artist)).collect();
    let mut most: BTreeSet<(usize, usize)> = waiting.iter().enumerate().map(|(artist, places)| (places.len(), artist)).collect();
    let mut lately: VecDeque<usize> = VecDeque::new();
    let mut taken = vec![0usize; waiting.len()];
    let mut out = Vec::with_capacity(tracks.len());
    while out.len() < tracks.len() {
        if lately.len() == WINDOW {
            if let Some(gone) = lately.pop_front() {
                if taken[gone] == PER_ARTIST && !waiting[gone].is_empty() {
                    soonest.insert((waiting[gone][0], gone));
                    most.insert((waiting[gone].len(), gone));
                }
                taken[gone] -= 1;
            }
        }
        let left = tracks.len() - out.len();
        // One who needs every turn there is takes it now, or their tracks
        // would pile up at the end.
        let pressed = most.last().filter(|(count, _)| count * WINDOW >= left * PER_ARTIST).map(|(_, artist)| *artist);
        let free = pressed.or_else(|| soonest.first().map(|(_, artist)| *artist));
        let artist = match free {
            Some(artist) => artist,
            None => waiting.iter().enumerate().max_by_key(|(_, places)| places.len()).map_or(0, |(artist, _)| artist),
        };
        soonest.remove(&(waiting[artist][0], artist));
        most.remove(&(waiting[artist].len(), artist));
        let Some(place) = waiting[artist].pop_front() else { break };
        out.push(tracks[order[place]].0);
        lately.push_back(artist);
        taken[artist] += 1;
        if taken[artist] < PER_ARTIST && !waiting[artist].is_empty() {
            soonest.insert((waiting[artist][0], artist));
            most.insert((waiting[artist].len(), artist));
        }
    }
    out
}
