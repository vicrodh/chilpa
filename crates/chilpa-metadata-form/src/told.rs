//! What the library is told once a save landed.

use crate::draft::{Cell, Draft, Row};
use crate::fields;
use chilpa_library::sidecar::split;
use chilpa_library::{AlbumEdit, Put, TrackEdit};

/// What the library is told, for the tracks a save reached.
///
/// One edit for each record the form holds: in a join each leaves its own.
pub fn edits(draft: &Draft, reached: &[i64], cover: &str) -> Vec<AlbumEdit> {
    draft.members.iter().filter_map(|member| {
        let reached: Vec<i64> = member.tracks.iter().filter(|id| reached.contains(id)).copied().collect();
        (!reached.is_empty()).then(|| told(draft, member.album, &reached, cover))
    }).collect()
}

/// What is said of the tracks of one of its records.
fn told(draft: &Draft, album_id: i64, reached: &[i64], cover: &str) -> AlbumEdit {
    let went = |cell: &Cell| cell.materializes();
    let set = |cell: &Cell| if went(cell) { Put::Set(cell.now.clone()) } else { Put::Keep };
    let number = |cell: &Cell| if went(cell) { Put::Set(cell.now.parse::<u16>().ok()) } else { Put::Keep };
    let track_cell = |row: &Row, name: &str| row.cells[fields::track(name).unwrap_or(0)].clone();

    let genres = draft.album_cell("genres");
    let date = draft.album_cell("date");
    let label = draft.album_cell("label");
    let tracks = draft
        .rows
        .iter()
        .filter(|row| reached.contains(&row.track.id))
        .map(|row| {
            let recording = track_cell(row, "musicbrainz_recording_id");
            let artists = track_cell(row, "artists");
            let composers = track_cell(row, "composers");
            let explicit = track_cell(row, "explicit");
            TrackEdit {
                id: row.track.id,
                title: set(&track_cell(row, "title")),
                artist: set(&track_cell(row, "artist_credit")),
                artists: if went(&artists) { Put::Set(split(&artists.now)) } else { Put::Keep },
                track_number: number(&track_cell(row, "track_number")),
                disc_number: number(&track_cell(row, "disc_number")),
                disc_subtitle: set(&track_cell(row, "disc_subtitle")),
                work: set(&track_cell(row, "work")),
                recording_mbid: if went(&recording) { Put::Set((!recording.now.is_empty()).then(|| recording.now.clone())) } else { Put::Keep },
                genres: if went(genres) { Put::Set(split(&genres.now)) } else { Put::Keep },
                composers: if went(&composers) { Put::Set(split(&composers.now)) } else { Put::Keep },
                explicit: if went(&explicit) { Put::Set(explicit.now.parse::<bool>().ok()) } else { Put::Keep },
            }
        })
        .collect();
    AlbumEdit {
        album_id,
        title: draft.album_cell("title").now.clone(),
        album_artist: draft.album_cell("album_artist").now.clone(),
        year: if went(date) { Put::Set(fields::year_of(&date.now)) } else { Put::Keep },
        label: if went(label) { Put::Set((!label.now.trim().is_empty()).then(|| label.now.trim().to_string())) } else { Put::Keep },
        artwork: if cover.is_empty() { Put::Keep } else { Put::Set(cover.to_string()) },
        tracks,
    }
}
