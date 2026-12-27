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
//! One rule stands over the rest: nothing is installed, approved or turned on
//! without a click of this session, and a plugin is approved only when its own
//! manifest asks for exactly what the listener was shown and said yes to.

// An `Err(State)` here is where an order ends, once, and not a failure.
#![allow(clippy::result_large_err)]

use crate::host::{Fault, Host, Installed};
use crate::will::{Click, Will};
use chilpa_plugin::catalog::CatalogEntry;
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

/// The question that is up.
struct Question {
    revision: u64,
    /// The click that led to it. Turned off since, nobody asks it any more.
    click: Click,
    asks: Asked,
    /// The revision of the plugin it is about, when one is installed.
    about: Option<String>,
}

/// What the listener said yes to. It is spent by the approval it was for.
struct Yes {
    click: Click,
    asks: Asked,
    /// The only plugin it approves: the one it was asked about, or the one it
    /// had installed. `None` until there is one.
    names: Option<String>,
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
    /// The switch is on only because of an order that never got as far as an
    /// approved plugin.
    trying: bool,
    /// What was answered last, and to which click.
    last: (Click, State),
}

impl Setup {
    pub fn new(host: Arc<dyn Host>, will: Arc<Will>) -> Self {
        Self { host, will, questions: 0, asked: None, yes: None, trying: false, last: (Click::NONE, State::Off) }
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
        self.yes.take_if(|yes| yes.names.is_some() || !will.stands(yes.click));
        let mut attempt = Attempt::new(click);
        let state = self.begin(&mut attempt, tell).unwrap_or_else(|state| state);
        self.answer(click, state)
    }

    /// The listener said yes to the question `revision`. An answer to any
    /// other question, or a second one to the same, does nothing.
    pub fn accept(&mut self, click: Click, revision: u64, tell: &mut dyn FnMut(&State)) -> State {
        let will = &self.will;
        let answered = self.asked.take_if(|asked| asked.revision == revision && will.stands(asked.click) && will.stands(click));
        let Some(Question { asks, about, .. }) = answered else { return self.settle() };
        self.yes = Some(Yes { click, asks, names: about });
        let mut attempt = Attempt::new(click);
        let state = self.commit(click).map_or_else(|state| state, |()| self.run(&mut attempt, tell));
        self.answer(click, state)
    }

