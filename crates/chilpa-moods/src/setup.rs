//! From off to on.
//!
//! What the listener wants is `Will`'s to say, and every order comes with the
//! click it was given with. The click is looked at again before each step,
//! after each call or wait, and before any state is handed over: one that no
//! longer stands ends the plugin and answers `Off`.
//!
//! What step comes next is not remembered either. It is worked out again from
//! what is there: the plugin in its folder, its approval and what it answers.
//! Only two things are kept in memory, and neither outlives Chilpa: the
//! question that is up and the yes it got.
//!
//! One rule stands over the rest: nothing is installed, replaced, approved or
//! turned on without a click of this session, and a plugin is approved only
//! when its own manifest asks for exactly what the listener was shown and said
//! yes to.
//!
//! A switch nobody ever touched is not off. The plugin is then the listener's
//! alone, to approve and use from Plugins, and nothing here stops it.

// An `Err(State)` here is where an order ends, once, and not a failure.
#![allow(clippy::result_large_err)]

use crate::host::{Fault, Host, Installed, Word};
use crate::will::{Click, Will};
use chilpa_plugin::catalog::{CatalogEntry, Digest};
use chilpa_plugin::manifest::Asked;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::Duration;

#[cfg(test)]
mod tests;

const CALL: Duration = Duration::from_secs(20);
/// The same, for a plugin that is being turned off: its process ends anyway.
const PARTING: Duration = Duration::from_secs(5);
/// Between two looks at a plugin that is busy or on its way back.
const LOOK: Duration = Duration::from_secs(1);
/// All the time a plugin is given without an answer, however it is spent.
const PATIENCE: Duration = Duration::from_secs(120);
/// How long a download of the plugin's may go without a new byte. The plugin
/// gives up on its own long before; this is for one that does not.
const STALLED: Duration = Duration::from_secs(15 * 60);
/// Times one thing is asked before it is taken for refused.
const TRIES: u32 = 2;
/// The first version of the plugin that keeps its models when it is turned
/// off, and that says all there is to say of itself. One from before is
/// offered the newer one when Moods is turned on.
const KEEPS_ITS_MODELS: [u64; 3] = [0, 1, 4];

/// Where turning Moods on stands. Whoever draws it writes the words.
#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Off,
    /// No plugin can run here, for `detail`, or the catalog has none for
    /// this system, with no detail.
    Unavailable { detail: String },
    /// Something has to be downloaded, and Chilpa is in offline mode.
    Offline,
    /// It waits for the listener: `Setup::accept` or `Setup::decline`.
    Confirming(Consent),
    /// The package is on its way. No share where the host cannot tell it.
    Installing { share: Option<f32> },
    /// The plugin is being approved, started or turned on.
    Preparing,
    /// The plugin downloads its models.
    Models { share: Option<f32> },
    Ready,
    /// Moods is on and the plugin is not ready to work: it was removed or
    /// switched off in Plugins, or it was never finished putting in. Nothing
    /// is done about it until the listener asks, with `Setup::turn_on`.
    Missing,
    Stopped { why: Why, detail: String },
}

/// What did not work. `detail` beside it is the reason as it was given, or
/// empty.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The catalog could not be read, or does not say what the plugin asks
    /// for or how large it is.
    Details,
    /// The package was not downloaded or not put in place.
    Package,
    /// The models were not downloaded.
    Models,
    /// The plugin did not start, did not answer or refused.
    Plugin,
    /// The choice could not be saved.
    Saving,
    /// Moods was ready, and listening to the library could not go on.
    Listening,
}

impl Why {
    pub fn key(self) -> &'static str {
        match self {
            Why::Details => "details",
            Why::Package => "package",
            Why::Models => "models",
            Why::Plugin => "plugin",
            Why::Saving => "saving",
            Why::Listening => "listening",
        }
    }
}

/// What the listener is asked, once, before anything is downloaded.
#[derive(Clone, Debug, PartialEq)]
pub struct Consent {
    /// What the plugin asks for: from its manifest when it is installed, from
    /// the catalog when it is not.
    pub asks: Asked,
    /// What the plugin says of itself.
    pub notice: String,
    /// Bytes of the package; zero when it is installed already.
    pub package: u64,
    /// The version installed now that the package takes the place of.
    pub replaces: Option<String>,
    /// Bytes the plugin downloads by itself once it is on. `None` when nobody
    /// says: a package installed by hand names no size.
    pub models: Option<u64>,
    /// The plugin asks for something else than what was accepted before.
    pub changed: bool,
    /// Which question this is, for whoever answers it.
    pub revision: u64,
}

/// The step that is missing.
enum Next {
    Install(Box<CatalogEntry>),
    Approve(String, Asked),
    Start,
    Enable,
    Fetch,
    Wait(State),
}

