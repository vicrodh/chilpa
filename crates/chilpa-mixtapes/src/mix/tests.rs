use super::*;
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};

/// A song of Ana's of three minutes, in a record of its own.
fn song(title: &str) -> Song { by("Ana", title) }

/// No two have one path.
fn by(artist: &str, title: &str) -> Song {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static MADE: AtomicUsize = AtomicUsize::new(0);
    Song { path: format!("/m/{}.flac", MADE.fetch_add(1, Ordering::Relaxed)), title: title.into(), artist: artist.into(), length_ms: 180_000, ..Song::default() }
}

/// So many songs of one record.
fn record(id: i64, songs: usize) -> Vec<Song> {
    (0..songs).map(|at| Song { record: id, album: "Greatest Hits".into(), ..song(&format!("Song {id} {at}")) }).collect()
}

fn left(songs: Vec<Song>) -> Vec<String> { distinct(songs, &mut StdRng::seed_from_u64(1)).into_iter().map(|song| song.title).collect() }

/// Not one of these is taken for another. Each pair is asked apart, as a
/// third may be what keeps two from being one.
#[track_caller]
fn all_are_kept(songs: &[Song]) {
    for (at, one) in songs.iter().enumerate() {
        for other in &songs[at + 1..] { assert_eq!(left(vec![one.clone(), other.clone()]).len(), 2, "{one:?} is not {other:?}"); }
    }
    assert_eq!(left(songs.to_vec()).len(), songs.len());
}

#[track_caller]
fn all_stay(titles: &[&str]) { all_are_kept(&titles.iter().map(|title| song(title)).collect::<Vec<_>>()); }

