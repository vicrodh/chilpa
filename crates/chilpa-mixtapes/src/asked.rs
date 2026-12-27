//! What a collection asks others for while it is used, mixed or written to
//! a file, who takes the answers, and how long they are wanted.

use crate::export::{Export, Resolved};
use crate::mixes::{Mixer, Mixes};
use crate::model::ItemRef;
use crate::play::{Action, Playing};
use crate::refs::Why;
use crate::run::Step;
use std::sync::{Arc, Mutex, Weak};

/// Goes back to the thread of whoever holds the queue, `H`. It never runs
/// what it is given before it returns: an answer can come while that one is
/// borrowed.
pub type Post<H> = Arc<dyn Fn(Box<dyn FnOnce(&mut H) + Send>) + Send + Sync>;

/// The tracks of an item, or why there are none.
pub type Answer = Result<Vec<String>, Why>;

/// Whoever holds the queue and can ask the sources.
pub trait Asker: Mixer + Sized + 'static {
    /// What tells the page of a collection.
    type Page: Clone + Send;
    /// The busy cursor, for as long as this is held.
    type Busy: Send;
    fn page_of(&self, mixtape: i64) -> Self::Page;
    fn busy(&self) -> Self::Busy;
    /// Does this as if it had been pressed on that page.
    fn from_page<T>(&mut self, page: Self::Page, act: impl FnOnce(&mut Self) -> T) -> T;
    /// The random mix the window has open.
    fn open_mix(&mut self) -> &mut OpenMix<Self>;
    /// Asks for these. With `wanted`, only while somebody holds that.
    fn ask(&mut self, asks: Vec<(usize, ItemRef)>, asked: Asked<Self>, wanted: Option<Weak<()>>);
}

type Answered<H> = Box<dyn FnOnce(&mut H, Vec<(usize, Answer)>) + Send>;

/// Where the answers to one question go. Dropped without them, as when the
/// plugin goes away meanwhile, it says that nobody answered.
pub struct Asked<H: 'static> {
    places: Vec<usize>,
    /// Who takes them, on the window's thread.
    to: Option<Answered<H>>,
    post: Post<H>,
}

impl<H> Asked<H> {
    fn new(asks: &[(usize, ItemRef)], post: &Post<H>, to: Answered<H>) -> Self {
        Self { places: asks.iter().map(|(at, _)| *at).collect(), to: Some(to), post: post.clone() }
    }

    pub fn answer(&mut self, answers: Vec<(usize, Answer)>) {
        self.places.clear();
        let Some(to) = self.to.take() else { return };
        (self.post)(Box::new(move |host| to(host, answers)));
    }
}

impl<H> Drop for Asked<H> {
    fn drop(&mut self) {
        let left = std::mem::take(&mut self.places);
        if !left.is_empty() { self.answer(left.into_iter().map(|at| (at, Err(Why::TimedOut))).collect()); }
    }
}

/// A use of a collection while its items are asked for. The busy cursor goes
/// with it.
struct InUse<H: Asker> {
    playing: Playing,
    page: H::Page,
    _busy: H::Busy,
}

impl<H: Asker> InUse<H> {
    fn answered(using: &Mutex<Option<Self>>, answers: Vec<(usize, Answer)>, host: &mut H) {
        let mut using = using.lock().unwrap_or_else(|e| e.into_inner());
        let Some(Self { playing, page, .. }) = using.as_mut() else { return };
        host.from_page(page.clone(), |host| playing.answered(answers, host));
        if playing.over() { *using = None; }
    }
}

/// Puts these items of a collection where `action` says. What is known goes
/// in now, and the rest comes through `post`.
pub fn use_items<H: Asker>(host: &mut H, mixtape: i64, name: String, action: Action, steps: Vec<Step>, post: &Post<H>) {
    let page = host.page_of(mixtape);
    let busy = host.busy();
    let (playing, questions) = host.from_page(page.clone(), |host| Playing::begin(mixtape, name, action, steps, &mut rand::rng(), host));
    if playing.over() { return; }
    let using = Arc::new(Mutex::new(Some(InUse { playing, page, _busy: busy })));
    for asks in questions {
        let using = using.clone();
        let asked = Asked::new(&asks, post, Box::new(move |host, answers| InUse::answered(&using, answers, host)));
        host.ask(asks, asked, None);
    }
}

/// Takes the tracks of an export, on the window's thread and with whoever
/// holds the queue still borrowed.
pub type Ready = Box<dyn FnOnce(Resolved) + Send>;

