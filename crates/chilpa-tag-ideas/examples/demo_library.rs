// A library to look at the Tags page with. Not for the repo.
use chilpa_library::store::sonic::{Model, VECTOR_LENGTH};
use chilpa_library::store::tags::TagRule;
use chilpa_library::Library;
use std::collections::HashMap;

const FIRST: [&str; 20] = ["Slow", "Paper", "Northern", "Quiet", "Copper", "Winter", "Glass", "Hollow", "Golden", "Distant", "Velvet", "Salt", "Broken", "Silver", "Little", "Electric", "Amber", "Lunar", "Wild", "Early"];
const SECOND: [&str; 17] = ["Harbor", "Lanterns", "Rivers", "Machines", "Gardens", "Letters", "Avenues", "Orchard", "Signals", "Tides", "Mirrors", "Company", "Weather", "Horses", "Windows", "Static", "Ember"];

fn name(at: usize) -> String { format!("{} {}", FIRST[at % 20], SECOND[(at * 7 + at / 20) % 17]) }

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (path, music, covers, tagged) = (&args[1], &args[2], &args[3], args[4] == "tags");
    let library = Library::open(std::path::Path::new(path)).unwrap();
    let local = library.source_id("local", "default").unwrap();
    let db = library.connection();
    db.execute_batch("BEGIN").unwrap();
    db.execute("INSERT INTO roots (id, source_id, path) VALUES (1, ?1, ?2)", rusqlite::params![local, music]).unwrap();
    let albums = 110i64;
    let model = Model::new("model", 1);
    for album in 1..=albums {
        let artist = format!("The {}", name((album as usize * 3) % 97));
        db.execute("INSERT INTO albums (id, title, album_artist, artwork_path, year) VALUES (?1, ?2, ?3, ?4, ?5)",
            rusqlite::params![album, name(album as usize), artist, format!("{covers}/{}.png", album % 60), 1970 + album % 50]).unwrap();
        for number in 1..=10i64 {
            let id = (album - 1) * 10 + number;
            // The last ten records are copies of the first ten.
            let of = if album > 100 { id - 1000 } else { id };
            let owner = if album > 100 { format!("The {}", name(((album - 100) as usize * 3) % 97)) } else { artist.clone() };
            let file = format!("{music}/{id}.flac");
            db.execute("INSERT INTO tracks (id, source_id, external_id, title, title_key, artist, album_id, track_number, duration_ms, bit_depth, sample_rate_hz, added_at)
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 16, 44100, 1)",
                rusqlite::params![id, local, file, name(of as usize * 3 + 5), chilpa_library::title_key(&name(of as usize * 3 + 5)), owner, album, number, 150_000 + of * 977 % 200_000]).unwrap();
            db.execute("INSERT INTO scanned_files (root_id, path, mtime, size, track_id, scanned_at) VALUES (1, ?1, 1, ?2, ?3, 1)", rusqlite::params![file, 1000 + id, id]).unwrap();
        }
    }
    db.execute_batch("INSERT INTO play_events (track_id, source_id, started_at, played_ms, duration_ms) SELECT id, source_id, strftime('%s','now') - id * 40, duration_ms, duration_ms FROM tracks WHERE id % 13 = 0 AND id < 300").unwrap();
    let mut moods: HashMap<i64, &str> = HashMap::new();
    for id in 1..=albums * 10 {
        let mut vector = vec![0.02f32; VECTOR_LENGTH];
        vector[((id - 1) / 10 % 9) as usize] = 3.0;
        vector[(9 + id % 50) as usize] = 0.4;
        assert!(library.hear_now(id, &model, [0.5; 6], &vector).unwrap());
        let mood = (id * 7919 % 1000) as usize;
        let bounds = [186, 300, 520, 610, 690];
        if let Some(at) = bounds.iter().position(|bound| mood < *bound) { moods.insert(id, chilpa_sonic::MOODS[at].0); }
    }
    library.set_sonic_moods(&model, &moods, &[]).unwrap();
    if tagged {
        let tag = |name: &str, group: &str, tracks: Vec<i64>| {
            let tag = library.create_tag(name, group).unwrap();
            library.tag_tracks(tag, &tracks, true, "hand").unwrap();
            tag
        };
        let of = |from: i64, step: i64, many: i64| (0..many).map(|at| 1 + (from + at * step) % 1000).collect::<Vec<_>>();
        let night = tag("Night", "mine", of(3, 7, 120));
        let drive = tag("For driving", "occasion", of(90, 90, 11).into_iter().chain(of(91, 90, 11)).chain(1..=14).collect());
        tag("Dinner with friends", "occasion", of(5, 11, 60));
        tag("Rainy Sunday", "mine", of(8, 13, 48));
        tag("Headphones", "mine", of(2, 17, 37));
        tag("Shoegaze", "style", (31..=60).collect());
        tag("Bossa nova", "style", (71..=90).collect());
        tag("Work", "occasion", of(1, 19, 52));
        tag("To learn on guitar", "mine", of(4, 71, 9));
        tag("Mornings", "mine", of(6, 23, 31));
        let party = library.word_tag("mood.party", "Party", "mood").unwrap();
        library.tag_tracks(party, &of(9, 29, 22), true, "accepted").unwrap();
        for (title, rule) in [("Late drive", TagRule { all_of: vec![night, drive], ..Default::default() }), ("Slow Sunday", TagRule { any_of: vec![night, party], ..Default::default() }), ("Friends over for dinner", TagRule { any_of: vec![party], ..Default::default() })] {
            library.save_tag_list(None, title, &rule, None, None).unwrap();
        }
    }
    db.execute_batch("COMMIT").unwrap();
}
