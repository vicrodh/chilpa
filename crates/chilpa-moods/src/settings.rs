//! Moods in Settings, whole: which rows there are, what each is called, what
//! it says in each state and what changing it does. Whoever has the page
//! turns it into rows of its own kind. Nothing here waits, and the library is
//! read as for the page, by whoever looks.

use crate::prefs::{flag, Speed, Tracks, OFFERS_TAGS, ON, SPEED, SUGGEST_TAGS, TRACKS};
use crate::run::Moods;
use crate::words::{self, Row};

/// How it goes, and its button.
pub const PROGRESS: &str = "moods.progress";
/// "Remove what Moods learned".
pub const FORGET: &str = "moods.forget";
/// Infinite play, which is not of Moods and is the better for it. Its value is
/// whoever's has the queue.
pub const INFINITE: &str = "queue.infinite";

/// What draws a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toggle,
    Select,
    Segmented,
    Progress,
    Button,
}

pub struct Item {
    pub key: &'static str,
    pub kind: Kind,
    /// In English, as the two after it, to be translated by whoever shows
    /// them.
    pub title: &'static str,
    pub description: &'static str,
    /// The label of its button.
    pub action: &'static str,
}

const fn item(key: &'static str, kind: Kind, title: &'static str, description: &'static str) -> Item {
    Item { key, kind, title, description, action: "" }
}

/// The groups of the section, by their titles, in order.
pub const GROUPS: [(&str, &[Item]); 4] = [
    (chilpa_i18n::mark("Moods"), &[
        item(ON, Kind::Toggle, chilpa_i18n::mark("Group my music by how it sounds"), chilpa_i18n::mark("Fills the Moods page and the mixes that sound like a track. Everything runs on this computer.")),
    ]),
    (chilpa_i18n::mark("Progress"), &[
        Item { action: chilpa_i18n::mark("Pause"), ..item(PROGRESS, Kind::Progress, chilpa_i18n::mark("Listening to your library"), "") },
        item(TRACKS, Kind::Select, chilpa_i18n::mark("Which tracks"), chilpa_i18n::mark("Favorites and playlists go right after what you've played.")),
        item(SPEED, Kind::Segmented, chilpa_i18n::mark("Speed"), chilpa_i18n::mark("Quiet uses one core. Faster uses up to four and finishes sooner.")),
    ]),
    (chilpa_i18n::mark("Where it helps"), &[
        item(INFINITE, Kind::Toggle, chilpa_i18n::mark("Infinite play"), chilpa_i18n::mark("When the queue ends, continue with tracks that sound alike.")),
        item(SUGGEST_TAGS, Kind::Toggle, chilpa_i18n::mark("Suggest tags"), chilpa_i18n::mark("Offer moods on the Tags page as tags you can keep.")),
    ]),
    (chilpa_i18n::mark("Data"), &[
        Item { action: chilpa_i18n::mark("Remove…"), ..item(FORGET, Kind::Button, chilpa_i18n::mark("Remove what Moods learned"), "") },
    ]),
];

impl Moods {
    /// The row of that key, or `None` when it is not one of these.
    pub fn row(&mut self, key: &str) -> Option<Row> {
        let on = self.on() == Some(true);
        let choice = |value: &str, options| Row { hidden: !on, value: value.into(), options, ..Row::default() };
        Some(match key {
            ON => Row { value: flag(on).into(), ..Row::default() },
            PROGRESS => {
                self.look();
                self.progress_row()
            }
            TRACKS => choice(self.prefs().tracks().key(), words::tracks()),
            SPEED => choice(self.prefs().speed().key(), words::speeds()),
            SUGGEST_TAGS => Row { hidden: !on || !OFFERS_TAGS, ..choice(flag(self.prefs().suggest_tags()), Vec::new()) },
            FORGET => {
                self.look();
                let bytes = self.bytes().unwrap_or(0);
                Row { hidden: bytes == 0, action: chilpa_i18n::t("Remove…"), description: chilpa_i18n::t_args("Frees about {}. Your playlists and tags stay.", &[&words::size(bytes)]), ..Row::default() }
            }
            // Its value is for whoever has the queue to say.
            INFINITE => choice("", Vec::new()),
            _ => return None,
        })
    }

    /// Another value for the row of that key, or why it could not be kept.
    /// `None` when it is not one of these.
    pub fn choose(&mut self, key: &str, value: &str) -> Option<Result<(), String>> {
        let unknown = || Err(chilpa_i18n::t("That change couldn't be saved."));
        Some(match key {
            ON => {
                self.act(if value == "true" { "ask" } else { "off" });
                Ok(())
            }
            TRACKS => Tracks::ALL.into_iter().find(|tracks| tracks.key() == value).map_or_else(unknown, |tracks| self.set_tracks(tracks)),
            SPEED => Speed::ALL.into_iter().find(|speed| speed.key() == value).map_or_else(unknown, |speed| self.set_speed(speed)),
            SUGGEST_TAGS => self.set_suggest_tags(value == "true"),
            _ => return None,
        })
    }

    /// A press on the button of that key. `false` when it is not one of these.
    pub fn press(&mut self, key: &str) -> bool {
        match key {
            PROGRESS => {
                if let Some(action) = self.face().actions().first() {
                    self.act(action);
                }
            }
            FORGET => self.forget(),
            _ => return false,
        }
        true
    }

    /// One of `Face::actions`, but for the answers to a question.
    pub fn act(&mut self, action: &str) {
        match action {
            "ask" => self.ask(),
            "off" => self.off(),
            "cancel" => self.cancel(),
            "pause" => self.pause(),
            "resume" => self.resume(),
            _ => {}
        }
    }
}
