//! The classical side of a library, seen by period and by instrument: the
//! composers it holds on a timeline, its works under the instruments they
//! are for, and the people who play them. Everything comes from what the library already knows; a
//! composer or a work without that fact is left out, never guessed.
//! No Qt and no network: the facade hands the names and works over.
pub mod instruments;
pub mod performers;
pub mod periods;
mod titles;

/// How many entries a section shows before its "Explore".
fn shown(total: usize, all: bool, cap: usize) -> usize { if all { total } else { total.min(cap) } }
