//! How the lyrics are drawn: the lines, the one being sung word by word,
//! and how the others fade around it. The window's crate depends on this
//! one and keeps the panel that holds them.

pub mod bridge {
    pub mod lyrics_sources;
    pub mod lyrics_view;
}
