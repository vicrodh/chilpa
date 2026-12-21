//! Artist sorting ignores leading articles, honors explicit sort tags, keeps
//! numbers unchanged, orders one artist's albums oldest first, and never alters
//! displayed names.

use chilpa_library::{scan_root, AlbumSort, ArtistRole, Filter, Library, TrackOrder};
use std::path::Path;

/// Writes a minimal valid FLAC file carrying only STREAMINFO and VORBIS_COMMENT
/// metadata so tests read real tags without relying on external tools.
fn write_flac(path: &Path, tags: &[(&str, &str)]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    let mut out = Vec::new();
    out.extend_from_slice(b"fLaC");

    // STREAMINFO (block type 0, not last, length 34).
    out.push(0x00);
    out.extend_from_slice(&[0x00, 0x00, 34]);
    let mut stream_info = [0u8; 34];
    stream_info[0..2].copy_from_slice(&4096u16.to_be_bytes());
    stream_info[2..4].copy_from_slice(&4096u16.to_be_bytes());
    // 44100 Hz (20 bits), 2 channels (3 bits: 1), 16 bits/sample (5 bits: 15), 44100 samples (36 bits).
    let sample_rate: u32 = 44_100;
    let ch: u32 = 1; // channels - 1
    let bps: u32 = 15; // bits_per_sample - 1
    let total: u64 = 44_100;
    let packed: u64 = ((sample_rate as u64) << 44) | ((ch as u64) << 41) | ((bps as u64) << 36) | total;
    stream_info[10..18].copy_from_slice(&packed.to_be_bytes());
    out.extend_from_slice(&stream_info);

    // VORBIS_COMMENT (block type 4, last = 0x84).
    let vendor = b"chilpa-test";
    let mut comments = Vec::new();
    comments.extend_from_slice(&(vendor.len() as u32).to_le_bytes());
    comments.extend_from_slice(vendor);
    comments.extend_from_slice(&(tags.len() as u32).to_le_bytes());
    for (k, v) in tags {
        let entry = format!("{k}={v}");
        comments.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        comments.extend_from_slice(entry.as_bytes());
    }
    let len = comments.len() as u32;
    out.push(0x84);
    out.extend_from_slice(&[(len >> 16) as u8, (len >> 8) as u8, len as u8]);
    out.extend_from_slice(&comments);

    std::fs::write(path, out).unwrap();
}

fn scanned_library() -> (Library, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let records: &[(&str, &[(&str, &str)])] = &[
        ("50_cent/get_rich/01.flac", &[
            ("TITLE", "In da Club"),
            ("ARTIST", "50 Cent"),
            ("ALBUMARTIST", "50 Cent"),
            ("ALBUM", "Get Rich or Die Tryin'"),
            ("DATE", "2003"),
            ("TRACKNUMBER", "1"),
        ]),
        ("beatles/abbey_road/01.flac", &[
            ("TITLE", "Come Together"),
            ("ARTIST", "The Beatles"),
            ("ALBUMARTIST", "The Beatles"),
            ("ALBUM", "Abbey Road"),
            ("DATE", "1969"),
            ("TRACKNUMBER", "1"),
        ]),
        ("beatles/rubber_soul/01.flac", &[
            ("TITLE", "Drive My Car"),
            ("ARTIST", "The Beatles"),
            ("ALBUMARTIST", "The Beatles"),
            ("ALBUM", "Rubber Soul"),
            ("DATE", "1965"),
            ("TRACKNUMBER", "1"),
        ]),
        ("bob_dylan/highway/01.flac", &[
            ("TITLE", "Like a Rolling Stone"),
            ("ARTIST", "Bob Dylan"),
            ("ALBUMARTIST", "Bob Dylan"),
            ("ALBUM", "Highway 61 Revisited"),
            ("DATE", "1965"),
            ("TRACKNUMBER", "1"),
        ]),
        ("david_bowie/heroes/01.flac", &[
            ("TITLE", "Heroes"),
            ("ARTIST", "David Bowie"),
            ("ALBUMARTIST", "David Bowie"),
            ("ARTISTSORT", "Bowie, David"),
            ("ALBUMARTISTSORT", "Bowie, David"),
            ("ALBUM", "Heroes"),
            ("DATE", "1977"),
            ("TRACKNUMBER", "1"),
        ]),
        ("atcq/low_end/01.flac", &[
            ("TITLE", "Excursions"),
            ("ARTIST", "A Tribe Called Quest"),
            ("ALBUMARTIST", "A Tribe Called Quest"),
            ("ALBUM", "The Low End Theory"),
            ("DATE", "1991"),
            ("TRACKNUMBER", "1"),
        ]),
        ("u2/joshua/01.flac", &[
            ("TITLE", "Where the Streets Have No Name"),
            ("ARTIST", "U2"),
            ("ALBUMARTIST", "U2"),
            ("ALBUM", "The Joshua Tree"),
            ("DATE", "1987"),
            ("TRACKNUMBER", "1"),
        ]),
        ("the_cure/disintegration/01.flac", &[
            ("TITLE", "Plainsong"),
            ("ARTIST", "The Cure"),
            ("ALBUMARTIST", "The Cure"),
            ("ARTISTSORT", "Zebra"),
            ("ALBUMARTISTSORT", "Zebra"),
            ("ALBUM", "Disintegration"),
            ("DATE", "1989"),
            ("TRACKNUMBER", "1"),
        ]),
    ];
    for (rel, tags) in records {
        write_flac(&root.join(rel), tags);
    }
    let lib = Library::in_memory().unwrap();
    let report = scan_root(&lib, root).unwrap();
    assert_eq!(report.read, records.len(), "every test fixture file must scan cleanly");
    (lib, dir)
}