#[track_caller]
fn one_stays(titles: &[&str]) {
    for title in &titles[1..] { assert_eq!(left(vec![song(titles[0]), song(title)]).len(), 1, "{title:?} is {:?}", titles[0]); }
    assert_eq!(left(titles.iter().map(|title| song(title)).collect()).len(), 1);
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
fn a_title_that_is_only_a_place_does_not_tell_a_song() {
    for title in ["I. Allegro", "II: Slow", "IV", "Part 1", "Part One", "Act I", "Side A", "Chapter 12", "Chapter Twelve", "Track 01", "01", "Intro", "Intro (Remastered)", "Interlude", "Untitled",
        "Overture", "Allegro ma non troppo", "Opening Credits", "Disc 2, Track 3", "Symphony V", "Slow (Part I)", "Kyrie eleison", "Lesson \u{0661}"] {
        all_stay(&[title, title]);
    }
    // A letter or a pronoun is no number.
    one_stays(&["I Will Go", "I Will Go (Remastered)"]);
    one_stays(&["When I Go", "When I Go"]);
}

#[test]
fn a_work_and_who_wrote_it_tell_a_song() {
    let of = |work: &str, composers: &str| Song { work: work.into(), composers: composers.into(), ..by("Orchestra", "Slow and sad") };
    all_are_kept(&[of("Symphony in D", "Cleo"), of("Symphony in G", "Cleo"), of("", "Cleo"), of("Symphony in D", "Dan"), of("Symphony in D", ""), of("", "")]);
    assert_eq!(left(vec![of("Symphony in D", "Cleo, Dan"), of("symphony in d", "Dan, Cl\u{e9}o")]).len(), 1, "in any order");
    // The number of a movement may be of two works that are called the same.
    let movement = |composers: &str| Song { work: "Sonata".into(), composers: composers.into(), ..by("Orchestra", "I. Allegro") };
    all_are_kept(&[movement("Cleo"), movement("Cleo")]);
}

#[test]
fn songs_that_do_not_last_the_same_are_not_repeats() {
    // A live album whose titles do not say so, a radio edit, and a song
    // that a DJ mix cuts.
    let lasts = |length_ms: u64| Song { length_ms, ..song("Same Name") };
    all_are_kept(&[lasts(180_000), lasts(181_001), lasts(240_000), lasts(0), lasts(0)]);
    assert_eq!(left(vec![lasts(180_000), lasts(181_000)]).len(), 1);
    // Each is as long as the next, and the first is not as long as the last.
    assert_eq!(left(vec![lasts(180_000), lasts(180_900), lasts(181_800)]).len(), 3);
    // With a third that lasts longer the name is of more than one song.
    assert_eq!(left(vec![lasts(180_000), lasts(180_000), lasts(240_000)]).len(), 3);
}

#[test]
fn a_clean_version_is_another_song() {
    let marked = |explicit: bool| Song { explicit, ..song("Same Name") };
    all_are_kept(&[marked(true), marked(false)]);
    assert_eq!(left(vec![marked(true), marked(false), marked(true)]).len(), 2);
}

#[test]
fn a_record_does_not_have_a_song_twice() {
    // The discs of a box, or the dialogues of a story.
    let of = |record: i64| Song { record, ..song("Dialogue") };
    all_are_kept(&[of(1), of(1)]);
    assert_eq!(left(vec![of(1), of(1), of(2)]).len(), 3, "and the one of another record may be either");
    assert_eq!(left(vec![of(1), of(2), of(-1)]).len(), 1);
}

#[test]
fn a_title_inside_another_is_not_a_repeat() {
    all_stay(&["Love", "Love Me Do", "Love Me", "Do", "Stereo Love", "Love in Stereo"]);
    all_stay(&["\u{926}\u{93f}\u{932}", "\u{926}\u{932}"]);
    all_stay(&["Remastered", "1999", "Remaster of Puppets"]);
}

#[test]
fn titles_are_not_compared_by_the_numbers_in_them() {
    all_stay(&["0", "00", "Version 1.5", "Version 1.05", "Room 7", "Room 07"]);
}

#[test]
fn a_remaster_of_the_same_song_is() {
    one_stays(&["D\u{e9}j\u{e0} Vu", "Deja Vu", "D\u{c9}J\u{c0}  VU", "D\u{e9}j\u{e0} Vu (Remastered)", "D\u{e9}j\u{e0} Vu - 2011 Remaster", "D\u{e9}j\u{e0} Vu [2011 Digital Remaster]",
        "D\u{e9}j\u{e0} Vu \u{2013} Remastered 2011", "D\u{e9}j\u{e0} Vu - 2011 Remastered Version", "D\u{e9}j\u{e0} Vu (Digitally Remastered)"]);
    one_stays(&["Don't Stop", "Don\u{2019}t Stop - Remastered"]);
    one_stays(&["\u{c9}t\u{e9}", "\u{c9}t\u{e9} (Remast\u{e9}ris\u{e9})"]);
    one_stays(&["Love in Stereo", "Love in Stereo - Remastered 2011"]);
    one_stays(&["(I Can't Get No) Satisfaction", "(I Can't Get No) Satisfaction - 2002 Remaster"]);
}

#[test]
fn what_says_which_take_it_is_stays() {
    all_stay(&["Overland", "Overland 1928 Remastered", "Overland 1931 Remastered"]);
    all_stay(&["Trio", "Trio (1968 Version Remastered)", "Trio (1970 Version Remastered)", "Trio (Mono Remaster)", "Trio (Stereo Remaster)", "Trio (1968 Version)", "Trio - 1968 / 2011 Remaster"]);
    assert_eq!(left(vec![song("Trio"), song("Trio (1968 Remastered)"), song("Trio (1970 Remastered)")]).len(), 3, "the year may be that of the take");
}

#[test]
fn guests_do_not_make_another_song() {
    one_stays(&["Song", "Song (feat. Bea)", "Song [Featuring Bea]", "Song (feat. Bea) [2011 Remaster]", "Song - Remastered (feat. Bea)"]);
    one_stays(&["Song [Live]", "Song [Live] (feat. Bea)"]);
    assert_eq!(left(vec![by("Ana", "Song"), by("Ana feat. Bea", "Song"), by("ANA ft. Bea", "Song (feat. Bea)"), by("Ana (featuring Bea)", "Song")]).len(), 1);
    all_are_kept(&[by("Ana", "Song"), by("Bea", "Song"), by("Ana & Bea", "Song"), by("Feat. Ana", "Song")]);
    // With somebody else it is another version.
    assert_eq!(left(vec![song("Song"), song("Song (feat. Bea)"), song("Song (feat. Cleo)")]).len(), 3);
    assert_eq!(left(vec![by("Ana feat. Bea", "Song"), by("Ana feat. Cleo", "Song")]).len(), 2);
}

#[test]
fn guests_take_nothing_else_out_of_a_title() {
    all_stay(&["Concerto feat. Bea: Slow", "Concerto feat. Bea: Fast", "Concerto (feat. Bea): Slow", "Concerto (feat. Bea): Fast"]);
    all_stay(&["Song", "Song feat. Bea Live at the Arena", "Song (feat. Bea, Live at the Arena)", "Song (Live feat. Bea)", "Song (feat. Bea) Live"]);
    all_stay(&["Song", "Song (Live from Ft. Worth)", "Song (Live from Ft. Lauderdale)", "Song (Ft. Worth)"]);
    all_stay(&["Six ft Under", "Six ft Over", "A feat of Love", "A feat of Hate", "Song (Feat of Strength)", "Song"]);
}

#[test]
fn a_live_take_is_another_song() {
    all_stay(&["Song", "Song (Live)", "Song - Live at the Arena", "Song (Demo)", "Song (Acoustic)", "Song - Second Take", "Song (Instrumental)", "Song (Sing-along)", "Song (Extended Mix)", "Song (Radio Edit)"]);
    all_stay(&["Song (Remastered)", "Song (Live / 2011 Remaster)", "Song - Live in 1986 - Remastered 2011", "Song (Demo) [Remastered]"]);
    one_stays(&["Song - Live", "Song - Live - Remastered", "Song - Live (2011 Remaster)"]);
}

#[test]
fn songs_without_a_name_are_not_repeats() {
    let nameless = [by("", ""), by("", ""), by("Ana", ""), by("Ana", ""), by("", "Song"), by("", "Song"),
        by("Various Artists", "Song"), by("Various Artists", "Song"), by("[Unknown Artist]", "Song"), by("[Unknown Artist]", "Song")];
    assert_eq!(distinct(nameless.to_vec(), &mut StdRng::seed_from_u64(1)), nameless);
    // Whatever its name, a file is itself.
    let songs = [&nameless[..], &[song("Song"), song("I. Allegro")]].concat();
    assert_eq!(distinct([&songs[..], &songs[..]].concat(), &mut StdRng::seed_from_u64(1)), songs);
}

#[test]
fn any_of_the_same_stays_and_the_rest_keep_their_order() {
    let songs = vec![song("One"), song("Two"), song("two"), song("Three"), song("Two (Remastered)")];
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
        assert_eq!(sizes(&(0..songs).map(|at| song(&format!("Song {at}"))).collect::<Vec<_>>()), offered, "{songs}");
    }
}

