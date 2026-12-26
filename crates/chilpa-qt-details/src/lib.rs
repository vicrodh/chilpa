//! The details of the record on screen, beside the queue and the lyrics: who
//! is in it, its label and where else it is written about. What they say is
//! the facade's (`Reader::album_details`); this crate is the surface, and
//! the plan by which the three panels share a height.

pub mod bridge {
    pub mod details;
    pub mod record;
}
