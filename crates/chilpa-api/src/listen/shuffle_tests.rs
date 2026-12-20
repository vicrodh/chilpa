use super::*;

/// A queue of `len` tracks, the second one playing, with no output.
fn queue(len: usize) -> (Chilpa, u64) {
    let mut api = Chilpa::with_listed(Vec::new(), Vec::new());
    let paths: Vec<String> = (0..len).map(|n| format!("/nowhere/{n}.flac")).collect();
    let id = api.listen_create("", &paths);
    api.install_buffer(&api.buffer_snapshot(id).unwrap());
    api.now.index = 1;
    (api, id)
}

/// Drags the row of `from` onto the row of `onto`, as the side queue does.
fn drag(api: &mut Chilpa, id: u64, from: usize, onto: usize) {
    let b = api.buffer_snapshot(id).unwrap();
    assert!(api.listen_row_action(&b.key(from), "move", &b.key(onto)));
}

fn without(order: &[usize], gone: &[usize]) -> Vec<usize> {
    order.iter().copied().filter(|i| !gone.contains(i)).collect()
}

#[test]
fn shuffle_on_and_off_gives_back_the_order_dragged_by_hand() {
    let (mut api, id) = queue(6);
    drag(&mut api, id, 4, 2);
    let dragged = vec![0, 1, 4, 2, 3, 5];
    assert_eq!(api.full_queue_order(), dragged);

    api.set_shuffle(true);
    let shuffled = api.full_queue_order();
    assert_eq!(shuffled[..2], [0, 1], "what was walked up to the playing track stays behind it");
    let mut ahead = shuffled[2..].to_vec();
    ahead.sort_unstable();
    assert_eq!(ahead, [2, 3, 4, 5], "only what is still to play is shuffled");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), dragged, "off gives back the dragged order");

    // A track reached while shuffled stays behind the one playing; what is
    // left goes back to the dragged order.
    api.set_shuffle(true);
    let reached = api.full_queue_order()[2];
    api.now.index = reached;
    api.set_shuffle(false);
    let walked = [0, 1, reached];
    assert_eq!(api.full_queue_order(), [walked.to_vec(), without(&dragged, &walked)].concat());
}

#[test]
fn a_drag_while_shuffled_moves_only_the_shuffle_and_what_is_queued_next_stays_next() {
    let (mut api, id) = queue(5);
    drag(&mut api, id, 3, 2);
    assert_eq!(api.full_queue_order(), [0, 1, 3, 2, 4]);
    api.set_shuffle(true);
    let shuffled = api.full_queue_order();
    drag(&mut api, id, shuffled[4], shuffled[2]);
    assert_ne!(api.full_queue_order(), shuffled);
    api.insert_queued(&[std::path::PathBuf::from("/nowhere/5.flac")], QueuePlacement::Next);
    assert_eq!(api.full_queue_order()[2], 5, "queued next while shuffled, it plays next");
    api.set_shuffle(false);
    assert_eq!(api.full_queue_order(), [0, 1, 5, 3, 2, 4], "the drag while shuffled is the shuffle's; the queue goes back to the dragged order, with what was queued next after the playing track");
}
