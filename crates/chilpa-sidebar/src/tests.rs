use super::*;

fn off() -> Sidebar {
    Sidebar::with([])
}

fn on() -> Sidebar {
    Sidebar::with(["collections"])
}

fn moods() -> Sidebar {
    Sidebar::with(["moods"])
}

/// A sidebar of its own, with two entries that can be absent.
fn small(present: &[&'static str]) -> Sidebar {
    const LIST: &[Entry] = &[always("a"), optional("x", &["x page", "x other"]), always("b"), always("c"), optional("y", &[])];
    Sidebar { entries: LIST, present: present.to_vec() }
}

fn read(sidebar: &Sidebar, raw: &str) -> String {
    encoded(&sidebar.normalized(raw))
}

#[test]
fn nothing_kept_is_every_entry_in_order_with_the_playlists_page_off() {
    for sidebar in [off(), on()] {
        assert_eq!(sidebar.normalized(""), sidebar.ids().map(|id| (id, id != PLAYLISTS)).collect::<Vec<_>>());
    }
}

#[test]
fn an_optional_entry_has_a_place_only_while_it_is_there() {
    let list = read(&off(), "");
    assert_eq!(list, "home,library,artists,albums,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync");
    let whole = read(&on(), "");
    assert_eq!(whole, list.replace("-playlistManager,", "-playlistManager,collections,"));
    let saved = whole.replace("collections", "-collections");
    assert_eq!((read(&off(), &saved), read(&on(), &saved)), (list, saved));
}

#[test]
fn an_absent_entry_comes_back_where_it_was_after_an_edit_made_without_it() {
    for entry in ["collections", "-collections"] {
        let saved = format!("albums,{entry},home,library,artists,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync");
        let shown = read(&off(), &saved);
        assert!(!shown.contains("collections"));
        let edited = shown.replace("albums,home,library", "library,albums,-home");
        let kept = off().written(&edited, Some(&saved));
        assert_eq!(read(&off(), &kept), edited, "without it, the list is the one the listener left");
        assert_eq!(read(&on(), &kept), edited.replace("library,", &format!("library,{entry},")));
        assert_eq!(off().written(&edited, Some(&kept)), kept, "however many times it is edited");
    }
    let never = read(&off(), "");
    assert_eq!(off().written(&never, None), never);
    assert_eq!(off().written(&never, Some(&never)), never, "one that never had it gets nothing");
    assert_eq!(on().written(&never, Some("collections")), never, "while it is there, the window sends it itself");
}

#[test]
fn a_sidebar_has_the_optional_entries_it_is_told_of() {
    for (present, list) in [(&[][..], "a,b,c"), (&["x"], "a,x,b,c"), (&["y"], "a,b,c,y"), (&["x", "y"], "a,x,b,c,y"), (&["z"], "a,b,c")] {
        assert_eq!(read(&small(present), ""), list);
        assert_eq!(read(&small(present), "nowhere"), list);
        assert!(small(present).is_whole(list));
    }
    assert!(!small(&["x"]).is_whole("a,x,b,c,y"), "one that is not there is not taken");
    assert!(!small(&["x"]).is_whole("a,b,c"), "one that is there is not forgotten");
}

#[test]
fn a_page_is_there_while_the_entry_it_hangs_from_is() {
    let pages = ["a", "b", "x", "x page", "x other", "y", "of no entry"];
    for (present, gone) in [(&[][..], &["x", "x page", "x other", "y"][..]), (&["x"], &["y"]), (&["y"], &["x", "x page", "x other"]), (&["x", "y"], &[])] {
        let absent: Vec<_> = pages.into_iter().filter(|page| !small(present).has(page)).collect();
        assert_eq!(absent, gone, "with {present:?}");
    }
    assert_eq!((small(&["x", "y"]).pages().collect::<Vec<_>>(), small(&["y"]).pages().count()), (vec!["x page", "x other"], 0));
    for page in ["collections", "collection"] {
        assert_eq!((on().has(page), off().has(page)), (true, false), "{page}");
    }
}

#[test]
fn two_optional_entries_keep_their_places_while_one_or_both_are_absent() {
    // Apart, side by side, first, last, and at both ends.
    for saved in ["a,-x,b,y,c", "a,x,-y,b,c", "a,-y,x,b,c", "x,-y,a,b,c", "-y,x,a,b,c", "a,b,c,-x,y", "a,b,c,y,-x", "x,a,b,c,-y", "-y,a,b,c,x"] {
        let both = small(&["x", "y"]);
        let without = |gone: &[&str]| saved.split(',').filter(|part| !gone.contains(&part.trim_start_matches('-'))).collect::<Vec<_>>().join(",");
        let mut kept = saved.to_string();
        for (sidebar, gone) in [(small(&["x"]), &["y"][..]), (small(&[]), &["x", "y"]), (small(&["y"]), &["x"])] {
            let shown = read(&sidebar, &kept);
            assert_eq!(shown, without(gone), "{saved} without {gone:?}");
            kept = sidebar.written(&shown, Some(&kept));
            assert_eq!(kept, saved, "without {gone:?}");
        }
        assert_eq!(read(&both, &kept), saved, "both back");
        assert_eq!(both.written(&kept, Some(saved)), kept);
    }
}

#[test]
fn an_edit_made_without_two_entries_moves_only_the_others() {
    let kept = small(&[]).written("-c,b,a", Some("a,-x,y,b,c"));
    assert_eq!(kept, "-c,-x,y,b,a");
    let kept = small(&["x"]).written("x,-c,b,a", Some(&kept));
    assert_eq!(kept, "x,-c,y,b,a", "one there and moved, one absent and still third");
    assert_eq!(read(&small(&["x", "y"]), &kept), kept);
}

#[test]
fn only_the_absent_entries_a_layout_had_are_kept() {
    assert_eq!(small(&[]).written("c,b,a", Some("a,b,-y,c")), "c,b,-y,a");
    assert_eq!(small(&[]).written("c,b,a", Some("a,b,c")), "c,b,a");
    assert_eq!(small(&[]).written("c,b,a", None), "c,b,a");
}

#[test]
fn unknown_and_repeated_ids_are_dropped_and_missing_ones_appended_shown() {
    for (sidebar, list) in [(off(), "tracks,-playlistManager,-home,-genres"), (on(), "tracks,-playlistManager,collections,-home,-genres")] {
        let got = sidebar.normalized("tracks,nowhere,-home,tracks,-genres");
        let known = list.split(',').count();
        assert_eq!(encoded(&got[..known]), list);
        assert_eq!(got.len(), sidebar.ids().count(), "every entry exactly once");
        assert!(got[known..].iter().all(|(_, shown)| *shown), "a missing entry comes back shown: {got:?}");
    }
}

#[test]
fn at_least_one_entry_stays_shown() {
    let all_off = Sidebar::whole().ids().map(|id| format!("-{id}")).collect::<Vec<_>>().join(",");
    for sidebar in [off(), on()] {
        let got = sidebar.normalized(&all_off);
        assert_eq!(got.iter().filter(|(_, shown)| *shown).count(), 1);
        assert_eq!(got[0], ("home", true));
    }
}

#[test]
fn encoding_round_trips() {
    let raw = "albums,-home,library,artists,tracks,playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync";
    assert!(off().is_whole(raw));
    assert!(on().is_whole(&raw.replace("labels", "labels,-collections")));
}

#[test]
fn a_layout_saved_before_tags_existed_shows_them_at_the_end() {
    let got = off().normalized("albums,-home,library,artists,tracks,genres,composers,compositions,folders,openMedia,-deviceSync");
    assert_eq!(&got[got.len() - 3..], [("labels", true), ("tags", true), ("slopLists", true)]);
}

#[test]
fn a_layout_saved_before_ai_lists_existed_shows_them_at_the_end() {
    let got = off().normalized("albums,-home,library,artists,tracks,genres,tags,composers,compositions,folders,openMedia,-deviceSync");
    assert_eq!(&got[got.len() - 2..], [("labels", true), ("slopLists", true)]);
}

#[test]
fn a_saved_entry_that_is_no_longer_one_leaves_no_row() {
    let got = on().normalized("albums,composers,compositions,periods,-instruments,folders");
    assert_eq!(&got[..4], [("albums", true), ("composers", true), ("compositions", true), ("folders", true)]);
    assert_eq!(got.len(), on().ids().count());
}

#[test]
fn a_layout_saved_before_labels_existed_shows_them_at_the_end() {
    let got = off().normalized("albums,-home,library,artists,tracks,genres,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync");
    assert_eq!(got.last(), Some(&("labels", true)));
}

#[test]
fn a_layout_saved_before_collections_existed_shows_them_after_their_neighbor() {
    let raw = "albums,-home,library,artists,tracks,-playlistManager,genres,labels,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync";
    assert_eq!(read(&on(), raw), raw.replace("-playlistManager", "-playlistManager,collections"));
    assert_eq!(read(&off(), raw), raw);
}

#[test]
fn a_layout_saved_before_moods_existed_shows_it_after_genres_wherever_that_is() {
    for genres in ["genres", "-genres"] {
        let raw = format!("albums,{genres},-home,library,artists,tracks,-playlistManager,labels,tags,slopLists,composers,compositions,folders,openMedia,-deviceSync");
        assert_eq!(read(&moods(), &raw), raw.replace("genres", "genres,moods"));
        assert_eq!(read(&off(), &raw), raw);
    }
}

#[test]
fn a_new_optional_entry_follows_the_nearest_one_before_it_that_is_there() {
    for (present, raw, list) in [(&["x"][..], "c,a,b", "c,a,x,b"), (&["y"], "c,a,b", "c,y,a,b"), (&["x", "y"], "b,c,a", "b,c,y,a,x"), (&["x"], "b", "b,a,x,c")] {
        assert_eq!(read(&small(present), raw), list, "{present:?} into {raw}");
    }
}

/// The page of Moods is where it is turned on.
#[test]
fn the_pages_of_moods_open_while_it_is_off() {
    for page in ["moods", "mood"] {
        assert!(off().has(page) && moods().has(page), "{page}");
    }
    assert!(!off().ids().any(|id| id == "moods") && moods().ids().any(|id| id == "moods"));
}

#[test]
fn moods_comes_back_where_it_was_left() {
    let saved = "moods,home,library,artists,albums,tracks,-playlistManager,labels,genres,tags,slopLists,composers,compositions,folders,openMedia,deviceSync";
    let shown = read(&off(), saved);
    assert!(!shown.contains("moods"));
    let kept = off().written(&shown, Some(saved));
    assert_eq!(read(&moods(), &kept), saved);
}
