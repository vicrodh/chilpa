//! What the listener chose about Moods, where it is kept and what it is until
//! they choose.

use std::sync::Arc;

/// The switch. Only `Will` writes it.
pub const ON: &str = "moods.on";
pub const TRACKS: &str = "moods.tracks";
pub const SPEED: &str = "moods.speed";
pub const SUGGEST_TAGS: &str = "moods.suggestTags";
/// Whether Moods offers tags at all. Unplugged: it goes by how a track
/// sounds, and a tag may say who sings, where it was played or when. What the
/// listener chose stays kept for when it comes back.
pub const OFFERS_TAGS: bool = false;
/// The listener cancelled the models' download, and has not asked for it
/// since. The plugin forgets it with its process.
pub(crate) const MODELS_CANCELLED: &str = "moods.modelsCancelled";

/// Who had the passes stop last: see `Held`.
pub(crate) const HELD: &str = "moods.held";
/// What the question said would come with Moods is still to be done. It is
/// kept until it is, for Chilpa may close during a download.
pub(crate) const PROMISED: &str = "moods.promised";

/// Who had the passes stop last. The library only knows that they are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Held {
    Nobody,
    /// The listener, who paused them: they wait for them, and no off or on
    /// has them go on.
    Listener,
    /// Turning Moods off did: they go on as soon as it is ready again.
    Off,
}

impl Held {
    const ALL: [Held; 3] = [Held::Nobody, Held::Listener, Held::Off];

    fn key(self) -> &'static str {
        match self {
            Held::Nobody => "",
            Held::Listener => "listener",
            Held::Off => "off",
        }
    }
}

/// Where preferences are kept, by dotted key. The window calls it through
/// `Will`, so it does not wait for anything but the disk.
pub trait Store: Send + Sync {
    /// `None` when it was never written.
    fn read(&self, key: &str) -> Option<String>;
    fn write(&self, key: &str, value: &str) -> Result<(), String>;
}

/// Which tracks are listened to. Those played go first either way.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tracks {
    #[default]
    Everything,
    Played,
}

impl Tracks {
    pub const ALL: [Tracks; 2] = [Tracks::Everything, Tracks::Played];

    pub fn key(self) -> &'static str {
        match self {
            Tracks::Everything => "everything",
            Tracks::Played => "played",
        }
    }
}

/// How much of the computer listening takes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    #[default]
    Quiet,
    Faster,
}

impl Speed {
    pub const ALL: [Speed; 2] = [Speed::Quiet, Speed::Faster];

    pub fn key(self) -> &'static str {
        match self {
            Speed::Quiet => "quiet",
            Speed::Faster => "faster",
        }
    }
}

#[derive(Clone)]
pub struct Prefs {
    store: Arc<dyn Store>,
}

impl Prefs {
    pub fn new(store: Arc<dyn Store>) -> Self {
        Self { store }
    }

    pub fn tracks(&self) -> Tracks {
        let kept = self.store.read(TRACKS);
        Tracks::ALL.into_iter().find(|tracks| kept.as_deref() == Some(tracks.key())).unwrap_or_default()
    }

    pub fn set_tracks(&self, tracks: Tracks) -> Result<(), String> {
        self.store.write(TRACKS, tracks.key())
    }

    pub fn speed(&self) -> Speed {
        let kept = self.store.read(SPEED);
        Speed::ALL.into_iter().find(|speed| kept.as_deref() == Some(speed.key())).unwrap_or_default()
    }

    pub fn set_speed(&self, speed: Speed) -> Result<(), String> {
        self.store.write(SPEED, speed.key())
    }

    pub fn suggest_tags(&self) -> bool {
        OFFERS_TAGS && self.flag(SUGGEST_TAGS).unwrap_or(true)
    }

    pub fn set_suggest_tags(&self, on: bool) -> Result<(), String> {
        self.store.write(SUGGEST_TAGS, flag(on))
    }

    /// Whether the models wait for the listener to ask for them again.
    pub fn models_cancelled(&self) -> bool {
        self.flag(MODELS_CANCELLED).unwrap_or(false)
    }

    /// The listener pressed `action` in the plugin's own settings, and the
    /// plugin took it.
    pub fn pressed(&self, action: &str) -> Result<(), String> {
        match cancels_models(action) {
            Some(cancelled) if cancelled != self.models_cancelled() => self.store.write(MODELS_CANCELLED, flag(cancelled)),
            _ => Ok(()),
        }
    }

    pub(crate) fn held(&self) -> Held {
        let kept = self.store.read(HELD).unwrap_or_default();
        Held::ALL.into_iter().find(|held| held.key() == kept).unwrap_or(Held::Nobody)
    }

    pub(crate) fn hold(&self, held: Held) {
        if held != self.held() {
            noted(self.store.write(HELD, held.key()));
        }
    }

    pub(crate) fn promised(&self) -> bool {
        self.flag(PROMISED).unwrap_or(false)
    }

    pub(crate) fn promise(&self, promised: bool) {
        if promised != self.promised() {
            noted(self.store.write(PROMISED, flag(promised)));
        }
    }

    fn flag(&self, key: &str) -> Option<bool> {
        match self.store.read(key)?.as_str() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        }
    }
}

/// Nothing waits for these to be saved, and nobody asked for them.
fn noted(written: Result<(), String>) {
    if let Err(error) = written {
        eprintln!("chilpa-moods: a note of its own could not be kept: {error}");
    }
}

/// What a button of the plugin's says about its models being wanted.
pub(crate) fn cancels_models(action: &str) -> Option<bool> {
    match action {
        "cancel" => Some(true),
        "enable" | "download" => Some(false),
        _ => None,
    }
}

pub(crate) fn flag(on: bool) -> &'static str {
    if on { "true" } else { "false" }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::World;

    #[test]
    fn what_was_never_chosen_has_its_default_and_what_was_is_read_back() {
        let store = World::new();
        let prefs = Prefs::new(store.clone());
        assert_eq!((prefs.tracks(), prefs.speed(), prefs.suggest_tags()), (Tracks::Everything, Speed::Quiet, OFFERS_TAGS));
        prefs.set_tracks(Tracks::Played).unwrap();
        prefs.set_speed(Speed::Faster).unwrap();
        prefs.set_suggest_tags(false).unwrap();
        assert_eq!((prefs.tracks(), prefs.speed(), prefs.suggest_tags()), (Tracks::Played, Speed::Faster, false));
        store.write(SPEED, "ludicrous").unwrap();
        assert_eq!(prefs.speed(), Speed::Quiet, "a value of another version is the default");
    }
}
