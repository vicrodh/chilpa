//! I convert the facade rows into the shared track roles.
use crate::{app, format};
use cxx_qt_lib::{QString, QVariant};

pub fn header(header: &chilpa_api::GroupHeader, role: i32) -> QVariant {
    match role - 256 {
        0 => QVariant::from(&if header.rule { 3i32 } else if header.record { 2i32 } else { 1i32 }),
        3 => QVariant::from(&QString::from(&header.artist)),
        11 => QVariant::from(&QString::from(&header.label)),
        12 => QVariant::from(&QString::from(&header.meta)),
        13 => QVariant::from(&0i64),
        15 => QVariant::from(&format::art_url(&header.art)),
        16 => QVariant::from(&true),
        21 => QVariant::from(&header.work),
        22 => QVariant::from(&QString::from(&header.composer)),
        23 => QVariant::from(&QString::from(&header.composer_target)),
        32 => QVariant::from(&i32::from(header.depth)),
        _ => QVariant::default(),
    }
}

/// A snapshot slot whose identity disappeared keeps the track role types so
/// a recycled QML delegate cannot retain values from its previous row.
pub fn missing(role: i32) -> QVariant {
    let text = || QVariant::from(&QString::default());
    match role - 256 {
        0 | 1 | 6 | 8 | 29 | 32 => QVariant::from(&0i32),
        9 | 10 | 16 | 21 | 24 | 26 => QVariant::from(&false),
        13 | 14 | 30 => QVariant::from(&0i64),
        15 => QVariant::from(&format::art_url("")),
        2..=5 | 7 | 11 | 12 | 17..=20 | 22 | 23 | 25 | 27 | 28 | 31 => text(),
        _ => QVariant::default(),
    }
}

/// `position` is the side and place shown for the number, "A1"; empty where
/// the list numbers its rows itself.
pub fn track(track: &chilpa_api::TrackRow, role: i32, number: i32, position: &str, playing: bool, selected: bool, group: &str) -> QVariant {
    let text = |s: &str| QVariant::from(&QString::from(s));
    match role - 256 {
        0 => QVariant::from(&0i32),
        1 => QVariant::from(&number),
        2 => text(&track.title),
        3 => text(&track.artist),
        4 => text(&track.album),
        5 => text(&format::clock(track.duration_ms)),
        6 => QVariant::from(&(track.plays as i32)),
        7 => { app::with(|api| api.request_track_quality(track.id, &track.path)); text(&track.quality.short()) },
        8 => QVariant::from(&track.quality.tier.rank()),
        9 => QVariant::from(&playing),
        10 => QVariant::from(&selected),
        13 => QVariant::from(&track.id),
        14 => QVariant::from(&track.album_id),
        15 => {
            let url = format::art_url(&track.artwork_path);
            QVariant::from(&url)
        }
        16 => QVariant::from(&track.available),
        17 => text(&chilpa_api::group_of(group, track)),
        18 => text(&app::with(|api| api.track_source_name(&track.path))),
        19 => text(&app::with(|api| api.track_source_badge(&track.path))),
        20 => text(&track.composer),
        24 => QVariant::from(&track.explicit.unwrap_or(false)),
        25 => text(&track.credits.as_ref().map(|c| c.document().to_string()).unwrap_or_default()),
        26 => QVariant::from(&track.ai_generated.unwrap_or(false)),
        27 => text(&track.quality.format),
        29 => QVariant::from(&i32::from(track.bit_depth.unwrap_or(0))),
        30 => QVariant::from(&i64::from(track.quality.rate_hz.unwrap_or(0))),
        31 => text(position),
        32 => QVariant::from(&0i32),
        28 => {
            let short = track.quality.short();
            let detail = short.strip_prefix(&track.quality.format).unwrap_or(&short).trim();
            if track.quality.tier.rank() == 4 { text(&short) }
            else if let Some(kbps) = track.quality.kbps { text(&format!("{kbps} kbps")) }
            else if !detail.is_empty() { text(detail) }
            else { text(&app::t(match track.quality.tier.rank() { 1 => "Lossy", 2 => "Lossless", 3 => "Hi-Res", _ => "Unknown" })) }
        },
        _ => QVariant::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 33 roles the track list publishes, from `Qt::UserRole`.
    const ROLES: i32 = 33;

    #[test]
    fn a_missing_row_publishes_a_typed_empty_value_for_every_role() {
        for role in 256..256 + ROLES {
            assert!(missing(role).is_valid(), "role {} of a missing row has no value, so a recycled delegate keeps the old one", role - 256);
        }
        let text = QVariant::from(&QString::default());
        assert!(missing(256 + 13) == QVariant::from(&0i64), "a missing row names no track");
        for role in [9, 10, 16] {
            assert!(missing(256 + role) == QVariant::from(&false), "a missing row is neither playing, selected nor available (role {role})");
        }
        for role in [2, 3, 4, 5] {
            assert!(missing(256 + role) == text, "a missing row shows no text (role {role})");
        }
    }
}
