//! Dragging tracks out of a list: the gesture, what follows the pointer, and
//! what the queue does with what is dropped on it.

pub mod bridge {
    pub mod track_drop;
}

/// Queues the tracks at the row boundary `to` of the queue panel, never before
/// the one that plays; at the end without one. With nothing playing they start,
/// as "Add to queue" starts them.
pub fn enqueue_at(api: &mut chilpa_api::Chilpa, paths: &[String], to: Option<usize>) {
    let (first, playing, before) = (api.queue_paths().len(), api.now_playing().playing, api.queue_order());
    api.enqueue_here(paths);
    let Some(to) = to.filter(|_| playing) else { return };
    // The boundary is the row it was before, or the end: shuffle may have put
    // some of the new ones ahead of it.
    let order = api.queue_order();
    let next = before.get(to.max(1)).and_then(|next| order.iter().position(|index| index == next));
    let rows: Vec<usize> = (0..order.len()).filter(|&row| order[row] >= first).collect();
    api.move_queued(&rows, next.unwrap_or(order.len()));
}
