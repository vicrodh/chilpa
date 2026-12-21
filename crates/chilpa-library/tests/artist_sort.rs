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

/// One record of one track, in its own folder: `sort` is written as both
/// ARTISTSORT and ALBUMARTISTSORT when given.
fn record(root: &Path, artist: &str, album: &str, year: &str, sort: Option<&str>) {
    let folder = format!("{artist}-{album}").replace(['/', ' '], "_");
    let mut tags = vec![("TITLE", album), ("ARTIST", artist), ("ALBUMARTIST", artist), ("ALBUM", album), ("DATE", year), ("TRACKNUMBER", "1")];
    if let Some(sort) = sort {
        tags.push(("ARTISTSORT", sort));
        tags.push(("ALBUMARTISTSORT", sort));
    }
    write_flac(&root.join(folder).join("01.flac"), &tags);
}

fn scanned(records: &[(&str, &str, &str, Option<&str>)]) -> (Library, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    for (artist, album, year, sort) in records {
        record(dir.path(), artist, album, year, *sort);
    }
    let lib = Library::in_memory().unwrap();
    assert_eq!(scan_root(&lib, dir.path()).unwrap().read, records.len());
    (lib, dir)
}

/// The order every view gives the artists of a library: the album grid
/// (by record), Tracks by artist (by track), the Artists page in both roles,
/// the paged list, the artists column, and the A-Z bar over Tracks.
struct Views {
    grid: Vec<(String, String)>,
    tracks: Vec<String>,
    artists: Vec<Vec<String>>,
    letters: Vec<(String, usize)>,
}

fn views(lib: &Library) -> Views {
    let grid = lib.albums_sorted(AlbumSort::Artist, 100, 0).unwrap().into_iter().map(|(a, _)| (a.album_artist, a.title)).collect();
    let snapshot = lib.browse_ids(&Filter::default(), TrackOrder::Artist).unwrap();
    let tracks = lib.tracks_by_ids(&snapshot.ids).unwrap().into_iter().map(|t| t.title).collect();
    let artists = vec![
        lib.artists_by_role(ArtistRole::Album).unwrap().into_iter().map(|a| a.name).collect(),
        lib.artists_by_role(ArtistRole::Any).unwrap().into_iter().map(|a| a.name).collect(),
        lib.artists(100, 0).unwrap().into_iter().map(|a| a.name).collect(),
        lib.facet_artists(&Filter::default()).unwrap().into_iter().map(|f| f.label).collect(),
    ];
    let letters = lib.letters(&snapshot.ids, "artist").unwrap();
    Views { grid, tracks, artists, letters }
}

fn pairs(list: &[(&str, &str)]) -> Vec<(String, String)> {
    list.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|name| name.to_string()).collect()
}

fn assert_artists(views: &Views, expected: &[&str]) {
    for (at, listed) in views.artists.iter().enumerate() {
        assert_eq!(listed, &names(expected), "artist list {at} (by album role, any role, paged, column)");
    }
}

#[test]
fn an_artist_with_tagged_and_untagged_files_is_one_group_in_every_view() {
    let (lib, _dir) = scanned(&[
        ("Bob Dylan", "Blonde on Blonde", "1966", None),
        ("David Bowie", "Heroes", "1977", Some("Bowie, David")),
        ("David Bowie", "Station to Station", "1976", None),
        ("Bowling for Soup", "Drunk Enough", "2006", None),
        ("Dave Brubeck", "Time Out", "1959", None),
    ]);
    let views = views(&lib);
    assert_eq!(
        views.grid,
        pairs(&[
            ("Bob Dylan", "Blonde on Blonde"),
            ("David Bowie", "Station to Station"),
            ("David Bowie", "Heroes"),
            ("Bowling for Soup", "Drunk Enough"),
            ("Dave Brubeck", "Time Out"),
        ])
    );
    assert_eq!(views.tracks, names(&["Blonde on Blonde", "Station to Station", "Heroes", "Drunk Enough", "Time Out"]));
    assert_artists(&views, &["Bob Dylan", "David Bowie", "Bowling for Soup", "Dave Brubeck"]);
    assert_eq!(views.letters, vec![("B".into(), 0), ("D".into(), 4)]);
}

