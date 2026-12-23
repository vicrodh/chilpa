//! What the plugin manager shows, the rows it chooses, and the questions it
//! asks a plugin that waits. It knows no plugin and no host: the facade runs both.
mod catalog;
mod page;
mod states;
mod view;

pub use catalog::{latest_per_plugin, matches_filter, newer};
pub use page::Page;
pub use states::Teller;
pub use view::View;