impl Next {
    fn state(&self) -> State {
        match self {
            Next::Wait(state) => state.clone(),
            Next::Install(_) => State::Installing { share: None },
            Next::Approve(..) | Next::Start | Next::Enable => State::Preparing,
            Next::Fetch => State::Models { share: None },
        }
    }
}

/// What a question is about.
#[derive(Clone, PartialEq)]
enum About {
    /// The plugin installed, by its revision.
    Installed(String),
    /// The catalog's, to be downloaded. It takes the place of the plugin of
    /// that revision, when there is one.
    Offered { replaces: Option<String> },
}

/// The question that is up.
struct Question {
    /// The click that led to it. Turned off since, nobody asks it any more.
    click: Click,
    shown: Consent,
    about: About,
    /// Moods worked when it was asked.
    worked: bool,
}

/// What the listener said yes to. It is spent by the approval it was for.
struct Yes {
    click: Click,
    /// Everything they were shown: a yes to it is one to nothing else.
    shown: Consent,
    about: About,
    /// Moods worked when it was asked.
    worked: bool,
    /// The revision of the plugin it had installed.
    put_in: Option<String>,
}

impl Yes {
    /// The only plugin it approves: the one it was asked about, or the one it
    /// had installed. `None` until there is one.
    fn names(&self) -> Option<&String> {
        match &self.about {
            About::Installed(revision) => Some(revision),
            About::Offered { .. } => self.put_in.as_ref(),
        }
    }

    /// Whether it is one to replace the plugin of that revision, which was
    /// not done yet.
    fn replaces(&self, revision: &str) -> bool {
        matches!(&self.about, About::Offered { replaces: Some(old) } if old == revision && self.put_in.as_deref() != Some(revision))
    }
}

/// One order being carried out, and what was seen and asked along the way.
struct Attempt {
    click: Click,
    /// Chilpa is opening: it only goes on with what was approved and on.
    opening: bool,
    refreshed: bool,
    installed: bool,
    approve: u32,
    enable: u32,
    fetch: u32,
    /// The plugin was seen on: if it is off later, somebody turned it off.
    was_on: bool,
    /// Its download was seen going: if it is not later, it was cancelled.
    was_fetching: bool,
    failed: Option<(Why, String)>,
    /// Time spent without an answer, and since when the last of it runs.
    silence: Duration,
    silent_since: Option<Duration>,
    /// It was started and has not answered since.
    started: bool,
    /// The most bytes its download told, and when.
    furthest: Option<(u64, Duration)>,
}

impl Attempt {
    fn new(click: Click) -> Self {
        Self {
            click,
            opening: false,
            refreshed: false,
            installed: false,
            approve: 0,
            enable: 0,
            fetch: 0,
            was_on: false,
            was_fetching: false,
            failed: None,
            silence: Duration::ZERO,
            silent_since: None,
            started: false,
            furthest: None,
        }
    }

    fn fail(&mut self, why: Why, fault: Fault) {
        self.failed = Some((why, said(fault)));
    }
}

/// What happened around Moods, for `Setup::look_over`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Something was done with its plugin in Plugins, or it came back.
    Plugin,
    /// Something was done in Plugins, and not with which.
    Plugins,
    /// There is a network again.
    Network,
}

/// Carries out what the listener wants of Moods. One per Chilpa, on a thread
/// of its own: every method may wait on the network or on the plugin.
///
/// Every order answers with where Moods stands when it is done, and `tell`
/// hears the states on the way there. An order that is late, for an off that
/// came after it, only ends what is running.
pub struct Setup {
    host: Arc<dyn Host>,
    will: Arc<Will>,
    questions: u64,
    asked: Option<Question>,
    yes: Option<Yes>,
    /// The switch as it was before an order that never got as far as an
    /// approved plugin turned it on.
    found: Option<Option<bool>>,
    /// What was answered last, and to which click.
    last: (Click, State),
    /// What a package really asks for, when it is not what the catalog says.
    really: Option<(Digest, Asked)>,
    /// The plugin as it was when it was last looked at, by its revision and
    /// whether it was approved.
    known: Option<Option<(String, bool)>>,
}

impl Setup {
    pub fn new(host: Arc<dyn Host>, will: Arc<Will>) -> Self {
        Self { host, will, questions: 0, asked: None, yes: None, found: None, last: (Click::NONE, State::Off), really: None, known: None }
    }

