//! What the picker is told of what is about to be added.

use super::*;
use crate::model::Kind;
use crate::refs;
use crate::store::StoreError;
use crate::tests::{library, plugin, NOW};

fn shown(offer: &Offer, lib: &Library) -> Value { serde_json::from_str(&offer.shown(lib).1).unwrap() }
fn names(shown: &Value) -> Vec<(&str, bool)> {
    shown["collections"].as_array().unwrap().iter().map(|place| (place["name"].as_str().unwrap(), place["holds"].as_bool().unwrap())).collect()
}

#[test]
fn the_last_used_comes_first_and_says_whether_it_holds_all_of_it() {
    let lib = library();
    let (one, two) = (refs::of(&lib, Kind::Album, 1).unwrap().unwrap(), plugin("album:1"));
    let played = store::create(&lib, "Played", std::slice::from_ref(&one), NOW).unwrap();
    store::create(&lib, "Changed", &[one.clone(), two.clone()], NOW + 5).unwrap();
    store::create(&lib, "Old", &[], NOW + 1).unwrap();
    let both = Offer::of(2, Ok(vec![one, two]));
    assert_eq!(names(&shown(&both, &lib)), [("Changed", true), ("Old", false), ("Played", false)], "some of it is not all of it");
    store::record_play(&lib, played, NOW + 9).unwrap();
    assert_eq!(names(&shown(&both, &lib))[0], ("Played", false));
}

#[test]
fn one_thing_goes_by_its_name_and_several_by_their_number() {
    let lib = library();
    let title = "Say \"hi\" \\ to\nall";
    let mut one = plugin("album:1");
    (one.title, one.artist) = (title.into(), "Ana".into());
    let told = shown(&Offer::of(1, Ok(vec![one.clone()])), &lib);
    assert_eq!((&told["title"], &told["artist"], &told["count"], &told["left_out"], &told["error"]), (&json!(title), &json!("Ana"), &json!(1), &json!(0), &json!("")));
    let several = Offer::of(5, Ok(vec![one.clone(), plugin("album:2")]));
    let told = shown(&several, &lib);
    assert_eq!((&told["title"], &told["count"], &told["left_out"]), (&json!(""), &json!(2), &json!(3)));
    assert_eq!(serde_json::from_str::<Vec<NewItem>>(&several.shown(&lib).0).unwrap(), [one, plugin("album:2")]);
}

#[test]
fn nothing_to_add_says_why_and_offers_nowhere() {
    let lib = library();
    store::create(&lib, "Mix", &[], NOW).unwrap();
    let address = words::store_error(&StoreError::NoLastingReference);
    for (offer, why) in [(Offer::of(3, Err(address.clone())), address.clone()), (Offer::of(0, Ok(Vec::new())), words::not_understood()), (Offer::given("no JSON"), words::not_understood())] {
        let (items, _) = offer.shown(&lib);
        let told = shown(&offer, &lib);
        assert_eq!((items.as_str(), &told["error"], &told["collections"]), ("[]", &json!(why), &json!([])));
    }
}

#[test]
fn of_things_read_one_by_one_those_that_can_be_kept_are() {
    let some = Offer::of_each([Err("no".into()), Ok(plugin("album:1")), Err("nor this".into())]);
    assert_eq!(some, Offer { items: vec![plugin("album:1")], left_out: 2, error: String::new() });
    assert_eq!(Offer::given(&json!(some).to_string()), some);
    assert_eq!(Offer::of_each([Err("no".into()), Err("nor this".into())]).error, "no");
}
