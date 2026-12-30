//! I deduplicate media bytes and preserve each playlist occurrence on a single SQLite snapshot.
use super::{catalog::Pick, failure, UiError};
use chilpa_library::{Filter, Library, TrackOrder};
use chilpa_sync::{Cancellation, Input, Playlist, MAX_ASSETS};
use serde::Serialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

/// A selection read for a sync: what goes to the device, and the selected
/// tracks that stay off it this time because their file is not at hand.
pub(crate) struct Resolved {
    pub inputs: Vec<Input>,
    pub playlists: Vec<Playlist>,
    pub wants: Vec<chilpa_device_sources::Want>,
    pub left_out: Vec<LeftOut>,
    /// The inputs that are songs of my servers, to be measured and brought.
    pub songs: super::servers::Songs,
}
pub(crate) struct LeftOut { pub key: String, pub title: String }

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct OptionRow {
    pub id: String,
    pub name: String,
    pub description: String,
    pub checked: bool,
    /// The cover a card shows, as a file URL; empty when the selection has none.
    pub art: String,
    #[serde(skip)]
    pub pick: Pick,
}
pub fn options(library: &Path) -> Result<Vec<OptionRow>, UiError> {
    let library = Library::open_read_only(library).map_err(|e| {
        failure(
            chilpa_i18n::mark("Open the Library before choosing music for a device."),
            e,
        )
    })?;
    let mut rows = Vec::new();
    for list in library.export_playlists().map_err(|e| {
        failure(
            chilpa_i18n::mark("I could not read the local playlists."),
            e,
        )
    })? {
        if rows.len() >= 2048 {
            return Err(failure(
                chilpa_i18n::mark("The device playlist picker can show at most 2,048 playlists."),
                "",
            ));
        }
        let id = format!("playlist:{}", list.key);
        rows.push(OptionRow {
            id: id.clone(),
            name: list.name.clone(),
            description: chilpa_i18n::tf(
                "{} track",
                "{} tracks",
                list.tracks as i64,
                &[&list.tracks.to_string()],
            ),
            checked: false,
            art: String::new(),
            pick: Pick::Playlist {
                id,
                name: list.name,
                key: list.key,
            },
        });
    }
    for query in chilpa_saved_queries::catalog::list()
        .map_err(|e| failure(chilpa_i18n::mark("I could not read the saved queries."), e))?
        .entries
    {
        let id = format!("query:{}", query.id);
        rows.push(OptionRow {
            id: id.clone(),
            name: query.name.clone(),
            description: query.expression.clone(),
            checked: false,
            art: String::new(),
            pick: Pick::Query {
                id,
                name: query.name,
                expression: query.expression,
            },
        });
    }
    Ok(rows)
}
pub fn resolve_with_progress(path: &Path, picks: &[Pick], cancel: &Cancellation,
    progress: &mut (dyn FnMut(chilpa_sync::ReviewProgress) + Send)) -> Result<Resolved, UiError> {
    if picks.iter().all(|pick| matches!(pick, Pick::Episode { .. })) {
        return Ok(Resolved { inputs: Vec::new(), playlists: Vec::new(), wants: Vec::new(), left_out: Vec::new(), songs: Default::default() });
    }
    let library = Library::open_read_only(path).map_err(|e| {
        failure(
            chilpa_i18n::mark("I could not read the Library for device sync."),
            e,
        )
    })?;
    library.read_snapshot(|| {
        let mut selected=BTreeSet::new(); let mut lists=Vec::new();
        for (index, pick) in picks.iter().enumerate() {
            progress(chilpa_sync::ReviewProgress { stage:"selection", completed:index, total:picks.len(), current_path:pick.name().into(), selected_bytes:0 });
            cancel.check().map_err(UiError::from)?;
            let (id,name,ids)=match pick {
                Pick::Episode { .. } => continue,
                Pick::Playlist{id,key,..}=>{let(name,ids)=library.export_playlist(key).map_err(|e|failure(chilpa_i18n::mark("A selected playlist or one of its tracks is missing. I kept the device unchanged."),e))?;(id.clone(),name,ids)}
                Pick::Query{id,name,expression}=>{
                    let filter=Filter{query:chilpa_saved_queries::read(expression).map_err(|e|failure(chilpa_i18n::mark("The device query cannot be read."),e))?,..Default::default()};
                    let tracks=library.browse_tracks(&filter,TrackOrder::Album,MAX_ASSETS+1).map_err(|e|failure(chilpa_i18n::mark("I could not resolve the device query."),e))?;
                    (id.clone(),name.clone(),tracks.into_iter().map(|t|t.id).collect())
                }
                Pick::Tracks{id,name,keys}=>(id.clone(),name.clone(),library.export_track_ids(keys).map_err(|e|failure(chilpa_i18n::mark("Some selected Library tracks are missing. I kept the device unchanged."),e))?),
            };
            if ids.len()>MAX_ASSETS {return Err(failure(chilpa_i18n::mark("A device selection can contain at most 50,000 files and playlists."),""));}
            selected.extend(ids.iter().copied());
            if matches!(pick, Pick::Playlist { .. }) { lists.push((id,name,ids)); }
            if selected.len()+lists.len()>MAX_ASSETS {return Err(failure(chilpa_i18n::mark("A device selection can contain at most 50,000 files and playlists."),""));}
        }
        let ids:Vec<_>=selected.into_iter().collect();
        let tracks=library.export_tracks(&ids).map_err(|e|failure(chilpa_i18n::mark("Some selected Library tracks are missing. I kept the device unchanged."),e))?;
        let mut inputs=Vec::with_capacity(tracks.len());let mut keys=BTreeMap::new();let mut left_out=Vec::new();
        let total = tracks.len();
        let mut songs = super::servers::Songs::new();
        let mut on_servers = BTreeMap::new();
        let without_file: Vec<i64> = tracks.iter().filter(|track| track.path.is_none()).map(|track| track.id).collect();
        for chunk in without_file.chunks(500) {
            cancel.check().map_err(UiError::from)?;
            on_servers.extend(library.offline_selection("tracks", chunk).map_err(|e|failure(chilpa_i18n::mark("I could not read this Library selection. Try again."),e))?.into_iter().map(|song| (song.id, song)));
        }
        // The lowest-numbered file of each album folder decides whether it needs a cover.
        let mut wants: BTreeMap<(String, String), (u32, PathBuf, Option<PathBuf>)> = BTreeMap::new();
        for (index, track) in tracks.into_iter().enumerate() {
            progress(chilpa_sync::ReviewProgress { stage:"selection_files", completed:index, total, current_path:track.title.clone(), selected_bytes:0 });
            cancel.check().map_err(UiError::from)?;
            // A track with no file at hand stays off the device this time; the rest goes on. One
            // inside a disc image goes as a DSF of its own, made as it is copied.
            // A song of my servers has no file here at all: it is brought once the review is approved.
            let song = on_servers.remove(&track.id);
            let Some(path)=track.path.clone().or_else(|| image_track(&track.key)).filter(|path|track.available && is_at_hand(path))
                .or_else(|| song.is_some().then(String::new)) else {
                left_out.push(LeftOut{key:track.key,title:track.title});
                continue;
            };
            keys.insert(track.id,track.key.clone());
            if let Some(song) = song { songs.insert(track.key.clone(), song); }
            let album = if track.disc>1 {format!("{} - Disc {}",track.album,track.disc)} else {track.album};
            let first = wants.entry((track.artist.clone(), album.clone())).or_insert((u32::MAX, PathBuf::new(), None));
            if track.number < first.0 { *first = (track.number, PathBuf::from(&path), track.artwork.map(PathBuf::from)); }
            inputs.push(Input{id:track.key,source:PathBuf::from(path),artist:track.artist,album,title:track.title,track_number:track.number,position:track.position});
        }
        let mut playlists=Vec::with_capacity(lists.len());
        for(id,name,ids) in lists {
            // A member left out this time is not in the list the device gets.
            let tracks=ids.iter().filter_map(|id|keys.get(id).cloned()).collect();
            playlists.push(Playlist{id,name,tracks});
        }
        let wants=wants.into_iter().map(|((artist, album), (_, first, artwork))| chilpa_device_sources::Want { artist, album, first, artwork }).collect();
        Ok(Resolved { inputs, playlists, wants, left_out, songs })
    }).map_err(|e|failure(chilpa_i18n::mark("I could not read this Library selection. Try again."),e))?
}

