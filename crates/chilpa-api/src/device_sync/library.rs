//! I name Library batches and resolve browser metadata on read-only worker snapshots.
use super::{
    catalog::{Catalog, Pick},
    failure,
    selection::OptionRow,
    UiError,
};
use chilpa_library::{ExportTrack, Filter, Library, TrackOrder};
use chilpa_sync::{Cancellation, MAX_ASSETS};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    path::Path,
};

pub(super) type Labels = HashMap<(String, String), (String, String, String)>;

pub(super) fn ids(library: &Library, pick: &Pick) -> Result<Vec<i64>, UiError> {
    let result = match pick {
        Pick::Episode { .. } => Ok(Vec::new()),
        Pick::Playlist { key, .. } => library.export_playlist(key).map(|(_, ids)| ids),
        Pick::Tracks { keys, .. } => library.export_track_ids(keys),
        Pick::Query { expression, .. } => {
            let filter = Filter {
                query: crate::library_query::read(expression).map_err(|e| {
                    failure(chilpa_i18n::mark("The device query cannot be read."), e)
                })?,
                ..Default::default()
            };
            library
                .browse_tracks(&filter, TrackOrder::Album, MAX_ASSETS + 1)
                .map(|rows| rows.into_iter().map(|r| r.id).collect())
        }
    };
    let mut ids = result.map_err(|e| {
        failure(
            chilpa_i18n::mark(
                "Some selected Library tracks are missing. I kept the device unchanged.",
            ),
            e,
        )
    })?;
    // A playlist and a choice of tracks name what the blacklist hides too; a
    // query reads the library's listings, which leave it out already.
    if !matches!(pick, Pick::Query { .. }) {
        let hidden = library.blacklist_hidden_tracks(&ids).unwrap_or_default();
        ids.retain(|id| !hidden.contains(id));
    }
    if ids.len() > MAX_ASSETS {
        return Err(failure(
            chilpa_i18n::mark("A device selection can contain at most 50,000 files and playlists."),
            "",
        ));
    }
    Ok(ids)
}

pub(super) fn tracks(
    path: &Path,
    pick: &Pick,
    cancel: &Cancellation,
) -> Result<Vec<ExportTrack>, UiError> {
    cancel.check().map_err(UiError::from)?;
    if let Pick::Episode { episode, .. } = pick { return Ok(vec![super::episodes::track(episode)]); }
    let library = Library::open_read_only(path).map_err(|e| {
        failure(
            chilpa_i18n::mark("I could not read this Library selection. Try again."),
            e,
        )
    })?;
    library.read_snapshot(|| {
        let ids = ids(&library, pick)?;
        cancel.check().map_err(UiError::from)?;
        let mut tracks = Vec::new();
        let mut bytes = 0usize;
        for chunk in ids.chunks(200) {
            cancel.check().map_err(UiError::from)?;
            let rows = library.export_tracks(chunk).map_err(|e| failure(chilpa_i18n::mark("Some selected Library tracks are missing. I kept the device unchanged."), e))?;
            for track in rows {
                bytes = bytes.saturating_add(track.key.len() + track.path.as_ref().map_or(0, String::len) + track.title.len() + track.artist.len() + track.album.len());
                if bytes > chilpa_sync::MAX_METADATA_BYTES { return Err(failure(chilpa_i18n::mark("This music view exceeds 50,000 files or 16 MiB of metadata."), "")); }
                tracks.push(track);
            }
        }
        Ok(tracks)
    }).map_err(|e| failure(chilpa_i18n::mark("I could not read this Library selection. Try again."), e))?
}

pub(super) fn describe(tracks: &[ExportTrack]) -> (String, String) {
    let albums: BTreeSet<_> = tracks
        .iter()
        .map(|t| (t.artist.as_str(), t.album.as_str()))
        .collect();
    let count = chilpa_i18n::tf(
        "{} track",
        "{} tracks",
        tracks.len() as i64,
        &[&tracks.len().to_string()],
    );
    let short = |value: &str| value.chars().take(160).collect::<String>();
    if let Some((artist, album)) = albums.first().filter(|_| albums.len() == 1) {
        let title = if !album.is_empty() {
            short(album)
        } else if tracks.len() == 1 {
            short(&tracks[0].title)
        } else {
            chilpa_i18n::t("Selected music")
        };
        return (
            title,
            [short(artist), count]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · "),
        );
    }
    let title = chilpa_i18n::tf(
        "{} album",
        "{} albums",
        albums.len() as i64,
        &[&albums.len().to_string()],
    );
    let names = albums
        .iter()
        .take(2)
        .map(|(_, name)| short(name))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" · ");
    (
        title,
        [names, count]
            .into_iter()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" · "),
    )
}

/// One card per album, in the order the albums came: a Library selection of
/// several albums shows each of them, not one card named for how many.
pub(super) fn batches(tracks: Vec<ExportTrack>) -> Vec<OptionRow> {
    let mut groups: Vec<Vec<ExportTrack>> = Vec::new();
    let mut at: HashMap<(String, String), usize> = HashMap::new();
    for track in tracks {
        let index = *at.entry((track.artist.clone(), track.album.clone())).or_insert_with(|| { groups.push(Vec::new()); groups.len() - 1 });
        groups[index].push(track);
    }
    groups.into_iter().map(batch).collect()
}