    /// The listener wants Moods on: the switch, "Try again" and "Set it up"
    /// alike. It answers with the question to put to them, which leaves no
    /// trace if they say no. A plugin they approved before has nothing to
    /// ask, so it goes on; so does one that could not be downloaded after
    /// they said yes to it, while the catalog asks for the same.
    pub fn turn_on(&mut self, click: Click, tell: &mut dyn FnMut(&State)) -> State {
        if !self.will.stands(click) {
            return self.settle();
        }
        self.asked = None;
        let will = &self.will;
        self.yes.take_if(|yes| yes.names().is_some() || !will.said(yes.click));
        let mut attempt = Attempt::new(click);
        let state = self.begin(&mut attempt, tell).unwrap_or_else(|state| state);
        self.answer(click, state)
    }

    /// The listener said yes to the question `revision`. An answer to any
    /// other question, or a second one to the same, does nothing.
    pub fn accept(&mut self, click: Click, revision: u64, tell: &mut dyn FnMut(&State)) -> State {
        let will = &self.will;
        let answered = self.asked.take_if(|asked| asked.shown.revision == revision && will.stands(asked.click) && will.stands(click));
        let Some(Question { shown, about, worked, .. }) = answered else { return self.settle() };
        self.yes = Some(Yes { click, shown, about, worked, put_in: None });
        let mut attempt = Attempt::new(click);
        let state = self.commit_and_promise(click).map_or_else(|state| state, |()| self.run(&mut attempt, tell));
        self.answer(click, state)
    }

    /// The listener said "Not now" to the question `revision`. It only takes
    /// the question away: Moods is left as it was found, and so is a plugin
    /// they approved or turned on in Plugins while it was up.
    pub fn decline(&mut self, revision: u64) -> State {
        let will = &self.will;
        let Some(asked) = self.asked.take_if(|asked| asked.shown.revision == revision && will.stands(asked.click)) else {
            return self.settle();
        };
        let state = match self.found.take() {
            None if self.will.on() == Some(true) => if asked.worked { State::Ready } else { State::Missing },
            None => State::Off,
            Some(before) => {
                self.will.prefs().promise(false);
                match self.will.put_back(before) {
                    Ok(()) => State::Off,
                    Err(detail) => State::Stopped { why: Why::Saving, detail },
                }
            }
        };
        self.answer(asked.click, state)
    }

    /// Chilpa opened and its plugins are loaded. It goes on only with a plugin
    /// that is approved and on, down to a download of its models that was cut
    /// short. It installs, approves, turns on and asks nothing.
    pub fn resume(&mut self, click: Click, tell: &mut dyn FnMut(&State)) -> State {
        self.asked = None;
        self.yes = None;
        let mut attempt = Attempt::new(click);
        attempt.opening = true;
        let state = match self.will.on() {
            Some(true) => self.run(&mut attempt, tell),
            None if self.was_in_use() => match self.commit(click) {
                Ok(()) => self.run(&mut attempt, tell),
                Err(state) => state,
            },
            None => State::Off,
            // Chilpa starts whatever is approved: this one is ended again.
            Some(false) => {
                self.host.stop();
                State::Off
            }
        };
        self.answer(click, state)
    }

    /// Whether that is anything to Moods: most of what is done in Plugins is
    /// done with another plugin, and most of the times there is a network
    /// again nothing waited for it.
    pub(crate) fn concerns(&self, notice: Notice) -> bool {
        match notice {
            Notice::Plugin => true,
            Notice::Plugins => self.known != self.host.installed().ok().map(|plugin| of(&plugin)),
            Notice::Network => self.last.1 == State::Offline,
        }
    }

    /// Something was done with the plugin in Plugins, or it came back. With
    /// Moods on it goes on as when Chilpa opens, and answers with where that
    /// ends; it does nothing over a question that is up.
    pub fn look_over(&mut self, click: Click, tell: &mut dyn FnMut(&State)) -> State {
        let will = &self.will;
        self.yes.take_if(|yes| !will.said(yes.click));
        // A yes that waits for "Try again" waits on, unless there is no use
        // for it any more.
        let waits = self.yes.is_some() && !matches!(self.host.installed(), Ok(Some(plugin)) if plugin.approved);
        if self.will.on() != Some(true) || self.asked.is_some() || waits {
            return self.settle();
        }
        self.yes = None;
        let mut attempt = Attempt::new(click);
        attempt.opening = true;
        let state = self.run(&mut attempt, tell);
        self.answer(click, state)
    }

    /// Has the plugin delete its models, and leaves it as `turned_off` does.
    /// It is for a listener who wants nothing of Moods left, and turned it
    /// off. `Err` says why they are still there.
    pub fn erase(&mut self) -> Result<(), String> {
        let gone = || Fault::Said(String::new());
        let done = match self.host.installed() {
            Ok(Some(plugin)) if plugin.approved => self.host.start().and_then(|()| self.press_delete()),
            // What was not approved cannot be asked, and what is not there
            // took its models with it.
            Ok(_) => Ok(()),
            Err(fault) => Err(fault),
        };
        self.settle();
        done.map_err(|fault| said(if fault == Fault::Changed { gone() } else { fault }))
    }

