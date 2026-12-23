//! The queues in the window: their screen and the panel beside it, the queue
//! in the right panel, combining several and the columns their rows show.
//! What a queue is and does is the facade's; this crate draws it.

pub mod bridge {
    pub mod queue_facts;
    pub mod queues;
}