pub(super) fn batch(tracks: Vec<ExportTrack>) -> OptionRow {
    let (name, description) = describe(&tracks);
    let art = cover_url(&tracks);
    let keys: Vec<_> = tracks.into_iter().map(|t| t.key).collect();
    let digest = Sha256::digest(serde_json::to_vec(&keys).unwrap_or_default());
    let id = format!("tracks:{digest:x}");
    let pick = Pick::Tracks {
        id: id.clone(),
        name: name.clone(),
        keys,
    };
    OptionRow {
        id,
        name,
        description,
        checked: true,
        art,
        pick,
    }
}

/// The first cover among the tracks, as a file URL the window loads.
pub(super) fn cover_url(tracks: &[ExportTrack]) -> String {
    tracks.iter().find_map(|track| track.artwork.as_deref())
        .and_then(|path| url::Url::from_file_path(path).ok())
        .map(String::from)
        .unwrap_or_default()
}

/// I enrich legacy generic selections once per catalog load, without rewriting profiles.
pub(super) fn labels(
    path: &Path,
    catalog: &Catalog,
    cancel: &Cancellation,
) -> Result<Labels, UiError> {
    let mut labels = Labels::new();
    if !catalog
        .profiles
        .iter()
        .any(|p| p.picks.iter().any(|s| matches!(s, Pick::Tracks { .. })))
    {
        return Ok(labels);
    }
    let library = Library::open_read_only(path).map_err(|e| {
        failure(
            chilpa_i18n::mark("I could not read this Library selection. Try again."),
            e,
        )
    })?;
    library
        .read_snapshot(|| {
            for profile in &catalog.profiles {
                for pick in &profile.picks {
                    cancel.check().map_err(UiError::from)?;
                    if let Pick::Tracks { keys, .. } = pick {
                        // I keep a missing saved selection visible; opening it reports the specific failure.
                        if let Ok(tracks) = library
                            .export_track_ids(keys)
                            .and_then(|ids| library.export_tracks(&ids))
                        {
                            let (name, description) = describe(&tracks);
                            labels.insert((profile.id.clone(), pick.id().into()), (name, description, cover_url(&tracks)));
                        }
                    }
                }
            }
            Ok(labels)
        })
        .map_err(|e| {
            failure(
                chilpa_i18n::mark("I could not read this Library selection. Try again."),
                e,
            )
        })?
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    fn track(id: i64, album: &str, artwork: Option<&str>) -> ExportTrack {
        ExportTrack { id, key: format!("key-{id}"), path: None, title: format!("Song {id}"), artist: "Artist".into(), album: album.into(),
            number: id as u32, position: None, disc: 1, available: true, artwork: artwork.map(str::to_owned) }
    }

    #[test]
    fn a_batch_wears_the_first_cover_among_its_tracks() {
        let row = batch(vec![track(1, "Blue", None), track(2, "Blue", Some("/covers/blue.jpg")), track(3, "Blue", Some("/covers/other.jpg"))]);
        assert_eq!(row.art, "file:///covers/blue.jpg");
        assert_eq!(batch(vec![track(4, "Bare", None)]).art, "", "no cover leaves the card to its glyph");
        assert_eq!(cover_url(&[]), "");
    }

    #[test]
    fn a_selection_of_several_albums_gives_one_card_each_in_their_order() {
        let rows = batches(vec![track(1, "Blue", None), track(2, "Red", None), track(3, "Blue", None)]);
        let cards: Vec<_> = rows.iter().map(|row| match &row.pick {
            Pick::Tracks { name, keys, .. } => (name.as_str(), keys.clone()),
            other => panic!("not a track pick: {other:?}"),
        }).collect();
        assert_eq!(cards, [("Blue", vec!["key-1".to_string(), "key-3".to_string()]), ("Red", vec!["key-2".to_string()])]);
        assert_ne!(rows[0].id, rows[1].id);
    }

    #[test]
    fn a_device_never_gets_what_the_blacklist_hides() {
        use chilpa_library::store::blacklist::{BlacklistEntry, BlacklistKind};
        let directory = tempfile::tempdir().unwrap();
        let library = Library::open(&directory.path().join("library.sqlite3")).unwrap();
        let source = library.source_id("local", "default").unwrap();
        library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,artist,added_at) VALUES (1,?1,'/m/one.flac','One','Kept',1),(2,?1,'/m/two.flac','Two','Hidden',1)", [source]).unwrap();
        library.blacklist_add(&BlacklistEntry { kind: BlacklistKind::Artist, key: chilpa_library::store::blacklist::name_key("Hidden"),
            name: "Hidden".into(), artist: String::new(), artwork: String::new(), origin: String::new(), added_at: 1 }).unwrap();
        library.refresh_blacklist(&[]).unwrap();
        let key = |external: &str| serde_json::to_string(&("local", "default", external)).unwrap();
        let pick = Pick::Tracks { id: "chosen".into(), name: "Chosen".into(), keys: vec![key("/m/one.flac"), key("/m/two.flac")] };
        assert_eq!(ids(&library, &pick).unwrap(), [1]);
        library.set_blacklist_enabled(false).unwrap();
        library.refresh_blacklist(&[]).unwrap();
        assert_eq!(ids(&library, &pick).unwrap(), [1, 2], "off, the device gets the whole choice");
    }
}