    fn press_delete(&self) -> Result<(), Fault> {
        let from = self.host.now();
        loop {
            let status = match self.host.call("analysis.status", json!({}), CALL) {
                Ok(status) => status,
                Err(Fault::Gone) if self.host.now().saturating_sub(from) < CALL => {
                    self.host.wait(LOOK);
                    continue;
                }
                Err(fault) => return Err(fault),
            };
            let form = self.host.call("settings.open", json!({}), CALL)?;
            // A download has to end first.
            let action = if Standing::read(&status) == Standing::Downloading { "cancel" } else { "delete" };
            if !offers(&form, action) {
                return Ok(());
            }
            self.host.call("settings.submit", json!({"revision": form["revision"], "action": action, "values": {}}), CALL)?;
            if self.host.now().saturating_sub(from) >= PATIENCE {
                return Err(Fault::Gone);
            }
        }
    }

    /// Ends what `Will::turn_off` left running: the plugin is turned off,
    /// which also ends a download of its own, and then its process. The
    /// models, the plugin and its approval stay. Late, for a listener who
    /// turned Moods on again since, it does nothing.
    pub fn turned_off(&mut self) -> State {
        self.settle()
    }

    /// What was answered last, and to which click: it is worth showing while
    /// the click stands.
    pub(crate) fn last(&self) -> &(Click, State) {
        &self.last
    }

    /// Hands a state over, if the click it answers still stands.
    fn answer(&mut self, click: Click, state: State) -> State {
        if !self.will.stands(click) {
            return self.settle();
        }
        self.last = (click, state.clone());
        state
    }

    /// Has nothing running while the switch is off, and lets go of what was
    /// asked before an off. It answers with where Moods stands.
    fn settle(&mut self) -> State {
        let off = self.will.on() == Some(false);
        if off {
            self.found = None;
            self.quiet();
        }
        // After the plugin, which may take a while to end: an off that came
        // meanwhile counts too.
        let will = &self.will;
        self.asked.take_if(|asked| !will.stands(asked.click));
        self.yes.take_if(|yes| !will.said(yes.click));
        if !self.will.stands(self.last.0) {
            self.last = (Click::NONE, State::Off);
        }
        if off && self.last.1 == State::Off {
            if let Err(detail) = self.will.save() {
                return State::Stopped { why: Why::Saving, detail };
            }
        }
        self.last.1.clone()
    }

    /// Before any step: the click still stands.
    fn still(&self, click: Click) -> Result<(), State> {
        if self.will.stands(click) { Ok(()) } else { Err(State::Off) }
    }

    /// Turns the switch on for an order that has all it needs.
    fn commit(&mut self, click: Click) -> Result<(), State> {
        let before = self.will.on();
        match self.will.turn_on(click) {
            Ok(true) => {
                if before != Some(true) {
                    self.found.get_or_insert(before);
                }
                Ok(())
            }
            Ok(false) => Err(State::Off),
            Err(detail) => Err(State::Stopped { why: Why::Saving, detail }),
        }
    }

    /// The same, for a listener who was told what else comes with it.
    fn commit_and_promise(&mut self, click: Click) -> Result<(), State> {
        let prefs = self.will.prefs();
        let before = prefs.promised();
        prefs.promise(true);
        self.commit(click).inspect_err(|_| prefs.promise(before))
    }

    /// The plugin as it is now, for a step that depends on it.
    fn plugin(&mut self) -> Result<Option<Installed>, State> {
        let plugin = self.host.installed();
        self.known = plugin.as_ref().ok().map(of);
        plugin.map_err(|fault| stopped(Why::Plugin, fault))
    }

    fn begin(&mut self, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) -> Result<State, State> {
        self.host.runs_here().map_err(|detail| State::Unavailable { detail })?;
        let plugin = self.plugin()?;
        if let Some(plugin) = &plugin {
            if let Some(offer) = self.newer(plugin, attempt)? {
                let shown = self.offered(&offer, Some(&plugin.manifest.version));
                if !self.yes.as_ref().is_some_and(|yes| yes.replaces(&plugin.revision) && same_shown(&yes.shown, &shown)) {
                    return Ok(self.ask(attempt.click, About::Offered { replaces: Some(plugin.revision.clone()) }, shown));
                }
            } else if !plugin.approved {
                return Ok(self.ask_installed(attempt.click, plugin));
            }
        } else if self.yes.is_none() {
            let offer = self.offer(attempt)?;
            let shown = self.offered(&offer, None);
            return Ok(self.ask(attempt.click, About::Offered { replaces: None }, shown));
        }
        self.commit_and_promise(attempt.click)?;
        Ok(self.run(attempt, tell))
    }