#[test]
fn a_band_tagged_by_half_its_files_sorts_by_its_tag_and_namesakes_by_the_rule() {
    let (lib, _dir) = scanned(&[
        ("The Beatles", "Abbey Road", "1969", Some("Beatles, The")),
        ("The Beatles", "Rubber Soul", "1965", None),
        ("Beatles", "Bootleg", "1970", None),
        ("Beatles Tribute", "Yesterday Again", "2001", None),
    ]);
    let views = views(&lib);
    assert_eq!(
        views.grid,
        pairs(&[
            ("Beatles", "Bootleg"),
            ("Beatles Tribute", "Yesterday Again"),
            ("The Beatles", "Rubber Soul"),
            ("The Beatles", "Abbey Road"),
        ])
    );
    assert_artists(&views, &["Beatles", "Beatles Tribute", "The Beatles"]);
    assert_eq!(views.letters, vec![("B".into(), 0)]);
}

#[test]
fn a_spanish_artist_tagged_by_half_its_files_files_under_its_sort_tag() {
    let (lib, _dir) = scanned(&[
        ("Los Bunkers", "Velvet Dog", "2005", Some("Bunkers, Los")),
        ("Los Bunkers", "Free Music", "2010", None),
        ("Lorde", "Melodrama", "2017", None),
        ("Bunbury", "Flamingos", "2002", None),
    ]);
    let views = views(&lib);
    assert_eq!(
        views.grid,
        pairs(&[("Bunbury", "Flamingos"), ("Los Bunkers", "Velvet Dog"), ("Los Bunkers", "Free Music"), ("Lorde", "Melodrama")])
    );
    assert_eq!(views.tracks, names(&["Flamingos", "Velvet Dog", "Free Music", "Melodrama"]));
    assert_artists(&views, &["Bunbury", "Los Bunkers", "Lorde"]);
    assert_eq!(views.letters, vec![("B".into(), 0), ("L".into(), 3)]);
}

#[test]
fn artists_count_up_and_file_accents_with_their_letter() {
    let (lib, _dir) = scanned(&[
        ("10cc", "Sheet Music", "1974", None),
        ("2 Unlimited", "Get Ready", "1992", None),
        ("The 1975", "The 1975", "2013", None),
        ("Ñu", "Fuego", "1987", None),
        ("Oso", "Oso", "2000", None),
        ("Nube", "Nube", "2001", None),
    ]);
    let views = views(&lib);
    assert_eq!(
        views.grid,
        pairs(&[("2 Unlimited", "Get Ready"), ("10cc", "Sheet Music"), ("The 1975", "The 1975"), ("Ñu", "Fuego"), ("Nube", "Nube"), ("Oso", "Oso")])
    );
    assert_artists(&views, &["2 Unlimited", "10cc", "The 1975", "Ñu", "Nube", "Oso"]);
    assert_eq!(views.letters, vec![("#".into(), 0), ("N".into(), 3), ("O".into(), 5)]);
}

#[test]
fn titles_count_up_and_file_accents_with_their_letter() {
    let (lib, _dir) = scanned(&[
        ("Band", "Zoo", "2000", None),
        ("Band", "Ángel", "2001", None),
        ("Band", "Azul", "2002", None),
        ("Band", "Volume 10", "2003", None),
        ("Band", "Volume 2", "2004", None),
    ]);
    let titles: Vec<String> = lib.albums_sorted(AlbumSort::Title, 100, 0).unwrap().into_iter().map(|(a, _)| a.title).collect();
    assert_eq!(titles, names(&["Ángel", "Azul", "Volume 2", "Volume 10", "Zoo"]), "the grid by title");
    let snapshot = lib.browse_ids(&Filter::default(), TrackOrder::from_name("title")).unwrap();
    let tracks: Vec<String> = lib.tracks_by_ids(&snapshot.ids).unwrap().into_iter().map(|t| t.title).collect();
    assert_eq!(tracks, names(&["Ángel", "Azul", "Volume 2", "Volume 10", "Zoo"]), "Tracks by title");
    assert_eq!(lib.letters(&snapshot.ids, "title").unwrap(), vec![("A".into(), 0), ("V".into(), 2), ("Z".into(), 4)]);
}

/// A FLAC with sound, as the tag writer wants one, carrying `tags`.
fn sounding(path: &Path, tags: &[(&str, &str)]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut ffmpeg = std::process::Command::new("ffmpeg");
    ffmpeg.args(["-y", "-loglevel", "error", "-f", "lavfi", "-i", "sine=frequency=440:duration=1", "-c:a", "flac"]);
    for (key, value) in tags {
        ffmpeg.arg("-metadata").arg(format!("{key}={value}"));
    }
    assert!(ffmpeg.arg(path).status().is_ok_and(|status| status.success()), "this test needs ffmpeg to make a FLAC the writer opens");
}