#[test]
fn albums_by_artist_ignore_articles_honor_sort_tags_and_order_oldest_first() {
    let (lib, _dir) = scanned_library();
    let albums: Vec<(String, String, Option<i32>)> = lib
        .albums_sorted(AlbumSort::Artist, 50, 0)
        .unwrap()
        .into_iter()
        .map(|(a, _)| (a.album_artist, a.title, a.year))
        .collect();
    assert_eq!(
        albums,
        vec![
            ("50 Cent".into(), "Get Rich or Die Tryin'".into(), Some(2003)),
            ("The Beatles".into(), "Rubber Soul".into(), Some(1965)),
            ("The Beatles".into(), "Abbey Road".into(), Some(1969)),
            ("Bob Dylan".into(), "Highway 61 Revisited".into(), Some(1965)),
            ("David Bowie".into(), "Heroes".into(), Some(1977)),
            ("A Tribe Called Quest".into(), "The Low End Theory".into(), Some(1991)),
            ("U2".into(), "The Joshua Tree".into(), Some(1987)),
            ("The Cure".into(), "Disintegration".into(), Some(1989)),
        ]
    );
}

#[test]
fn artists_lists_and_facets_ignore_articles_and_honor_sort_tags() {
    let (lib, _dir) = scanned_library();
    let expected = vec![
        "50 Cent",
        "The Beatles",
        "Bob Dylan",
        "David Bowie",
        "A Tribe Called Quest",
        "U2",
        "The Cure",
    ];
    let by_album_role: Vec<String> = lib.artists_by_role(ArtistRole::Album).unwrap().into_iter().map(|a| a.name).collect();
    let by_any_role: Vec<String> = lib.artists_by_role(ArtistRole::Any).unwrap().into_iter().map(|a| a.name).collect();
    let listed: Vec<String> = lib.artists(50, 0).unwrap().into_iter().map(|a| a.name).collect();
    let facets: Vec<String> = lib.facet_artists(&Filter::default()).unwrap().into_iter().map(|f| f.label).collect();
    assert_eq!(by_album_role, expected, "artists_by_role(Album)");
    assert_eq!(by_any_role, expected, "artists_by_role(Any)");
    assert_eq!(listed, expected, "artists()");
    assert_eq!(facets, expected, "facet_artists()");
}

#[test]
fn artist_letters_and_track_order_group_by_sort_key() {
    let (lib, _dir) = scanned_library();
    let snap = lib.browse_ids(&Filter { grouped_by: "artist".into(), ..Default::default() }, TrackOrder::Artist).unwrap();
    let tracks = lib.tracks_by_ids(&snap.ids).unwrap();
    let artists: Vec<&str> = tracks.iter().map(|t| t.artist.as_str()).collect();
    assert_eq!(
        artists,
        vec![
            "50 Cent",
            "The Beatles",
            "The Beatles",
            "Bob Dylan",
            "David Bowie",
            "A Tribe Called Quest",
            "U2",
            "The Cure",
        ]
    );
    let letters = lib.letters(&snap.ids, "artist").unwrap();
    assert_eq!(
        letters,
        vec![
            ("#".into(), 0),
            ("B".into(), 1),
            ("T".into(), 5),
            ("U".into(), 6),
            ("Z".into(), 7),
        ]
    );
}