    fn run(&mut self, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) -> State {
        loop {
            if let Err(state) = self.step(attempt, tell) {
                return state;
            }
        }
    }

    /// Takes the step that is missing, or answers with where it ends.
    fn step(&mut self, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) -> Result<(), State> {
        self.still(attempt.click)?;
        let next = self.look(attempt)?;
        self.still(attempt.click)?;
        // Withdrawn in Plugins while it was being used: the next look sees.
        if matches!(next, Next::Install(_) | Next::Approve(..)) && !self.yes.as_ref().is_some_and(|yes| self.will.said(yes.click)) {
            self.yes = None;
            return Ok(());
        }
        tell(&next.state());
        self.still(attempt.click)?;
        self.act(next, attempt, tell)
    }

    fn look(&mut self, attempt: &mut Attempt) -> Result<Next, State> {
        if let Some((why, detail)) = &attempt.failed {
            return Err(State::Stopped { why: *why, detail: detail.clone() });
        }
        self.host.runs_here().map_err(|detail| State::Unavailable { detail })?;
        let plugin = self.plugin()?;
        self.still(attempt.click)?;
        let Some(plugin) = plugin else { return self.look_at_offer(attempt, true) };
        if let Some(yes) = &self.yes {
            if yes.replaces(&plugin.revision) {
                return self.look_at_offer(attempt, false);
            }
            let named = yes.names() == Some(&plugin.revision);
            // The size of the models is told by the catalog, which may have
            // changed. One the listener was never told is not a change.
            let models = self.models_of(&plugin);
            let agreed = plugin.manifest.asks_for().same_as(&yes.shown.asks) && (models.is_none() || models == yes.shown.models);
            // One approved meanwhile in Plugins is as good. One this yes put
            // in is not, when an approval left from before covers more.
            if !(named && agreed || plugin.approved && !named) {
                return Err(self.ask_installed(attempt.click, &plugin));
            }
            if !plugin.approved {
                if attempt.approve > TRIES {
                    return Err(stopped(Why::Plugin, Fault::Changed));
                }
                return Ok(Next::Approve(plugin.revision, plugin.manifest.asks_for()));
            }
            self.yes = None;
        }
        if !plugin.approved {
            return Err(State::Missing);
        }
        self.found = None;
        self.look_at_models(attempt)
    }

    /// The plugin is not there, or is to be replaced: whether it is to be
    /// installed.
    fn look_at_offer(&mut self, attempt: &mut Attempt, gone: bool) -> Result<Next, State> {
        let Some(yes) = &self.yes else { return Err(State::Missing) };
        // It was put in place, or said to be, and is not there.
        if attempt.installed && !self.host.offline() {
            return Err(stopped(Why::Package, Fault::Gone));
        }
        // A yes to a plugin that was here is not one to a download, and one to
        // replace it is not one to put it back.
        let here = yes.names().is_some() || gone && yes.shown.replaces.is_some();
        let about = if here { About::Offered { replaces: None } } else { yes.about.clone() };
        let replaces = yes.shown.replaces.clone().filter(|_| !here);
        let offer = self.offer(attempt)?;
        let shown = self.offered(&offer, replaces.as_deref());
        if here || !self.yes.as_ref().is_some_and(|yes| same_shown(&yes.shown, &shown)) {
            return Err(self.ask(attempt.click, about, shown));
        }
        Ok(Next::Install(Box::new(offer)))
    }

    /// The plugin is there and approved: what it says is missing.
    fn look_at_models(&mut self, attempt: &mut Attempt) -> Result<Next, State> {
        let from = attempt.silent_since.take().unwrap_or_else(|| self.host.now());
        let left = PATIENCE.saturating_sub(attempt.silence + self.host.now().saturating_sub(from));
        let status = match self.host.call("analysis.status", json!({}), CALL.min(left)) {
            Ok(status) => status,
            Err(Fault::Gone) => {
                let now = self.host.now();
                attempt.silence += now.saturating_sub(from);
                attempt.silent_since = Some(now);
                if attempt.silence >= PATIENCE {
                    return Err(stopped(Why::Plugin, Fault::Gone));
                }
                return Ok(Next::Start);
            }
            Err(fault) => return Err(stopped(Why::Plugin, fault)),
        };
        attempt.started = false;
        let problem = Fault::Said(status["error"].as_str().unwrap_or_default().into());
        let standing = Standing::read(&status);
        let was_on = attempt.was_on;
        attempt.was_on |= standing != Standing::Disabled;
        match standing {
            Standing::Ready => Err(State::Ready),
            // Off by its own settings, which are the listener's too.
            Standing::Disabled if attempt.opening || was_on => Err(State::Missing),
            Standing::Disabled if attempt.enable < TRIES => Ok(Next::Enable),
            Standing::Disabled => Err(stopped(Why::Plugin, problem)),
            Standing::Downloading => {
                attempt.was_fetching = true;
                self.look_at_download(attempt, &status["progress"])
            }
            // Cancelled by the listener the last time: it waits for them.
            Standing::Missing if attempt.opening && self.will.prefs().models_cancelled() => Err(State::Missing),
            Standing::Missing if self.host.offline() => Err(State::Offline),
            // Before it was asked, its error is of another time.
            Standing::Missing if !attempt.was_fetching && attempt.fetch < TRIES => Ok(Next::Fetch),
            Standing::Missing => Err(stopped(Why::Models, problem)),
        }
    }

