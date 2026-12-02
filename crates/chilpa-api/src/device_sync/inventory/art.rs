//! The cover a player will show for each album folder: inside this computer's copied files, a
//! picture beside them, none, or unknown without reading the player.
use super::{Class, Item, Kind};
use crate::device_sync::UiError;
use chilpa_sync::Cancellation;
use std::collections::BTreeMap;
use std::path::Path;

pub(crate) fn picture(name: &str) -> bool {
    chilpa_sync::folder_picture(name)
}

pub(crate) fn parent(full: &str) -> String { full.rsplit_once('/').map_or(String::new(), |(folder, _)| folder.to_owned()) }

pub(crate) fn states(library: &Path, items: &[Item], cancel: &Cancellation) -> Result<BTreeMap<String, (&'static str, String)>, UiError> {
    states_with(library, items, cancel, |path| chilpa_tags::read(path).is_ok_and(|info| info.tags.pictures > 0))
}

/// `embedded` and `none` are known only for this computer's music, from its library; a picture
/// file is seen in the listing; anything else stays out (unknown).
pub(crate) fn states_with(library: &Path, items: &[Item], cancel: &Cancellation, has_picture: impl Fn(&Path) -> bool)
    -> Result<BTreeMap<String, (&'static str, String)>, UiError> {
    let mut folders: BTreeMap<String, (&'static str, String)> = BTreeMap::new();
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    for item in items {
        let folder = parent(&item.full);
        if item.kind == Kind::Cover || picture(item.path.filename()) { folders.insert(folder.clone(), ("file", String::new())); }
        if let (Kind::Media, Class::This, Some(key)) = (item.kind, item.class, &item.key) { keys.entry(folder).or_insert_with(|| key.clone()); }
    }
    if keys.is_empty() { return Ok(folders); }
    let opened = chilpa_library::Library::open_read_only(library).ok();
    for (folder, key) in keys {
        cancel.check().map_err(UiError::from)?;
        let found = opened.as_ref().and_then(|library| {
            let ids = library.export_track_ids(std::slice::from_ref(&key)).ok()?;
            let track = library.export_tracks(&ids).ok()?.pop()?;
            let artwork: Option<String> = library.connection().query_row(
                "SELECT coalesce((SELECT aw.path FROM album_artwork aw WHERE aw.album_id = a.id), a.artwork_path) \
                 FROM tracks t JOIN albums a ON a.id = t.album_id WHERE t.id = ?1", [track.id], |row| row.get(0)).ok().flatten();
            Some((track, artwork))
        });
        let art = found.as_ref().and_then(|(_, artwork)| artwork.as_deref()).and_then(|path| url::Url::from_file_path(path).ok()).map(String::from).unwrap_or_default();
        let state = match (folders.get(&folder).map(|(state, _)| *state), found.as_ref().and_then(|(track, _)| track.path.as_deref())) {
            (Some("file"), _) => "file",
            (_, Some(path)) if has_picture(Path::new(path)) => "embedded",
            (_, Some(_)) => "none",
            _ => continue,
        };
        folders.insert(folder, (state, if state == "none" { String::new() } else { art }));
    }
    Ok(folders)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::device_sync::inventory::{Class, Kind};

    fn item(full: &str, class: Class, kind: Kind, key: Option<&str>) -> Item {
        Item { full: full.into(), path: chilpa_sync::RelativePath::new(full).unwrap(), storage: false, size: 1, class, instance: String::new(), kind,
            title: String::new(), artist: String::new(), album: String::new(), duplicate: false, key: key.map(str::to_owned) }
    }

    #[test]
    fn a_folder_picture_is_what_the_player_reads() {
        let items = [item("M/F/1.flac", Class::Other, Kind::Media, None), item("M/F/front.jpg", Class::Other, Kind::Other, None),
            item("M/G/1.flac", Class::Other, Kind::Media, None), item("M/G/cover.jpg", Class::Other, Kind::Other, None),
            item("M/H/1.flac", Class::Other, Kind::Media, None), item("M/H/folder.jpg", Class::Other, Kind::Other, None),
            item("M/I/album.png", Class::Other, Kind::Other, None)];
        let states = states_with(Path::new("none"), &items, &Cancellation::default(), |_| false).unwrap();
        assert!(!states.contains_key("M/F"), "front.jpg is not a picture the player shows");
        assert!(!states.contains_key("M/I"), "album.png is not a picture the player shows");
        assert_eq!(states["M/G"].0, "file");
        assert_eq!(states["M/H"].0, "file");
    }

    #[test]
    fn a_folder_shows_the_cover_the_player_will_find() {
        let directory = tempfile::tempdir().unwrap();
        let library_path = directory.path().join("library.sqlite3");
        let library = chilpa_library::Library::open(&library_path).unwrap();
        let source = library.source_id("local", "default").unwrap();
        let art = directory.path().join("art.jpg");
        std::fs::write(&art, b"art").unwrap();
        library.connection().execute("INSERT INTO albums(id,title,artwork_path) VALUES (1,'R',?1)", [art.to_str().unwrap()]).unwrap();
        for (id, name) in [(1, "pictured.flac"), (2, "bare.flac")] {
            let file = directory.path().join(name);
            std::fs::write(&file, b"x").unwrap();
            library.connection().execute("INSERT INTO tracks(id,source_id,external_id,title,album_id,added_at) VALUES (?1,?2,?3,'T',1,1)",
                rusqlite::params![id, source, file.to_str().unwrap()]).unwrap();
        }
        let key = |id: i64| library.export_tracks(&[id]).unwrap().remove(0).key;
        let items = [item("M/A/1.flac", Class::This, Kind::Media, Some(&key(1))), item("M/B/1.flac", Class::This, Kind::Media, Some(&key(2))),
            item("M/C/1.flac", Class::Other, Kind::Media, None), item("M/C/Folder.jpg", Class::Other, Kind::Cover, None),
            item("M/D/1.flac", Class::Foreign, Kind::Media, None)];
        let states = states_with(&library_path, &items, &Cancellation::default(), |path| path.ends_with("pictured.flac")).unwrap();
        assert_eq!(states["M/A"].0, "embedded");
        assert!(states["M/A"].1.starts_with("file://"));
        assert_eq!(states["M/B"], ("none", String::new()));
        assert_eq!(states["M/C"].0, "file");
        assert!(!states.contains_key("M/D"), "a foreign folder without a picture is not known without reading the player");
    }
}