/// A rename in the editor takes the sort tag the old name had out of the
/// file: a rescan does not bring it back.
#[test]
fn an_artist_renamed_in_the_editor_does_not_keep_its_old_sort_tag() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("David_Bowie-Heroes/01.flac");
    sounding(&file, &[("TITLE", "Heroes"), ("ARTIST", "David Bowie"), ("ALBUMARTIST", "David Bowie"), ("ALBUM", "Heroes"), ("DATE", "1977"),
        ("TRACKNUMBER", "1"), ("ARTISTSORT", "Bowie, David"), ("ALBUMARTISTSORT", "Bowie, David")]);
    record(dir.path(), "Yes", "Fragile", "1971", None);
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, dir.path()).unwrap();
    assert_eq!(views(&lib).letters, vec![("B".into(), 0), ("Y".into(), 1)], "filed by the tag first");
    let mut changes = chilpa_tags::edit::FileChanges::none(file.clone());
    changes.artist_credit = chilpa_tags::edit::Change::Set("Ziggy Stardust".into());
    changes.album_artist = chilpa_tags::edit::Change::Set("Ziggy Stardust".into());
    chilpa_tags::edit::stage(&[changes], Default::default(), &mut |_, _| {}).unwrap().commit().unwrap();
    let tags = chilpa_tags::tags_only(&file).unwrap();
    assert_eq!((tags.artist_sort, tags.album_artist_sort), (None, None), "the file keeps no sort tag of the old name");
    scan_root(&lib, dir.path()).unwrap();
    let views = views(&lib);
    assert_eq!(views.grid, pairs(&[("Yes", "Fragile"), ("Ziggy Stardust", "Heroes")]));
    assert_eq!(views.letters, vec![("Y".into(), 0), ("Z".into(), 1)]);
}

/// A sidecar that renames an artist sets aside the sort tags the files
/// carry for the old name.
#[test]
fn an_artist_renamed_by_a_sidecar_does_not_sort_by_the_file_s_tag() {
    use chilpa_library::sidecar::{store, Home, Override, Sidecar};
    let dir = tempfile::tempdir().unwrap();
    record(dir.path(), "David Bowie", "Heroes", "1977", Some("Bowie, David"));
    record(dir.path(), "Yes", "Fragile", "1971", None);
    let file = dir.path().join("David_Bowie-Heroes/01.flac");
    let mut sidecar = Sidecar::new(1);
    sidecar.album.album_artist = Override::Value("Ziggy Stardust".into());
    sidecar.track_mut("01.flac").artist_credit = Override::Value("Ziggy Stardust".into());
    store(&Home::of(&file.to_string_lossy(), None), &sidecar, 1).unwrap();
    let lib = Library::in_memory().unwrap();
    scan_root(&lib, dir.path()).unwrap();
    let views = views(&lib);
    assert_eq!(views.grid, pairs(&[("Yes", "Fragile"), ("Ziggy Stardust", "Heroes")]));
    assert_eq!(views.tracks, names(&["Fragile", "Heroes"]));
    assert_artists(&views, &["Yes", "Ziggy Stardust"]);
}

/// The same artist on this machine and on a server is one artist: one key,
/// one group, whichever side carries the tag.
#[test]
fn an_artist_on_disk_and_on_a_server_sorts_by_one_key() {
    use chilpa_library::{NewServer, ServerTrack};
    let (lib, _dir) = scanned(&[("The Beatles", "Abbey Road", "1969", Some("Beatles, The")), ("Beatles Tribute", "Yesterday Again", "2001", None)]);
    let server = lib.add_server(&NewServer { provider: "subsonic".into(), instance: "home".into(), label: "Home".into(), ..NewServer::default() }).unwrap();
    let generation = lib.begin_server_sync(server).unwrap();
    let track = ServerTrack {
        external_id: "let-it-be-1".into(),
        title: "Let It Be".into(),
        artist: "The Beatles".into(),
        album: "Let It Be".into(),
        album_artist: "The Beatles".into(),
        album_key: "let-it-be".into(),
        year: Some(1970),
        track_number: Some(1),
        duration_ms: 1000,
        ..ServerTrack::default()
    };
    lib.save_server_tracks(server, generation, &[track]).unwrap();
    let views = views(&lib);
    assert_eq!(views.grid, pairs(&[("Beatles Tribute", "Yesterday Again"), ("The Beatles", "Abbey Road"), ("The Beatles", "Let It Be")]));
    assert_eq!(views.tracks, names(&["Yesterday Again", "Abbey Road", "Let It Be"]));
    assert_artists(&views, &["Beatles Tribute", "The Beatles"]);
}
