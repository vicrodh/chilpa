//! Some items of a collection, chosen on its page.

use super::support::{isolated, names_of};
use chilpa_mixtapes::store;

#[test]
fn those_chosen_go_in_the_order_they_are_given_and_all_of_it_in_its_own() {
    isolated("chosen::those_chosen_go_in_the_order_they_are_given_and_all_of_it_in_its_own", true, |mut world| {
        let id = world.collection(&[world.track("one", "Ana", 60.0), world.track("two", "Ana", 60.0), world.track("three", "Ana", 60.0)]);
        let ids: Vec<i64> = store::items(&world.library(), id).unwrap().iter().map(|item| item.id).collect();
        world.use_it(id, &[ids[2], ids[0], 999, ids[1]], "play");
        world.api.set_paused(true);
        assert_eq!(world.names(), ["three", "one", "two"]);
        world.use_it(id, &[ids[1], ids[0]], "next");
        assert_eq!(names_of(&world.api.listen_paths(world.api.listen_selected())), ["three", "two", "one", "one", "two"]);
        world.use_it(id, &[], "play");
        world.api.set_paused(true);
        assert_eq!(world.names(), ["one", "two", "three"]);
    });
}
