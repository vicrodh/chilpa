//! The covers made for collections, through the facade and its real database.
//! A source of a test runs as a program of the system, as in `mixtapes.rs`.
#![cfg(target_os = "linux")]

#[path = "support/collections.rs"]
#[allow(dead_code)]
mod support;

use chilpa_api::cover_maker::{fallback, first};
use chilpa_api::CoverOf;
use chilpa_mixtapes::{refs, store};
use serde_json::json;
use std::path::Path;
use support::{isolated, World};

/// A collection of two records, each with a picture of its own.
fn of_two(world: &World) -> (i64, [String; 2]) {
    let lib = world.library();
    let covers = ["one", "two"].map(|name| {
        let record = world.record(name, &[name]);
        let cover = world.image(&format!("{name}.png"), record as u32 + 2).display().to_string();
        lib.connection().execute("UPDATE albums SET artwork_path = ?1 WHERE id = ?2", rusqlite::params![cover, record]).unwrap();
        (record, cover)
    });
    let items = covers.each_ref().map(|(record, _)| refs::of_album(&lib, *record).unwrap().unwrap());
    (world.collection(&items), covers.map(|(_, cover)| cover))
}

fn shown(world: &World, id: i64) -> String { store::get(&world.library(), id).unwrap().unwrap().cover }

/// Makes one drawn so many pixels wide, and says which file it is.
fn make(world: &mut World, id: i64, side: u32) -> String {
    let subject = world.api.reader().unwrap().collection_cover_subject(id).unwrap();
    let recipe = first(&subject.title, &subject.covers, &fallback());
    let drawn = world.image("drawn.png", side);
    assert!(world.api.keep_made_cover(CoverOf::Collection(id), &recipe, &drawn));
    shown(world, id)
}

#[test]
fn a_collection_s_cover_is_made_of_its_items_and_opens_again_as_it_was_left() {
    isolated("a_collection_s_cover_is_made_of_its_items_and_opens_again_as_it_was_left", true, |mut world| {
        let (id, covers) = of_two(&world);
        let of = CoverOf::Collection(id);
        let subject = world.api.reader().unwrap().collection_cover_subject(id).unwrap();
        assert_eq!((subject.title.as_str(), subject.artist.as_str(), subject.covers.as_slice(), &subject.recipe), ("Road trip", "", covers.as_slice(), &None));
        assert_eq!(world.api.cover_subject(of), subject);
        assert!(of.is_on() && !world.api.cover_editable(of));

        let made = make(&mut world, id, 9);
        assert!(Path::new(&made).is_file() && world.api.cover_editable(of));
        let again = world.api.reader().unwrap().collection_cover_subject(id).unwrap();
        assert_eq!(again.covers, covers, "and the cover made is none of its pictures");
        assert_eq!(again.recipe, Some(first("Road trip", &covers, &fallback())));
        assert_eq!(make(&mut world, id, 9), made, "the same drawing is the same file");
        assert!(Path::new(&made).is_file() && world.api.cover_editable(of));
    });
}

/// A playlist gives what its own cover was made of, never that cover.
#[test]
fn a_playlist_with_a_cover_made_here_gives_a_collection_its_pictures() {
    isolated("a_playlist_with_a_cover_made_here_gives_a_collection_its_pictures", true, |mut world| {
        let (_, covers) = of_two(&world);
        let list = world.api.create_playlist("Evening").unwrap();
        let ids: Vec<i64> = world.library().connection().prepare("SELECT id FROM tracks ORDER BY id").unwrap().query_map([], |row| row.get(0)).unwrap().map(Result::unwrap).collect();
        world.api.add_track_ids_to_playlist(list, &ids);
        let drawn = world.image("list.png", 7);
        assert!(world.api.keep_made_cover(CoverOf::Playlist(list), &first("Evening", &covers, &fallback()), &drawn));
        let shown = world.api.playlist(list).unwrap().artwork_path;
        let id = world.collection(&[refs::of_playlist(&world.library(), list).unwrap().unwrap()]);
        assert_eq!(world.api.mixtape_covers(id, 9), [shown], "what its row shows");
        assert_eq!(world.api.reader().unwrap().collection_cover_subject(id).unwrap().covers, covers);
    });
}

/// The last thing done is what is seen, and what it replaced goes.
#[test]
fn a_cover_made_or_picked_for_a_collection_replaces_the_one_before() {
    isolated("a_cover_made_or_picked_for_a_collection_replaces_the_one_before", true, |mut world| {
        let (id, covers) = of_two(&world);
        let of = CoverOf::Collection(id);
        let (first_made, next) = (make(&mut world, id, 9), make(&mut world, id, 10));
        assert!(first_made != next && !Path::new(&first_made).exists() && Path::new(&next).is_file());
        assert_eq!(world.library().cover_recipe(&first_made).unwrap(), None);
        let picked = world.image("picked.png", 11);
        assert_eq!(world.tell_it(json!({ "do": "cover", "id": id, "path": picked }))["error"], "");
        assert!(!world.api.cover_editable(of) && !Path::new(&next).exists(), "a picture is not one made here");
        let last = make(&mut world, id, 12);
        assert!(world.api.cover_editable(of));
        assert_eq!(world.tell_it(json!({ "do": "cover", "id": id, "path": "" }))["error"], "");
        assert!(shown(&world, id).is_empty() && !world.api.cover_editable(of) && !Path::new(&last).exists());
        assert_eq!(world.library().cover_recipe(&last).unwrap(), None);
        assert_eq!(world.api.cover_subject(of).covers, covers, "its items' are there as before");
    });
}

#[test]
fn a_collection_that_is_gone_keeps_no_cover_and_says_so() {
    isolated("a_collection_that_is_gone_keeps_no_cover_and_says_so", true, |mut world| {
        // A reader makes no library: there is one once it was opened.
        drop(world.library());
        let drawn = world.image("drawn.png", 9);
        assert_eq!(world.api.reader().unwrap().collection_cover_subject(77), Err("That collection is gone.".into()));
        assert!(!world.api.keep_made_cover(CoverOf::Collection(77), &first("Gone", &[], &fallback()), &drawn));
        assert!(!world.api.now_playing().error.is_empty());
        assert_eq!(std::fs::read_dir(chilpa_dirs::data().join("artwork")).map_or(0, |files| files.count()), 0);
    });
}

#[test]
fn nothing_of_a_collection_is_made_while_collections_is_off() {
    isolated("nothing_of_a_collection_is_made_while_collections_is_off", false, |mut world| {
        let (id, _) = of_two(&world);
        let of = CoverOf::Collection(id);
        let drawn = world.image("drawn.png", 9);
        store::set_cover(&world.library(), id, "/kept.jpg", 0).unwrap();
        assert!(world.api.reader().unwrap().collection_cover_subject(id).is_err());
        assert_eq!(world.api.cover_subject(of), Default::default());
        assert!(!of.is_on() && !world.api.cover_editable(of));
        assert!(!world.api.keep_made_cover(of, &first("Off", &[], &fallback()), &drawn));
        assert_eq!(shown(&world, id), "/kept.jpg", "what was kept stays as it was");
        assert!(CoverOf::Album(1).is_on() && CoverOf::Playlist(1).is_on());
    });
}
