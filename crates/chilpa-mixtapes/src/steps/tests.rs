use super::*;
use crate::model::NewItem;
use crate::tests::{item, library, plugin, NOW};

fn none(_: i64) -> Result<Vec<String>, Why> { unreachable!("it holds no smart playlist") }

#[test]
fn only_what_a_plugin_must_answer_for_is_left_to_be_asked() {
    let lib = library();
    let own = refs::of_album(&lib, 1).unwrap().unwrap();
    let id = store::create(&lib, "Mix", &[plugin("album:1"), item(Kind::Track, Origin::Plugin, "track:1", "Song"), own], NOW).unwrap();
    let found = steps(&lib, id, &[], none).unwrap();
    assert_eq!(found.iter().map(|step| step.title.as_str()).collect::<Vec<_>>(), ["album:1", "Song", "First"], "in its order");
    assert_eq!(found[0].found, Found::Ask(plugin("album:1").target));
    assert_eq!(found[1].found, Found::Tracks(vec!["remote:plugin/radio/track%3A1".into()]), "its entry is all a queue needs");
    assert_eq!(found[2].found, Found::Tracks(vec!["/m/1.flac".into()]));
}

#[test]
fn some_of_its_items_come_in_the_order_asked_and_all_of_them_in_its_own() {
    let lib = library();
    let id = store::create(&lib, "Mix", &["a", "b", "c"].map(plugin), NOW).unwrap();
    let ids: Vec<i64> = store::items(&lib, id).unwrap().iter().map(|item| item.id).collect();
    let titles = |only: &[i64]| steps(&lib, id, only, none).unwrap().into_iter().map(|step| step.title).collect::<Vec<_>>();
    assert_eq!(titles(&[ids[2], ids[0]]), ["c", "a"]);
    assert_eq!(titles(&[ids[1], ids[2] + 1, ids[0]]), ["b", "a"], "one that is not there is skipped");
    assert_eq!(titles(&[ids[2] + 1]), [""; 0]);
    assert_eq!(titles(&[]), ["a", "b", "c"]);
}

#[test]
fn a_smart_playlist_is_what_its_rules_say_now() {
    let lib = library();
    let smart = |reference: &str| NewItem { title: reference.into(), ..item(Kind::Smart, Origin::Chilpa, reference, "") };
    let id = store::create(&lib, "Mix", &["3", "4", "5", "6"].map(smart), NOW).unwrap();
    let found = steps(&lib, id, &[], |list| match list {
        3 => Ok(vec!["/m/2.flac".into()]),
        4 => Ok(Vec::new()),
        5 => Err(Why::Gone),
        _ => Err(Why::Failed("bad rules".into())),
    }).unwrap();
    assert_eq!(found.into_iter().map(|step| step.found).collect::<Vec<_>>(),
        [Found::Tracks(vec!["/m/2.flac".into()]), Found::Missing(Why::Empty), Found::Missing(Why::Gone), Found::Missing(Why::Failed("bad rules".into()))]);
}
