//! The pictures Chilpa keeps on disk: covers at the size they are drawn,
//! what is fetched from the network, and how much room all of it takes.
//!
//! It is called off the window's thread. Whoever asks says which domains a
//! picture may come from.

pub mod covers;
pub mod moving;
pub mod pictures;
pub mod storage_cache;
