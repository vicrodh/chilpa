//! The pieces of the player bar: the card with what plays, the tooltip that says
//! how it goes out, and the heart, which the mini player shows too. The crate of
//! the window depends on this one; the facade is the one `chilpa-qt-kit` holds.

pub mod bridge {
    pub mod playing_mark;
}
