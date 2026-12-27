use super::*;
use rand::rngs::StdRng;
use rand::SeedableRng;
use std::collections::HashSet;

/// A song of Ana's, in a record of its own.
fn song(title: &str) -> Song { by("Ana", title) }

/// No two have one path.
fn by(artist: &str, title: &str) -> Song {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static MADE: AtomicUsize = AtomicUsize::new(0);
    Song { path: format!("/m/{}.flac", MADE.fetch_add(1, Ordering::Relaxed)), title: title.into(), artist: artist.into(), ..Song::default() }
}

/// So many songs of one record.
fn record(id: i64, songs: usize) -> Vec<Song> {
    (0..songs).map(|at| Song { record: id, album: "Greatest Hits".into(), ..song(&format!("Song {id} {at}")) }).collect()
}

fn left(songs: Vec<Song>) -> Vec<String> { distinct(songs, &mut StdRng::seed_from_u64(1)).into_iter().map(|song| song.title).collect() }

#[track_caller]
fn all_stay(titles: &[&str]) { assert_eq!(left(titles.iter().map(|title| song(title)).collect()), titles); }

#[track_caller]
fn one_stays(titles: &[&str]) {
    for title in &titles[1..] { assert_eq!(left(vec![song(titles[0]), song(title)]).len(), 1, "{title:?} is {:?}", titles[0]); }
}

/// How many songs each record gives.
fn given(songs: &[Song], of: impl Fn(&Song) -> i64) -> HashMap<i64, usize> {
    let mut given = HashMap::new();
    for song in songs { *given.entry(of(song)).or_default() += 1; }
    given
}

#[test]
fn movements_of_a_work_are_not_repeats() {
    all_stay(&["Symphony No. 5 - I. Allegro con brio", "Symphony No. 5 - II. Andante con moto", "Symphony No. 5 - III. Scherzo", "Symphony No. 5: IV. Allegro"]);
    all_stay(&["Prelude in C Major", "Prelude in C Minor", "Prelude in C# Minor"]);
    all_stay(&["Sonata - Allegro - Remastered 2011", "Sonata - Adagio - Remastered 2011"]);
    all_stay(&["Sonata (I. Allegro) [Remastered]", "Sonata (II. Adagio) [Remastered]"]);
}

#[test]
fn a_title_inside_another_is_not_a_repeat() {
    all_stay(&["Love", "Love Me Do", "Love Me", "Do", "Stereo Love", "Love in Stereo"]);
    all_stay(&["दिल", "दल"]);
    all_stay(&["Remastered", "1999", "Remaster of Puppets"]);
    all_stay(&["Overture", "Overture 1812 (Remastered)", "Quartet 1 Remastered", "Quartet 2 Remastered"]);
}

#[test]
fn a_remaster_of_the_same_song_is() {
    one_stays(&["Déjà Vu", "Deja Vu", "DÉJÀ  VU", "Déjà Vu (Remastered)", "Déjà Vu - 2011 Remaster", "Déjà Vu [2011 Digital Remaster]", "Déjà Vu – Remastered 2009",
        "Déjà Vu (24-Bit Digitally Remastered)", "Déjà Vu / 2015 Stereo Remaster", "Déjà Vu 2011 Remastered Version", "Déjà Vu (30th Anniversary Remaster)"]);
    one_stays(&["Don't Stop", "Don\u{2019}t Stop - Remastered"]);
    one_stays(&["Été", "Été (Remastérisé)"]);
    one_stays(&["Love in Stereo", "Love in Stereo - Remastered 2011"]);
    one_stays(&["(I Can't Get No) Satisfaction", "(I Can't Get No) Satisfaction - 2002 Remaster"]);
}

#[test]
fn guests_do_not_make_another_song() {
    one_stays(&["Song", "Song (feat. Bea)", "Song [Feat Bea & Cleo]", "Song feat. Bea", "Song ft. Bea", "Song featuring Bea", "Song (ft. Bea (of The Band)) [2011 Remaster]"]);
    one_stays(&["Song [Live]", "Song feat. Bea [Live]", "Song (feat. Bea) [Live]"]);
    one_stays(&["Song (Live)", "Song (Live feat. Bea)"]);
    assert_eq!(left(vec![by("Ana", "Song"), by("Ana feat. Bea", "Song"), by("ANA ft. Cleo", "Song")]).len(), 1);
    assert_eq!(left(vec![by("Ana", "Song"), by("Bea", "Song"), by("Ana & Bea", "Song")]).len(), 3, "somebody else's is another song");
    all_stay(&["Six ft Under", "Six ft Over", "A feat of Love", "A feat of Hate"]);
}

#[test]
fn a_live_take_is_another_song() {
    all_stay(&["Song", "Song (Live)", "Song - Live at the Arena", "Song (Demo)", "Song (Acoustic)", "Song - Take 2"]);
    all_stay(&["Song (Remastered)", "Song (Live / 2011 Remaster)", "Song - Live in 1986 - Remastered 2011", "Song (Demo) [Remastered]"]);
    one_stays(&["Song - Live", "Song - Live / 2011 Remaster", "Song - Live - Remastered", "Song - Live; Remastered 2011"]);
    one_stays(&["Song (Live)", "Song (Live, Remastered)", "Song (Live) [2011 Remaster]"]);
}

