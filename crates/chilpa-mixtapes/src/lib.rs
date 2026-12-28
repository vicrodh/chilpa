//! Collections: ordered lists of albums, tracks and playlists from any
//! connected source. They are called mixtapes here because `collection`
//! already names other things in Chilpa.
//!
//! This crate has no Qt dependency and does not know about `Chilpa`.

mod asked;
mod chosen;
pub mod command;
pub mod document;
pub mod export;
mod local;
pub mod mix;
pub mod mixes;
pub mod model;
mod offer;
pub mod play;
pub mod refs;
pub mod removed;
pub mod run;
pub mod sidebar;
mod steps;
pub mod store;
mod switch;
mod using;
pub mod words;
#[cfg(test)]
mod tests;

pub use asked::{resolve, Answer, Asked, Asker, OpenMix, Post, Ready};
pub use chosen::chosen;
pub use command::Host;
pub use document::{Now, Shown, Sources};
pub use export::{Export, Resolved};
pub use mix::Song;
pub use mixes::{Mixer, Mixes};
pub use model::{Added, Item, ItemRef, Kind, Member, Mixtape, NewItem, Origin};
pub use offer::Offer;
pub use play::{Action, Place, Player, Playing, Sifted, Sound, Standing, Wanted};
pub use refs::{Found, Why};
pub use run::{Run, Step};
pub use steps::steps;
pub use store::{StoreError, MAX_DESCRIPTION, MAX_NAME};
pub use switch::{on, ON_BY_DEFAULT};
pub use using::{follow, use_items, UnderWay};
