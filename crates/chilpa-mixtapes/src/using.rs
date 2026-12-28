//! The uses of a collection whose items are still being asked for, kept by
//! whoever holds the queue: what each asks for is wanted as long as its queue
//! is, or while the press that waits is the last one.

use crate::asked::{Answer, Asked, Asker, OpenMix, Post};
use crate::model::ItemRef;
use crate::play::{Action, Playing, Wanted};
use crate::run::Step;
use std::sync::{Arc, Weak};

/// What of the collections goes on in time: the uses that wait for a source,
/// and the random mix the window has open.
pub struct UnderWay<H: Asker> {
    pub(crate) uses: Uses<H>,
    pub mix: OpenMix<H>,
}

impl<H: Asker> Default for UnderWay<H> {
    fn default() -> Self { Self { uses: Uses { last: 0, all: Vec::new() }, mix: OpenMix::default() } }
}

/// In the order they were pressed, each with its number.
pub(crate) struct Uses<H: Asker> {
    last: u64,
    all: Vec<(u64, InUse<H>)>,
}

struct InUse<H: Asker> {
    playing: Playing,
    page: H::Page,
    post: Post<H>,
    /// While its items are asked for: what it asked for is wanted as long as
    /// the first of these is held, and the second is the busy cursor. None
    /// while its queue is set aside.
    asking: Option<(Arc<()>, H::Busy)>,
}

impl<H: Asker> InUse<H> {
    /// Whether it is still wanted. What is not asks for no more.
    fn wanted(&mut self, host: &mut H) -> Wanted {
        let wanted = self.playing.wanted(host);
        if wanted != Wanted::Now { self.asking = None; }
        if wanted == Wanted::Never { host.from_page(self.page.clone(), |host| self.playing.leave(host)); }
        wanted
    }

    /// Asks for what is still to be answered. An answer that comes once
    /// nobody holds this is of no use: whoever wants it again asks again.
    fn ask(&mut self, number: u64, questions: Vec<Vec<(usize, ItemRef)>>, host: &mut H) {
        let holder = Arc::new(());
        self.asking = Some((holder.clone(), host.busy()));
        for asks in questions {
            let wanted = Arc::downgrade(&holder);
            let held: Weak<()> = wanted.clone();
            let asked = Asked::new(&asks, &self.post, Box::new(move |host, answers| if held.strong_count() > 0 { answered(host, number, answers); }));
            host.ask(asks, asked, wanted);
        }
    }
}

fn answered<H: Asker>(host: &mut H, number: u64, answers: Vec<(usize, Answer)>) {
    let uses = &mut host.under_way().uses.all;
    let Some(at) = uses.iter().position(|(other, _)| *other == number) else { return };
    let (_, mut using) = uses.remove(at);
    match using.wanted(host) {
        Wanted::Now => {
            host.from_page(using.page.clone(), |host| using.playing.answered(answers, host));
            if using.playing.over() { return; }
        }
        Wanted::Later => {}
        Wanted::Never => return,
    }
    let uses = &mut host.under_way().uses.all;
    uses.insert(at.min(uses.len()), (number, using));
}

/// Puts these items of a collection where `action` says. What is known goes
/// in now, and the rest comes through `post`.
pub fn use_items<H: Asker>(host: &mut H, mixtape: i64, name: String, action: Action, steps: Vec<Step>, post: &Post<H>) {
    let page = host.page_of(mixtape);
    let (playing, questions) = host.from_page(page.clone(), |host| Playing::begin(mixtape, name, action, steps, &mut rand::rng(), host));
    if playing.over() { return; }
    let uses = &mut host.under_way().uses;
    uses.last += 1;
    let number = uses.last;
    let mut using = InUse { playing, page, post: post.clone(), asking: None };
    using.ask(number, questions, host);
    host.under_way().uses.all.push((number, using));
}

/// Lets go of what the listener gave up since the last time, and asks again
/// for what is missing in a queue that came back. Whoever holds the queue
/// calls it before it asks the sources for anything more.
pub fn follow<H: Asker>(host: &mut H) {
    if host.under_way().uses.all.is_empty() { return; }
    for (number, mut using) in std::mem::take(&mut host.under_way().uses.all) {
        match using.wanted(host) {
            Wanted::Now if using.asking.is_none() => {
                let questions = using.playing.asks();
                using.ask(number, questions, host);
            }
            Wanted::Never => continue,
            _ => {}
        }
        host.under_way().uses.all.push((number, using));
    }
}

#[cfg(test)]
mod tests;