    /// Whether a download still moves. While it does, a plugin that missed a
    /// call or two is not a silent one.
    fn look_at_download(&self, attempt: &mut Attempt, progress: &Value) -> Result<Next, State> {
        let now = self.host.now();
        let done = progress["done"].as_u64().unwrap_or_default();
        match attempt.furthest {
            Some((most, since)) if done <= most => {
                if now.saturating_sub(since) >= STALLED {
                    return Err(stopped(Why::Models, Fault::Gone));
                }
            }
            _ => {
                attempt.furthest = Some((done, now));
                attempt.silence = Duration::ZERO;
            }
        }
        Ok(Next::Wait(State::Models { share: share(progress) }))
    }

    fn act(&mut self, next: Next, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) -> Result<(), State> {
        match next {
            Next::Install(offer) => self.install(&offer, attempt, tell),
            Next::Approve(revision, asks) => {
                attempt.approve += 1;
                match self.host.approve(&revision, &asks) {
                    Ok(()) => self.yes = None,
                    // Another plugin took its place: the next look says what it asks for.
                    Err(Fault::Changed) => {}
                    Err(fault) => attempt.fail(Why::Plugin, fault),
                }
            }
            Next::Start => {
                let again = std::mem::replace(&mut attempt.started, true);
                match self.host.start() {
                    Ok(()) if !again => {}
                    Ok(()) | Err(Fault::Gone | Fault::Changed) => {
                        self.still(attempt.click)?;
                        self.host.wait(LOOK.min(PATIENCE.saturating_sub(attempt.silence)));
                    }
                    Err(fault) => attempt.fail(Why::Plugin, fault),
                }
            }
            Next::Enable => {
                attempt.enable += 1;
                self.wants_models();
                if let Some(form) = self.submit("enable", Why::Plugin, attempt)? {
                    attempt.was_on |= !offers(&form, "enable");
                    // Turned on without its models, it goes for them by itself.
                    attempt.was_fetching |= attempt.was_on && !offers(&form, "download");
                }
            }
            Next::Fetch => {
                attempt.fetch += 1;
                self.wants_models();
                if let Some(form) = self.submit("download", Why::Models, attempt)? {
                    attempt.was_fetching |= !offers(&form, "download");
                }
            }
            Next::Wait(_) => self.host.wait(LOOK),
        }
        Ok(())
    }

    fn install(&mut self, offer: &CatalogEntry, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) {
        let Some(yes) = &self.yes else { return };
        attempt.installed = true;
        let size = offer.package_bytes.unwrap_or_default();
        let (will, said, click) = (&self.will, yes.click, attempt.click);
        let stands = || will.stands(click) && will.said(said);
        let replaces = match &yes.about {
            About::Offered { replaces } => replaces.as_deref(),
            About::Installed(_) => None,
        };
        let done = self.host.install(offer, &Word { replaces, shown: &yes.shown.asks, stands: &stands }, &mut |bytes| {
            let goes_on = stands();
            if goes_on {
                tell(&State::Installing { share: bytes.and_then(|bytes| part(bytes, size)) });
            }
            goes_on
        });
        // Nothing was put in place, and the next look says what there is.
        attempt.installed = !matches!(done, Err(Fault::Left | Fault::Changed | Fault::Asks(_)));
        match done {
            Ok(revision) => {
                if let Some(yes) = &mut self.yes {
                    yes.put_in = Some(revision);
                }
            }
            // Taken back in Plugins: there is no yes to anything any more.
            Err(Fault::Left) if !self.will.said(said) => self.yes = None,
            Err(Fault::Changed) => {}
            Err(Fault::Asks(asks)) => self.really = Some((offer.digest.clone(), *asks)),
            // Without a network the next look says so.
            Err(_) if self.host.offline() => {}
            // One put in by hand meanwhile is asked about, not a failure.
            Err(fault) => {
                let yes = self.yes.as_ref();
                if !matches!(self.host.installed(), Ok(Some(plugin)) if !yes.is_some_and(|yes| yes.replaces(&plugin.revision))) {
                    attempt.fail(Why::Package, fault);
                }
            }
        }
    }

