//! What a record is called elsewhere.
//!
//! Release metadata from MusicBrainz and Discogs, and covers from the Cover
//! Art Archive, turned into one shape whatever the provider.
//!
//! This crate has no network. It builds the addresses, reads the answers
//! and knows how often each provider may be asked; the request itself is
//! handed in by whoever calls. So every test here runs without going out,
//! against answers that were saved from the real thing. The optional beets
//! adapter starts a caller-selected external engine; its process receives
//! metadata only and its lifecycle belongs to the caller.

pub mod artist;
pub mod beets;
pub mod cover_art;
pub mod composer;
pub mod credits;
pub mod contributions;
pub mod discogs;
pub mod biography;
pub mod fanart;
pub mod http;
pub mod identity;
pub mod label;
pub mod musicbrainz;
pub mod music_link;
pub mod names;
pub mod namesake;
pub mod proxy;
pub mod portrait;
pub mod release;
pub mod scene;
pub mod text;
pub mod work_graph;

pub use http::{user_agent, Failure, Http, Net, Pace, Reply};
pub use release::{display, Credit, Hit, Provider, Release, ReleaseTrack};
