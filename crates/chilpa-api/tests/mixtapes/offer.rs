//! What a search found, on its way to a collection while other things happen.

use super::support::{isolated, World};
use chilpa_api::FoundRow;
use serde_json::{json, Value};
use std::time::{Duration, Instant};

/// Songs of the source that only a search showed, so nothing in the catalog
/// leads to them.
fn songs(world: &mut World, names: &[&str]) -> Vec<FoundRow> {
    let FoundRow::Remote(one) = world.search().remove(3) else { unreachable!() };
    names.iter().map(|name| {
        let mut song = one.clone();
        (song.id, song.title) = (format!("track:{name}"), name.to_string());
        song.item = Some(json!({ "kind": "track", "ref": format!("track:{name}"), "title": name }));
        FoundRow::Remote(song)
    }).collect()
}

/// Waits until the catalog has let go of the songs of an offer, as it does
/// when it is saved. Something else that nobody holds has it saved again.
#[track_caller]
fn gone(world: &mut World, given: &str) {
    let ids: Vec<(String, i64)> = serde_json::from_str(given).unwrap();
    let limit = Instant::now() + Duration::from_secs(20);
    while ids.iter().any(|(kind, id)| world.api.reader().unwrap().mixtape_items_of(kind, &[*id]).is_ok()) {
        assert!(Instant::now() < limit, "{given} is still there");
        world.wait(0.1);
    }
}

#[test]
fn the_songs_of_a_search_are_there_until_they_were_read() {
    isolated("offer::the_songs_of_a_search_are_there_until_they_were_read", true, |mut world| {
        let rows = songs(&mut world, &["a", "b", "c", "d", "e", "f"]);
        let given = world.api.mixtape_offer_found(&rows[..2]);
        let held = world.api.mixtape_offer_held();
        assert!(held.is_some() && world.api.mixtape_offer_held().is_none(), "it is given once");

        // The catalog is saved before anybody reads them. One that nobody
        // took goes with the next, and one that is not read goes too.
        let left = world.api.mixtape_offer_found(&rows[2..3]);
        let closed = world.api.mixtape_offer_found(&rows[3..4]);
        drop(world.api.mixtape_offer_held());
        // It could have been saved just before: another one has it saved again.
        world.api.mixtape_offer_found(&rows[4..5]);
        gone(&mut world, &left);
        gone(&mut world, &closed);

        let (items, shown) = world.api.reader().unwrap().mixtape_offer_given(&given, held);
        let (items, shown): (Value, Value) = (serde_json::from_str(&items).unwrap(), serde_json::from_str(&shown).unwrap());
        assert_eq!((&shown["left_out"], &shown["error"]), (&json!(0), &json!("")), "{shown}");
        assert_eq!([&items[0]["title"], &items[1]["title"]], ["a", "b"]);

        // Read, they are kept by their references, and the catalog is free.
        world.api.mixtape_offer_found(&rows[5..]);
        gone(&mut world, &given);
    });
}