#[test]
fn a_size_that_the_records_do_not_fill_is_not_offered() {
    assert_eq!(sizes(&record(1, 60)), [60]);
    assert_eq!(sizes(&[record(1, 60), record(2, 60), record(3, 60)].concat()), [180]);
    assert_eq!(sizes(&[record(1, 60), record(2, 60), record(3, 60), record(4, 60)].concat()), [50, 100, 150, 200, 240]);
    // The records that give all they have leave the larger ones short.
    assert_eq!(sizes(&[record(1, 200), record(2, 20), record(3, 20), record(4, 20)].concat()), [50, 260]);
}

#[test]
fn a_mix_of_a_size_that_is_offered_has_that_many() {
    let mut rng = StdRng::seed_from_u64(1);
    for _ in 0..300 {
        let records = rng.random_range(1..12);
        let mut songs: Vec<Song> = (1..=records).flat_map(|id| record(id, rng.random_range(1..90))).collect();
        songs.extend((0..rng.random_range(0..40)).map(|at| song(&format!("Alone {at}"))));
        let offered = sizes(&songs);
        assert_eq!(offered.last(), Some(&songs.len()));
        for size in (STEP..=songs.len()).step_by(STEP).chain([songs.len()]) {
            let mix = sample(songs.clone(), size, &mut rng);
            assert_eq!(mix.len() == size, offered.contains(&size), "{size} of {}, and {offered:?} are offered", songs.len());
            assert_eq!(mix.iter().map(|song| &song.path).collect::<HashSet<_>>().len(), mix.len());
        }
    }
}

#[test]
fn a_song_goes_by_the_library_and_its_record_by_its_source() {
    let said = Song { path: "p".into(), title: "Said".into(), artist: "Ana".into(), album: "Record".into(), length_ms: 1_000, explicit: true, record: -3, ..Song::default() };
    let kept = ShuffleTrack { id: 9, title: "Kept".into(), artist: String::new(), album_id: Some(7), composers: "Bea".into(), work: Some("Work".into()), duration_ms: 2_000, explicit: Some(false) };
    let both = Song { path: "p".into(), title: "Kept".into(), artist: "Ana".into(), work: "Work".into(), composers: "Bea".into(), length_ms: 2_000, explicit: false, album: "Record".into(), record: -3 };
    assert_eq!(Song::known("p".into(), Some(said.clone()), Some(kept.clone())), both);
    assert_eq!(Song::known("p".into(), Some(said.clone()), None), said);
    assert_eq!(Song::known("p".into(), None, Some(kept)), Song { artist: String::new(), album: String::new(), record: 7, ..both });
    assert_eq!(Song::known("p".into(), None, None), Song { path: "p".into(), ..Song::default() });
}