/// The `sacd:<image>#<number>` of a Library track inside a disc image.
fn image_track(key: &str) -> Option<String> {
    let (provider, _, external): (String, String, String) = serde_json::from_str(key).ok()?;
    (provider == "local" && chilpa_core::sacd_tracks::parse(Path::new(&external)).is_some()).then_some(external)
}

fn is_at_hand(path: &str) -> bool {
    match chilpa_core::sacd_tracks::parse(Path::new(path)) {
        Some((image, _)) => image.is_file(),
        None => Path::new(path).is_file(),
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_track_of_a_cue_sheet_is_left_out_and_never_sent_as_the_whole_file() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::open(&path).unwrap();
        let source = library.source_id("local", "default").unwrap();
        let (audio, sheet) = (directory.path().join("image.flac"), directory.path().join("image.cue"));
        std::fs::write(&audio, b"audio").unwrap();
        std::fs::write(&sheet, b"cue").unwrap();
        let track = chilpa_core::cue_tracks::path_of(&sheet, 1).display().to_string();
        library.connection().execute_batch("INSERT INTO albums(id,title) VALUES (7,'Album')").unwrap();
        library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,disc_number,track_number,present,added_at) VALUES (1,?1,?2,'Cut',7,1,1,1,1)",
            rusqlite::params![source, track]).unwrap();
        drop(library);
        let key = serde_json::to_string(&("local", "default", track.as_str())).unwrap();
        let picks = [Pick::Tracks { id: "tracks:x".into(), name: "Album".into(), keys: vec![key.clone()] }];
        let resolved = resolve_with_progress(&path, &picks, &Cancellation::default(), &mut |_| ()).unwrap();
        assert!(resolved.inputs.is_empty(), "no copy of the shared file goes out as this track");
        assert_eq!(resolved.left_out.iter().map(|track| (track.key.as_str(), track.title.as_str())).collect::<Vec<_>>(), [(key.as_str(), "Cut")]);
    }

    #[test]
    fn a_track_with_no_file_at_hand_is_left_out_and_the_rest_goes_on() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::open(&path).unwrap();
        let source = library.source_id("local", "default").unwrap();
        let (here, gone) = (directory.path().join("here.flac"), directory.path().join("gone.flac"));
        std::fs::write(&here, b"audio").unwrap();
        library.connection().execute_batch("INSERT INTO albums(id,title) VALUES (7,'Album')").unwrap();
        library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,disc_number,track_number,present,added_at) VALUES (1,?1,?2,'Here',7,1,1,1,1),(2,?1,?3,'Gone',7,1,2,1,1)",
            rusqlite::params![source, here.to_str().unwrap(), gone.to_str().unwrap()]).unwrap();
        drop(library);
        let key = |file: &Path| serde_json::to_string(&("local", "default", file.to_str().unwrap())).unwrap();
        let picks = [Pick::Tracks { id: "tracks:x".into(), name: "Album".into(), keys: vec![key(&here), key(&gone)] }];
        let resolved = resolve_with_progress(&path, &picks, &Cancellation::default(), &mut |_| ()).unwrap();
        assert_eq!(resolved.inputs.iter().map(|input| input.title.as_str()).collect::<Vec<_>>(), ["Here"]);
        assert_eq!(resolved.left_out.iter().map(|track| (track.key.as_str(), track.title.as_str())).collect::<Vec<_>>(), [(key(&gone).as_str(), "Gone")]);
    }

    #[test]
    fn a_track_numbered_by_side_goes_with_the_place_its_sleeve_gives() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("library.sqlite3");
        let library = Library::open(&path).unwrap();
        let source = library.source_id("local", "default").unwrap();
        let (side, plain) = (directory.path().join("side.flac"), directory.path().join("plain.flac"));
        std::fs::write(&side, b"audio").unwrap();
        std::fs::write(&plain, b"audio").unwrap();
        library.connection().execute_batch("INSERT INTO albums(id,title) VALUES (7,'Album')").unwrap();
        library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,disc_number,track_number,position,present,added_at) VALUES (1,?1,?2,'Side',7,1,101,'A1',1,1),(2,?1,?3,'Plain',7,1,3,NULL,1,1)",
            rusqlite::params![source, side.to_str().unwrap(), plain.to_str().unwrap()]).unwrap();
        drop(library);
        let key = |file: &Path| serde_json::to_string(&("local", "default", file.to_str().unwrap())).unwrap();
        let picks = [Pick::Tracks { id: "tracks:x".into(), name: "Album".into(), keys: vec![key(&side), key(&plain)] }];
        let resolved = resolve_with_progress(&path, &picks, &Cancellation::default(), &mut |_| ()).unwrap();
        let mut sent: Vec<_> = resolved.inputs.iter().map(|input| (input.title.as_str(), input.track_number, input.position.as_deref())).collect();
        sent.sort();
        assert_eq!(sent, [("Plain", 3, None), ("Side", 101, Some("A1"))]);
    }
}