    /// Whatever was cancelled before, the models are wanted now. A note that
    /// cannot be saved costs a click the next time Chilpa opens.
    fn wants_models(&self) {
        let _ = self.will.prefs().pressed("download");
    }

    /// Presses one of the buttons of the plugin's own settings and answers
    /// with the form it leaves. A form that changed since it was opened comes
    /// back with the button still on it, and nothing done.
    fn submit(&self, action: &str, why: Why, attempt: &mut Attempt) -> Result<Option<Value>, State> {
        match press(&*self.host, action, CALL, || self.still(attempt.click))? {
            Ok(form) => return Ok(Some(form)),
            Err(fault @ Fault::Said(_)) => attempt.fail(why, fault),
            Err(_) => {}
        }
        Ok(None)
    }

    /// Turns the plugin off, which also ends a download of its own, and ends
    /// its process. One that would delete its models if it was turned off is
    /// only ended.
    fn quiet(&self) {
        let keeps = matches!(self.host.installed(), Ok(Some(plugin)) if version(&plugin.manifest.version) >= Some(KEEPS_ITS_MODELS));
        for _ in 0..if keeps { TRIES } else { 0 } {
            match self.host.call("analysis.status", json!({}), PARTING) {
                Ok(status) if Standing::read(&status) != Standing::Disabled => {
                    if !matches!(press(&*self.host, "disable", PARTING, || Ok(())), Ok(Ok(_))) {
                        break;
                    }
                }
                _ => break,
            }
        }
        self.host.stop();
    }

    /// Whether the plugin was in use before Moods had a switch.
    fn was_in_use(&self) -> bool {
        matches!(self.host.installed(), Ok(Some(plugin)) if plugin.approved)
            && self.host.call("analysis.status", json!({}), CALL).is_ok_and(|status| Standing::read(&status) != Standing::Disabled)
    }

    /// What the catalog offers with all there is to show of it, reading the
    /// catalog again, once, when the one kept does not say it.
    fn offer(&self, attempt: &mut Attempt) -> Result<CatalogEntry, State> {
        if self.host.offline() {
            return Err(State::Offline);
        }
        let mut offer = self.host.offer();
        if !offer.as_ref().is_some_and(told) && !attempt.refreshed {
            attempt.refreshed = true;
            self.still(attempt.click)?;
            self.host.refresh().map_err(|fault| stopped(Why::Details, fault))?;
            self.still(attempt.click)?;
            offer = self.host.offer();
        }
        let Some(offer) = offer else { return Err(State::Unavailable { detail: String::new() }) };
        if !offer.problem.is_empty() {
            return Err(stopped(Why::Package, Fault::Said(offer.problem)));
        }
        if told(&offer) { Ok(offer) } else { Err(stopped(Why::Details, Fault::Said(String::new()))) }
    }

    /// What the catalog has to take the place of a plugin from before
    /// `KEEPS_ITS_MODELS`. Without a newer one, or without a network, Moods
    /// goes on with the one there is.
    fn newer(&self, plugin: &Installed, attempt: &mut Attempt) -> Result<Option<CatalogEntry>, State> {
        let installed = version(&plugin.manifest.version);
        if installed >= Some(KEEPS_ITS_MODELS) || self.host.offline() {
            return Ok(None);
        }
        let better = |offer: &CatalogEntry| version(&offer.version) >= Some(KEEPS_ITS_MODELS) && offer.problem.is_empty() && told(offer);
        let mut offer = self.host.offer().filter(better);
        if offer.is_none() && !attempt.refreshed {
            attempt.refreshed = true;
            self.still(attempt.click)?;
            let _ = self.host.refresh();
            self.still(attempt.click)?;
            offer = self.host.offer().filter(better);
        }
        Ok(offer)
    }

    /// Bytes of the models of the plugin installed. The catalog's size is of
    /// the version it offers, and of no other.
    fn models_of(&self, plugin: &Installed) -> Option<u64> {
        self.host.offer().filter(|offer| offer.version == plugin.manifest.version).and_then(|offer| offer.extra_bytes)
    }

    fn ask_installed(&mut self, click: Click, plugin: &Installed) -> State {
        let shown = Consent {
            asks: plugin.manifest.asks_for(),
            notice: plugin.manifest.description.clone(),
            package: 0,
            replaces: None,
            models: self.models_of(plugin),
            changed: false,
            revision: 0,
        };
        self.ask(click, About::Installed(plugin.revision.clone()), shown)
    }

