//! What the window says when a write fails or something does not play, in the
//! listener's language.

use crate::store::StoreError;
use chilpa_i18n as i18n;

pub fn store_error(error: &StoreError) -> String {
    match error {
        StoreError::NoName => i18n::t(i18n::mark("A collection needs a name.")),
        StoreError::NoLastingReference => i18n::t(i18n::mark("This source does not keep a lasting address for it, so it cannot be in a collection.")),
        StoreError::Gone => i18n::t(i18n::mark("That collection is gone.")),
        StoreError::ItemGone => i18n::t(i18n::mark("That item is no longer in the collection.")),
        StoreError::Library(error) => i18n::t_args(i18n::mark("The collection could not be saved: {}"), &[&error.to_string()]),
    }
}

/// How many of the items that did not play are named.
const NAMED: usize = 3;

pub(crate) fn nothing_plays() -> String { i18n::t(i18n::mark("Nothing in this collection can be played now.")) }

/// `titles` are the items of `total` that did not play.
pub(crate) fn not_opened(titles: &[String], total: usize) -> String {
    let mut names = titles[..titles.len().min(NAMED)].join(", ");
    if titles.len() > NAMED { names.push('…'); }
    i18n::t_args(i18n::mark("{} of {} items could not be opened: {}"), &[&titles.len().to_string(), &total.to_string(), &names])
}