    /// The listener said "Not now" to the question `revision`. Moods is left
    /// as the question found it: off, or on with its plugin still missing.
    pub fn decline(&mut self, revision: u64) -> State {
        let will = &self.will;
        let Some(asked) = self.asked.take_if(|asked| asked.revision == revision && will.stands(asked.click)) else {
            return self.settle();
        };
        if self.will.on() == Some(true) && !self.trying {
            return self.answer(asked.click, State::Missing);
        }
        self.trying = false;
        let state = match self.will.leave_off() {
            Ok(()) => State::Off,
            Err(detail) => State::Stopped { why: Why::Saving, detail },
        };
        self.quiet();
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
            // Chilpa starts whatever is approved: this one is ended again.
            _ => {
                self.host.stop();
                State::Off
            }
        };
        self.answer(click, state)
    }

    /// Ends what `Will::turn_off` left running: the plugin is turned off,
    /// which also ends a download of its own, and then its process. The
    /// models, the plugin and its approval stay. Late, for a listener who
    /// turned Moods on again since, it does nothing.
    pub fn turned_off(&mut self) -> State {
        self.settle()
    }

    /// Hands a state over, if the click it answers still stands.
    fn answer(&mut self, click: Click, state: State) -> State {
        if !self.will.stands(click) {
            return self.settle();
        }
        self.last = (click, state.clone());
        state
    }

    /// Has nothing running while the switch is not on, and lets go of what
    /// was asked before an off. It answers with where Moods stands.
    fn settle(&mut self) -> State {
        let off = self.will.on() != Some(true);
        if off {
            self.trying = false;
            self.quiet();
        }
        // After the plugin, which may take a while to end: an off that came
        // meanwhile counts too.
        let will = &self.will;
        self.asked.take_if(|asked| !will.stands(asked.click));
        self.yes.take_if(|yes| !will.stands(yes.click));
        if !self.will.stands(self.last.0) {
            self.last = (Click::NONE, State::Off);
        }
        if off && self.last.1 == State::Off {
            if let Err(detail) = self.will.leave_off() {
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
        let before = self.will.on() == Some(true);
        match self.will.turn_on(click) {
            Ok(true) => {
                self.trying |= !before;
                Ok(())
            }
            Ok(false) => Err(State::Off),
            Err(detail) => Err(State::Stopped { why: Why::Saving, detail }),
        }
    }

    fn begin(&mut self, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) -> Result<State, State> {
        self.host.runs_here().map_err(|detail| State::Unavailable { detail })?;
        match self.host.installed().map_err(|fault| stopped(Why::Plugin, fault))? {
            Some(plugin) if !plugin.approved => {
                let changed = self.yes.as_ref().is_some_and(|yes| !same(&plugin.manifest.asks_for(), &yes.asks));
                return Ok(self.ask_installed(attempt.click, &plugin, changed));
            }
            None if self.yes.is_none() => {
                let (offer, asks) = self.offer(attempt)?;
                return Ok(self.ask_offered(attempt.click, &offer, asks, false));
            }
            Some(_) | None => {}
        }
        self.commit(attempt.click)?;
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
        tell(&next.state());
        self.still(attempt.click)?;
        self.act(next, attempt, tell)
    }

    fn look(&mut self, attempt: &mut Attempt) -> Result<Next, State> {
        if let Some((why, detail)) = &attempt.failed {
            return Err(State::Stopped { why: *why, detail: detail.clone() });
        }
        self.host.runs_here().map_err(|detail| State::Unavailable { detail })?;
        let plugin = self.host.installed().map_err(|fault| stopped(Why::Plugin, fault))?;
        self.still(attempt.click)?;
        let Some(plugin) = plugin else { return self.look_at_offer(attempt) };
        if let Some(yes) = &self.yes {
            let asks = plugin.manifest.asks_for();
            let named = yes.names.as_ref() == Some(&plugin.revision);
            let agreed = same(&asks, &yes.asks);
            // One approved meanwhile in Plugins is as good. One this yes put
            // in is not, when an approval left from before covers more.
            if !(named && agreed || plugin.approved && !named) {
                return Err(self.ask_installed(attempt.click, &plugin, !agreed));
            }
            if !plugin.approved {
                if attempt.approve > TRIES {
                    return Err(stopped(Why::Plugin, Fault::Changed));
                }
                return Ok(Next::Approve(plugin.revision, asks));
            }
            self.yes = None;
        }
        if !plugin.approved {
            return Err(State::Missing);
        }
        self.trying = false;
        self.look_at_models(attempt)
    }

    /// There is no plugin: whether it is to be installed.
    fn look_at_offer(&mut self, attempt: &mut Attempt) -> Result<Next, State> {
        let Some((accepted, here)) = self.yes.as_ref().map(|yes| (yes.asks.clone(), yes.names.is_some())) else { return Err(State::Missing) };
        // It was put in place, or said to be, and is not there.
        if attempt.installed && !self.host.offline() {
            return Err(stopped(Why::Package, Fault::Gone));
        }
        let (offer, asks) = self.offer(attempt)?;
        // A yes to a plugin that was here is not one to a download.
        if here || !same(&asks, &accepted) {
            let changed = !same(&asks, &accepted);
            return Err(self.ask_offered(attempt.click, &offer, asks, changed));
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
                if let Some(form) = self.submit("enable", Why::Plugin, attempt)? {
                    attempt.was_on |= !offers(&form, "enable");
                    // Turned on without its models, it goes for them by itself.
                    attempt.was_fetching |= attempt.was_on && !offers(&form, "download");
                }
            }
            Next::Fetch => {
                attempt.fetch += 1;
                if let Some(form) = self.submit("download", Why::Models, attempt)? {
                    attempt.was_fetching |= !offers(&form, "download");
                }
            }
            Next::Wait(_) => self.host.wait(LOOK),
        }
        Ok(())
    }

    fn install(&mut self, offer: &CatalogEntry, attempt: &mut Attempt, tell: &mut dyn FnMut(&State)) {
        attempt.installed = true;
        let size = offer.package_bytes.unwrap_or_default();
        let will = &self.will;
        let done = self.host.install(offer, &mut |bytes| {
            if will.stands(attempt.click) {
                tell(&State::Installing { share: part(bytes, size) });
            }
            will.stands(attempt.click)
        });
        match done {
            Ok(revision) => {
                if let Some(yes) = &mut self.yes {
                    yes.names = Some(revision);
                }
            }
            // Without a network the next look says so.
            Err(_) if self.host.offline() => {}
            // One put in by hand meanwhile is asked about, not a failure.
            Err(fault) => {
                if !matches!(self.host.installed(), Ok(Some(_))) {
                    attempt.fail(Why::Package, fault);
                }
            }
        }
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
    /// its process.
    fn quiet(&self) {
        for _ in 0..TRIES {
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
    fn offer(&self, attempt: &mut Attempt) -> Result<(CatalogEntry, Asked), State> {
        if self.host.offline() {
            return Err(State::Offline);
        }
        let mut offer = self.host.offer();
        if offer.as_ref().and_then(told).is_none() && !attempt.refreshed {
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
        match told(&offer) {
            Some(asks) => Ok((offer, asks)),
            None => Err(stopped(Why::Details, Fault::Said(String::new()))),
        }
    }

    fn ask_offered(&mut self, click: Click, offer: &CatalogEntry, asks: Asked, changed: bool) -> State {
        let notice = offer.description.clone();
        let consent = Consent { asks, notice, package: offer.package_bytes.unwrap_or_default(), models: offer.extra_bytes, changed, revision: 0 };
        self.ask(click, None, consent)
    }

    fn ask_installed(&mut self, click: Click, plugin: &Installed, changed: bool) -> State {
        // The catalog's size is of the version it offers, and of no other.
        let models = self.host.offer().filter(|offer| offer.version == plugin.manifest.version).and_then(|offer| offer.extra_bytes);
        let notice = plugin.manifest.description.clone();
        let consent = Consent { asks: plugin.manifest.asks_for(), notice, package: 0, models, changed, revision: 0 };
        self.ask(click, Some(plugin.revision.clone()), consent)
    }

    /// Puts a question, which takes the place of any other and of any yes.
    fn ask(&mut self, click: Click, about: Option<String>, mut consent: Consent) -> State {
        self.questions += 1;
        consent.revision = self.questions;
        self.yes = None;
        self.asked = Some(Question { revision: consent.revision, click, asks: consent.asks.clone(), about });
        State::Confirming(consent)
    }
}

/// What an entry asks for, when it says all there is to show: the
/// permissions and both sizes.
fn told(offer: &CatalogEntry) -> Option<Asked> {
    offer.package_bytes.and(offer.extra_bytes)?;
    offer.asks_for()
}

/// Whether two plugins ask for the same, neither more nor less.
fn same(one: &Asked, other: &Asked) -> bool {
    one.beyond(other).is_empty() && other.beyond(one).is_empty()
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
        Fault::Gone | Fault::Changed | Fault::Left => String::new(),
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