/// An export while its items are asked for.
struct Exporting {
    export: Export,
    ready: Ready,
    wanted: Weak<()>,
}

impl Exporting {
    fn answered<H: Asker>(exporting: &Mutex<Option<Self>>, answers: Vec<(usize, Answer)>, host: &mut H) {
        let mut exporting = exporting.lock().unwrap_or_else(|e| e.into_inner());
        let Some(Self { export, wanted, .. }) = exporting.as_mut() else { return };
        if wanted.strong_count() == 0 { return; }
        export.answered(answers, host);
        let Some(resolved) = export.resolved() else { return };
        let done = exporting.take();
        drop(exporting);
        if let Some(Self { ready, .. }) = done { ready(resolved); }
    }
}

/// Resolves these items of a collection for a file, and gives `ready` its
/// tracks through `post`, once, when every one was answered. Whoever wants
/// them holds what this returns: dropped, nothing more is asked for and
/// `ready` is not called.
pub fn resolve<H: Asker>(host: &mut H, steps: Vec<Step>, post: &Post<H>, ready: Ready) -> Arc<()> {
    let holder = Arc::new(());
    let wanted = Arc::downgrade(&holder);
    let (export, questions) = Export::begin(steps, host);
    let exporting = Arc::new(Mutex::new(Some(Exporting { export, ready, wanted: wanted.clone() })));
    if questions.is_empty() {
        // All of it was known, and whoever asked hears of it the same way.
        post(Box::new(move |host| Exporting::answered(&exporting, Vec::new(), host)));
        return holder;
    }
    for asks in questions {
        let exporting = exporting.clone();
        let asked = Asked::new(&asks, post, Box::new(move |host, answers| Exporting::answered(&exporting, answers, host)));
        host.ask(asks, asked, Some(wanted.clone()));
    }
    holder
}

/// The random mix the window has open.
pub struct OpenMix<H: Asker> {
    mixes: Mixes,
    /// The page of its collection.
    page: Option<H::Page>,
    /// While its songs are counted. What it asked for is wanted as long as
    /// the first of these is held, and the second is the busy cursor.
    counting: Option<(Arc<()>, H::Busy)>,
}

impl<H: Asker> Default for OpenMix<H> {
    fn default() -> Self { Self { mixes: Mixes::default(), page: None, counting: None } }
}

impl<H: Asker> OpenMix<H> {
    /// Opens a mix of a collection, which ends the one there was, and answers
    /// with its ticket. After each thing sent through `post`, `answer` tells
    /// whether its songs are counted.
    pub fn open(host: &mut H, mixtape: i64, steps: Vec<Step>, post: &Post<H>) -> u64 {
        let page = host.page_of(mixtape);
        let busy = host.busy();
        let mix = host.open_mix();
        mix.page = Some(page);
        mix.counting = Some((Arc::new(()), busy));
        let (ticket, questions) = Self::with(host, |mixes, host| mixes.open(mixtape, steps, &mut rand::rng(), host));
        let Some(wanted) = host.open_mix().counting.as_ref().map(|(wanted, _)| Arc::downgrade(wanted)) else {
            // All of it was known, and the window hears of it the same way.
            post(Box::new(|_| {}));
            return ticket;
        };
        for asks in questions {
            let asked = Asked::new(&asks, post, Box::new(move |host, answers| Self::with(host, |mixes, host| mixes.answered(ticket, answers, &mut rand::rng(), host))));
            host.ask(asks, asked, Some(wanted.clone()));
        }
        ticket
    }

    /// What the window is told of it, once: see `Mixes::answer`.
    pub fn answer(&mut self) -> String { self.mixes.answer() }

    /// Plays so many of its songs and ends it: see `Mixes::play`.
    pub fn play(host: &mut H, ticket: u64, size: usize) -> usize {
        let Some(page) = host.open_mix().page.clone() else { return 0 };
        host.from_page(page, |host| Self::with(host, |mixes, host| mixes.play(ticket, size, &mut rand::rng(), host)))
    }

    /// Its window was closed.
    pub fn close(host: &mut H, ticket: u64) { Self::with(host, |mixes, _| mixes.close(ticket)); }

    /// Once nothing is counted any more, nobody wants what was asked for.
    fn with<T>(host: &mut H, act: impl FnOnce(&mut Mixes, &mut H) -> T) -> T {
        let mut mixes = std::mem::take(&mut host.open_mix().mixes);
        let done = act(&mut mixes, host);
        let mix = host.open_mix();
        if !mixes.counting() { mix.counting = None; }
        mix.mixes = mixes;
        done
    }
}

#[cfg(test)]
mod tests;
