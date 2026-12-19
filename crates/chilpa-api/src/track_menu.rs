//! Track actions and their context rules, shared by thin frontends.
use chilpa_i18n as i18n;
use serde_json::{json, Value};

#[derive(Default)]
pub struct TrackMenuContext {
    pub count: usize,
    pub queued: bool,
    pub editable: bool,
    pub move_up: bool,
    pub move_down: bool,
    pub album: bool,
    pub artist: bool,
    /// The artists its credit names, when it names several.
    pub artists: Vec<String>,
    pub folder: bool,
    pub metadata: bool,
    /// None of the chosen tracks can be played now (ADR-017).
    pub unavailable: bool,
    /// A track whose metadata comes from a source catalog.
    pub remote: bool,
    pub server_delete: bool,
    /// The track can seed a mix: it plays now and more like it follows.
    pub mix: bool,
    /// The one track "Track info" opens on: the path that names it and the
    /// title its row shows. Without it, or for several, there is no entry.
    pub about: Option<(String, String)>,
}

/// What is known of the one track, read where it lives; nothing plays.
fn about_entry(context: &TrackMenuContext) -> Option<Value> {
    let (path, title) = context.about.as_ref().filter(|(path, _)| context.count == 1 && !path.is_empty())?;
    Some(json!({"act": "info", "text": i18n::t(i18n::mark("Track info")), "path": path, "title": title}))
}

pub fn track_menu(context: TrackMenuContext) -> Vec<Value> {
    track_menu_with(context, crate::library_protection::Protection::kept())
}