    /// What is shown of an entry that `told` said yes to: what its package
    /// asks for, where that was seen.
    fn offered(&self, offer: &CatalogEntry, replaces: Option<&str>) -> Consent {
        let mut shown = offered(offer, replaces);
        if let Some((_, asks)) = self.really.as_ref().filter(|(digest, _)| *digest == offer.digest) {
            shown.asks = asks.clone();
        }
        shown
    }

    /// Puts a question, which takes the place of any other and of any yes.
    fn ask(&mut self, click: Click, about: About, mut shown: Consent) -> State {
        self.questions += 1;
        shown.revision = self.questions;
        let yes = self.yes.take();
        shown.changed = yes.as_ref().is_some_and(|yes| !shown.asks.same_as(&yes.shown.asks));
        let worked = match (&self.asked, yes) {
            (Some(before), _) => before.worked,
            // About the same plugin, which is there as it was.
            (None, Some(yes)) if yes.about == about && yes.put_in.is_none() => yes.worked,
            (None, _) => self.last.1 == State::Ready,
        };
        self.asked = Some(Question { click, shown: shown.clone(), about, worked });
        State::Confirming(shown)
    }
}

/// Whether an entry says all there is to show: the permissions and both sizes.
fn told(offer: &CatalogEntry) -> bool {
    offer.package_bytes.is_some() && offer.extra_bytes.is_some() && offer.asks_for().is_some()
}

/// What tells one plugin installed from another.
fn of(plugin: &Option<Installed>) -> Option<(String, bool)> {
    plugin.as_ref().map(|plugin| (plugin.revision.clone(), plugin.approved))
}

/// What is shown of an entry that `told` said yes to, by its catalog.
fn offered(offer: &CatalogEntry, replaces: Option<&str>) -> Consent {
    Consent {
        asks: offer.asks_for().expect("an entry that says what it asks for"),
        notice: offer.description.clone(),
        package: offer.package_bytes.unwrap_or_default(),
        replaces: replaces.map(str::to_owned),
        models: offer.extra_bytes,
        changed: false,
        revision: 0,
    }
}

/// Whether two questions show the same.
fn same_shown(one: &Consent, other: &Consent) -> bool {
    one.asks.same_as(&other.asks)
        && (&one.notice, one.package, &one.replaces, one.models) == (&other.notice, other.package, &other.replaces, other.models)
}

/// The three numbers of a version. Anything else is older than all of them.
fn version(text: &str) -> Option<[u64; 3]> {
    let mut numbers = text.split(['-', '+']).next()?.split('.').map(str::parse);
    let version = [numbers.next()?.ok()?, numbers.next()?.ok()?, numbers.next()?.ok()?];
    numbers.next().is_none().then_some(version)
}

/// Opens the plugin's settings and presses `action`, if `still` lets it once
/// they are open.
fn press(host: &dyn Host, action: &str, time: Duration, still: impl Fn() -> Result<(), State>) -> Result<Result<Value, Fault>, State> {
    let form = match host.call("settings.open", json!({}), time) {
        Ok(form) => form,
        Err(fault) => return Ok(Err(fault)),
    };
    still()?;
    Ok(host.call("settings.submit", json!({"revision": form["revision"], "action": action, "values": {}}), time))
}

/// Whether a form has that button on it.
fn offers(form: &Value, action: &str) -> bool {
    form["form"]["actions"].as_array().is_some_and(|actions| actions.iter().any(|one| one["key"] == action))
}

fn stopped(why: Why, fault: Fault) -> State {
    State::Stopped { why, detail: said(fault) }
}

fn said(fault: Fault) -> String {
    match fault {
        Fault::Said(reason) => reason,
        Fault::Gone | Fault::Changed | Fault::Left | Fault::Asks(_) => String::new(),
    }
}

/// How much of `total` has come, when both are known.
fn part(done: u64, total: u64) -> Option<f32> {
    (total > 0).then(|| (done as f64 / total as f64).min(1.0) as f32)
}

fn share(progress: &Value) -> Option<f32> {
    part(progress["done"].as_u64()?, progress["total"].as_u64()?)
}

/// What the plugin says of itself in `analysis.status`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    Disabled,
    Missing,
    Downloading,
    Ready,
}

impl Standing {
    /// By its `state`, or by the flags a version before it had answers with.
    fn read(status: &Value) -> Self {
        match status["state"].as_str() {
            Some("disabled") => Standing::Disabled,
            Some("missing") => Standing::Missing,
            Some("downloading") => Standing::Downloading,
            Some("ready") => Standing::Ready,
            _ if status["enabled"] != true => Standing::Disabled,
            _ if status["downloading"] == true => Standing::Downloading,
            _ if status["ready"] == true => Standing::Ready,
            _ => Standing::Missing,
        }
    }
}