#[test]
fn songs_without_a_name_are_not_repeats() {
    let nameless = [by("", ""), by("", ""), by("Ana", ""), by("Ana", ""), by("", "Intro"), by("", "Intro"),
        by("Various Artists", "Intro"), by("Various Artists", "Intro"), by("[Unknown Artist]", "Track 1"), by("[Unknown Artist]", "Track 1")];
    assert_eq!(distinct(nameless.to_vec(), &mut StdRng::seed_from_u64(1)), nameless);
    let twice = [&nameless[..], &nameless[..]].concat();
    assert_eq!(distinct(twice, &mut StdRng::seed_from_u64(1)).len(), nameless.len(), "the same file is");
}

#[test]
fn any_of_the_same_stays_and_the_rest_keep_their_order() {
    let songs = vec![song("A"), song("B"), song("b"), song("C"), song("B (Remastered)")];
    let mut stayed = HashSet::new();
    for seed in 0..50 {
        let left = distinct(songs.clone(), &mut StdRng::seed_from_u64(seed));
        assert_eq!((left.len(), &left[0]), (3, &songs[0]));
        assert!(left.windows(2).all(|two| songs.iter().position(|s| *s == two[0]) < songs.iter().position(|s| *s == two[1])));
        stayed.extend(left.into_iter().map(|song| song.path));
    }
    assert_eq!(stayed.len(), songs.len());
}

#[test]
fn no_album_gives_more_than_its_share() {
    for seed in 0..50 {
        let mut rng = StdRng::seed_from_u64(seed);
        let songs = [record(1, 400), record(2, 20), record(3, 20), record(4, 20)].concat();
        let mix = sample(songs.clone(), 50, &mut rng);
        let gave = given(&mix, |song| song.record);
        assert_eq!(mix.len(), 50);
        assert!(gave.len() == 4 && gave.values().all(|gave| *gave <= 15), "{gave:?}");
        assert_eq!(mix.iter().map(|song| &song.path).collect::<HashSet<_>>().len(), 50, "each once");
        // They take turns: nobody gives twice before everybody gave.
        assert_eq!(given(&mix[..4], |song| song.record).len(), 4);
        // Three records of ten, two each at least, are all there is to give.
        assert_eq!(sample([record(1, 10), record(2, 10), record(3, 10)].concat(), 5, &mut rng).len(), 5);
        assert_eq!(sample([record(1, 10), record(2, 10)].concat(), 5, &mut rng).len(), 4);
        // A record alone gives its share and no more.
        assert_eq!(sample(record(1, 60), 50, &mut rng).len(), 15);
    }
}

#[test]
fn two_records_of_one_name_are_two() {
    let named = |record: i64, artist: &str| (0..30).map(|at| Song { record, album: "Greatest Hits".into(), ..by(artist, &format!("Song {record} {at}")) }).collect::<Vec<_>>();
    // By what they are kept as, and where nobody keeps them by the artist.
    for songs in [[named(1, "Ana"), named(2, "Ana"), named(-1, "Ana"), named(-2, "Ana")].concat(), [named(0, "Ana"), named(0, "Bea"), named(0, "Cleo"), named(0, "Dan")].concat()] {
        assert_eq!(sample(songs, 50, &mut StdRng::seed_from_u64(1)).len(), 50);
    }
    assert_eq!(sample(named(0, "Ana"), 20, &mut StdRng::seed_from_u64(1)).len(), 6, "and one is one");
}

#[test]
fn a_song_without_a_record_is_its_own() {
    let files: Vec<Song> = (0..60).map(|at| song(&format!("Song {at}"))).collect();
    assert_eq!(sample(files, 50, &mut StdRng::seed_from_u64(1)).len(), 50);
    let image: Vec<Song> = (1..=60).map(|at| Song { path: format!("sacd:/m/disc.iso#{at}"), ..Song::default() }).collect();
    assert_eq!(sample(image, 50, &mut StdRng::seed_from_u64(1)).len(), 15, "a disc image is a record");
}

#[test]
fn all_gives_every_song() {
    let songs = record(1, 120);
    let mut orders = HashSet::new();
    for seed in 0..5 {
        for wanted in [120, 500] {
            let mix: Vec<String> = sample(songs.clone(), wanted, &mut StdRng::seed_from_u64(seed)).into_iter().map(|song| song.path).collect();
            assert_eq!(mix.iter().collect::<HashSet<_>>().len(), 120);
            orders.insert(mix);
        }
    }
    assert!(orders.len() >= 5, "in another order each time");
    assert!(sample(songs, 0, &mut StdRng::seed_from_u64(1)).is_empty() && sample(Vec::new(), 5, &mut StdRng::seed_from_u64(1)).is_empty());
}

#[test]
fn sizes_end_with_all() {
    for (songs, offered) in [(0, vec![]), (1, vec![1]), (49, vec![49]), (50, vec![50]), (51, vec![50, 51]), (100, vec![50, 100]), (120, vec![50, 100, 120])] {
        assert_eq!(sizes(songs), offered, "{songs}");
    }
}