/// The menu under a given protection: what it refuses stays, greyed out.
pub(crate) fn track_menu_with(context: TrackMenuContext, protection: crate::library_protection::Protection) -> Vec<Value> {
    if context.count == 0 {
        return Vec::new();
    }
    // What cannot be played now offers only what is known of it, which is
    // how a missing file is traced back to where it came from, and leaving
    // a list of mine (ADR-017).
    if context.unavailable {
        let mut entries: Vec<Value> = about_entry(&context).into_iter().collect();
        if context.editable {
            if !entries.is_empty() { entries.push(json!({"separator": true})); }
            entries.push(json!({"act": "remove", "text": i18n::t(i18n::mark("Remove from playlist"))}));
        }
        return entries;
    }
    let mut entries = Vec::new();
    if context.count > 1 {
        entries.push(json!({"text": i18n::tf("{} track", "{} tracks", context.count as i64, &[&context.count.to_string()]), "note": true}));
    }
    let item = |act, label| json!({"act": act, "text": i18n::t(label)});
    entries.push(item("play", i18n::mark("Play now")));
    if context.queued {
        entries.push(item("dequeue", i18n::mark("Remove from queue")));
    } else {
        entries.push(item("queue", i18n::mark("Add to queue")));
        entries.push(item("next", i18n::mark("Play next")));
        entries.push(item("later", i18n::mark("Play later")));
        if context.count == 1 && context.mix {
            entries.push(item("mix", i18n::mark("Play a mix like this")));
        }
    }
    entries.push(json!({"separator": true}));
    entries.push(item("pick", i18n::mark("Add to playlist…")));
    if !context.remote {
        entries.push(item("sync", i18n::mark("Sync to device…")));
    }
    let mut navigation = Vec::new();
    if context.count == 1 {
        for (enabled, act, label) in [
            (context.album, "album", i18n::mark("Go to album")),
            (context.artist, "artist", i18n::mark("Go to artist")),
            (context.folder, "folder", i18n::mark("Show in folder")),
            (context.metadata, "metadata", i18n::mark("Edit metadata…")),
        ] {
            if !enabled {
                continue;
            }
            if act == "artist" && context.artists.len() > 1 {
                for (place, name) in context.artists.iter().enumerate() {
                    navigation.push(json!({"act": format!("artist:{place}"), "text": i18n::t_args(i18n::mark("Go to {}"), &[name])}));
                }
            } else {
                let mut entry = item(act, label);
                if act == "metadata" && !protection.sidecar_refused().is_empty() {
                    entry["enabled"] = json!(false);
                }
                navigation.push(entry);
            }
        }
        navigation.extend(about_entry(&context));
    }
    if !navigation.is_empty() {
        entries.push(json!({"separator": true}));
        entries.extend(navigation);
    }
    if context.editable || (context.count == 1 && (context.move_up || context.move_down)) {
        entries.push(json!({"separator": true}));
        if context.count == 1 {
            if context.move_up {
                entries.push(json!({"act": "up", "text": i18n::t("Move up"), "hint": "Alt ↑"}));
            }
            if context.move_down {
                entries.push(json!({"act": "down", "text": i18n::t("Move down"), "hint": "Alt ↓"}));
            }
        }
        if context.editable {
            entries.push(item("remove", i18n::mark("Remove from playlist")));
        }
    }
    if context.count == 1 && context.server_delete {
        entries.push(json!({"separator": true}));
        let mut entry = item("server_delete", i18n::mark("Delete from server…"));
        if protection.on {
            entry["enabled"] = json!(false);
        }
        entries.push(entry);
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library_protection::Protection;

    #[test]
    fn a_protected_library_disables_edits_and_server_deletion() {
        let context = || TrackMenuContext { count: 1, metadata: true, server_delete: true, ..Default::default() };
        let state = |menu: &[Value], act: &str| menu.iter().find(|entry| entry["act"] == act).map(|entry| entry["enabled"] != false);
        let open = track_menu_with(context(), Protection::default());
        assert_eq!((state(&open, "metadata"), state(&open, "server_delete")), (Some(true), Some(true)));
        let shut = track_menu_with(context(), Protection { on: true, sidecars: false, ignore: false });
        assert_eq!((state(&shut, "metadata"), state(&shut, "server_delete")), (Some(false), Some(false)), "visible, greyed out");
        let sidecars = track_menu_with(context(), Protection { on: true, sidecars: true, ignore: false });
        assert_eq!((state(&sidecars, "metadata"), state(&sidecars, "server_delete")), (Some(true), Some(false)));
    }

    #[test]
    fn every_track_and_selection_offers_all_three_queue_placements() {
        for count in [1, 4] {
            let menu = track_menu(TrackMenuContext {
                count,
                album: true,
                artist: true,
                editable: true,
                ..Default::default()
            });
            let actions: Vec<_> = menu
                .iter()
                .filter_map(|entry| entry["act"].as_str())
                .collect();
            assert_eq!(&actions[..5], &["play", "queue", "next", "later", "pick"]);
            assert!(actions.contains(&"remove"));
            assert_eq!(actions.contains(&"album"), count == 1);
            assert_eq!(actions.contains(&"artist"), count == 1);
            assert!(!menu.last().unwrap()["separator"].as_bool().unwrap_or(false));
        }
    }

    #[test]
    fn empty_targets_and_read_only_playlists_offer_no_mutation() {
        assert!(track_menu(TrackMenuContext::default()).is_empty());
        let menu = track_menu(TrackMenuContext {
            count: 1,
            queued: true,
            ..Default::default()
        });
        let actions: Vec<_> = menu
            .iter()
            .filter_map(|entry| entry["act"].as_str())
            .collect();
        assert_eq!(actions, ["play", "dequeue", "pick", "sync"]);
        let remote = track_menu(TrackMenuContext {
            count: 1,
            remote: true,
            ..Default::default()
        });
        assert!(!remote.iter().any(|entry| entry["act"] == "sync"));
    }

    #[test]
    fn one_track_offers_a_mix_like_it_after_the_queue_placements() {
        let acts = |context: TrackMenuContext| track_menu(context).iter().filter_map(|e| e["act"].as_str().map(str::to_string)).collect::<Vec<_>>();
        assert_eq!(&acts(TrackMenuContext { count: 1, mix: true, ..Default::default() })[..5], ["play", "queue", "next", "later", "mix"]);
        assert!(!acts(TrackMenuContext { count: 3, mix: true, ..Default::default() }).contains(&"mix".to_string()), "a selection is not one seed");
        assert!(!acts(TrackMenuContext { count: 1, mix: true, queued: true, ..Default::default() }).contains(&"mix".to_string()), "a queue row is in a queue already");
    }
}

#[cfg(test)]
mod credit_tests {
    use super::*;

    #[test]
    fn a_track_by_several_offers_the_page_of_each() {
        let menu = track_menu(TrackMenuContext {
            count: 1,
            artist: true,
            artists: vec!["A".into(), "B".into()],
            ..Default::default()
        });
        let actions: Vec<_> = menu
            .iter()
            .filter_map(|entry| entry["act"].as_str())
            .collect();
        assert!(
            actions.contains(&"artist:0")
                && actions.contains(&"artist:1")
                && !actions.contains(&"artist"),
            "{actions:?}"
        );
    }
}

#[cfg(test)]
mod unavailable_tests {
    use super::*;

    #[test]
    fn an_unplayable_track_can_only_leave_a_playlist_of_mine() {
        let in_playlist = track_menu(TrackMenuContext {
            count: 1,
            editable: true,
            album: true,
            unavailable: true,
            ..Default::default()
        });
        assert_eq!(in_playlist.len(), 1);
        assert_eq!(in_playlist[0]["act"], "remove");
        assert!(track_menu(TrackMenuContext {
            count: 1,
            album: true,
            unavailable: true,
            ..Default::default()
        })
        .is_empty());
        assert!(
            track_menu(TrackMenuContext {
                count: 1,
                unavailable: false,
                ..Default::default()
            })
            .len()
                > 1
        );
    }
}

#[cfg(test)]
mod info_tests {
    use super::*;

    #[test]
    fn one_track_offers_its_information_by_its_own_path_and_several_do_not() {
        let about = Some(("/music/Record/01.flac".to_string(), "Song".to_string()));
        let menu = track_menu(TrackMenuContext { count: 1, about: about.clone(), ..Default::default() });
        let info = menu.iter().find(|entry| entry["act"] == "info").expect("one track offers its information");
        assert_eq!((info["path"].as_str(), info["title"].as_str()), (Some("/music/Record/01.flac"), Some("Song")));
        assert_eq!(info["text"], i18n::t("Track info"));
        assert_eq!(menu.iter().filter(|entry| entry["act"] == "info").count(), 1);
        let several = track_menu(TrackMenuContext { count: 3, about, ..Default::default() });
        assert!(!several.iter().any(|entry| entry["act"] == "info"), "a selection is not one track");
        let nameless = track_menu(TrackMenuContext { count: 1, about: Some((String::new(), "Song".into())), ..Default::default() });
        assert!(!nameless.iter().any(|entry| entry["act"] == "info"));
    }

    #[test]
    fn a_track_that_cannot_play_still_says_where_its_file_was() {
        let about = Some(("/music/Gone/01.flac".to_string(), "Gone".to_string()));
        let acts = |menu: Vec<Value>| menu.iter().filter_map(|entry| entry["act"].as_str().map(str::to_string)).collect::<Vec<_>>();
        let elsewhere = track_menu(TrackMenuContext { count: 1, about: about.clone(), unavailable: true, album: true, ..Default::default() });
        assert_eq!(acts(elsewhere.clone()), ["info"], "nothing that plays, queues or navigates");
        assert_eq!(elsewhere[0]["path"], "/music/Gone/01.flac");
        let in_playlist = track_menu(TrackMenuContext { count: 1, about: about.clone(), unavailable: true, editable: true, ..Default::default() });
        assert_eq!(acts(in_playlist), ["info", "remove"]);
        let several = track_menu(TrackMenuContext { count: 2, about, unavailable: true, editable: true, ..Default::default() });
        assert_eq!(acts(several), ["remove"], "a selection is not one track");
    }
}

/// Navigation stays consistent across the library, playlist and queue views.
pub fn track_can_go(track: &crate::TrackRow, kind: &str, _key: &str, target: &str) -> bool {
    if !track.available {
        return false;
    }
    match target.split(':').next().unwrap_or_default() {
        "album" => track.album_id != 0,
        "artist" => !track.artist.is_empty(),
        "folder" => kind != "folder" && !crate::on_a_server(&track.path),
        // A server's track opens its record in the editor too: saved to
        // the server, or kept on this device when the listener says so.
        "metadata" => track.album_id > 0,
        _ => false,
    }
}
