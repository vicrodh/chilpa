//! What the listener is shown of Moods, one at a time, whichever screen shows
//! it. Whoever draws it writes the words: here are only which one it is and
//! the numbers that go in it.

use crate::setup::{Consent, State, Why};
use chilpa_plugin::Capability;
use chilpa_sonic::{Doing, Standing, State as Pass};
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    /// `unsaved` says that Moods was turned off and the choice is not on the
    /// disk yet: it could be on the next time Chilpa opens.
    Off { unsaved: bool },
    /// No plugin can run here, or there is none for this system.
    Unavailable { detail: String },
    Offline,
    Confirming(Consent),
    Installing { share: Option<f32> },
    Models { share: Option<f32> },
    /// `pass` when Moods is ready and the library is about to be listened to,
    /// and not while its plugin is approved and started.
    Preparing { pass: bool },
    /// `played` while it still hears what the listener has played, and `left`
    /// is about how long that part takes.
    Hearing { played: bool, left: Option<Duration> },
    /// What is left cannot be reached now, and it goes on when it can: `away`
    /// tracks of a folder that is not there.
    Away { away: usize },
    Paused,
    Finished,
    /// There is not one track on this computer.
    Empty,
    Stopped { why: Why, detail: String },
    /// Moods is on, and its plugin is off, was removed or was never finished
    /// putting in.
    Missing,
}

/// What a face is worked out from.
pub(crate) struct Seen<'a> {
    pub(crate) on: Option<bool>,
    pub(crate) unsaved: bool,
    /// What `Setup` answered last, when its click still stands.
    pub(crate) setup: Option<&'a State>,
    /// `None` until the library is read.
    pub(crate) standing: Option<&'a Standing>,
    pub(crate) doing: Doing,
    pub(crate) left: Option<Duration>,
}

const PREPARING: Face = Face::Preparing { pass: true };

impl Face {
    pub(crate) fn of(seen: &Seen) -> Self {
        let Some(setup) = seen.setup else {
            // Chilpa is opening, or an order was not taken up yet.
            return if seen.on == Some(true) { Face::Preparing { pass: false } } else { Face::Off { unsaved: seen.unsaved } };
        };
        match setup.clone() {
            State::Off => Face::Off { unsaved: seen.unsaved },
            State::Unavailable { detail } => Face::Unavailable { detail },
            State::Offline => Face::Offline,
            State::Confirming(consent) => Face::Confirming(consent),
            State::Installing { share } => Face::Installing { share },
            State::Models { share } => Face::Models { share },
            State::Preparing => Face::Preparing { pass: false },
            State::Missing => Face::Missing,
            State::Stopped { why, detail } => Face::Stopped { why, detail },
            State::Ready => Self::of_the_pass(seen),
        }
    }

    fn of_the_pass(seen: &Seen) -> Self {
        let Some(standing) = seen.standing else { return PREPARING };
        let hearing = Face::Hearing { played: standing.played_done < standing.played, left: seen.left };
        match (standing.state, seen.doing) {
            // One on its way out still says that it hears.
            (Pass::Paused, _) => Face::Paused,
            (_, Doing::Hearing) => hearing,
            // One that goes on by itself is not worth a word before it hears
            // something, unless there is nothing better to say.
            (_, Doing::Preparing { asked: true }) => PREPARING,
            (Pass::Running, _) => hearing,
            (Pass::Away, _) => Face::Away { away: standing.away },
            (Pass::Stopped, _) => Face::Stopped { why: Why::Listening, detail: standing.reason.clone() },
            _ if standing.total == 0 => Face::Empty,
            (Pass::Finished, _) => Face::Finished,
            (Pass::Never | Pass::Interrupted, _) => PREPARING,
        }
    }

    /// Its name in the document the screens read.
    pub fn key(&self) -> &'static str {
        match self {
            Face::Off { .. } => "off",
            Face::Unavailable { .. } => "unavailable",
            Face::Offline => "offline",
            Face::Confirming(_) => "confirming",
            Face::Installing { .. } => "installing",
            Face::Models { .. } => "models",
            Face::Preparing { .. } => "preparing",
            Face::Hearing { .. } => "hearing",
            Face::Away { .. } => "away",
            Face::Paused => "paused",
            Face::Finished => "finished",
            Face::Empty => "empty",
            Face::Stopped { .. } => "stopped",
            Face::Missing => "missing",
        }
    }

    /// What the listener can do about it, by the name of the method of
    /// `Moods` that does it, the first thing first.
    pub fn actions(&self) -> &'static [&'static str] {
        match self {
            Face::Off { unsaved: false } => &["ask"],
            Face::Off { unsaved: true } => &["ask", "off"],
            Face::Confirming(_) => &["accept", "decline"],
            Face::Installing { .. } | Face::Models { .. } | Face::Preparing { pass: false } => &["cancel"],
            Face::Hearing { .. } | Face::Preparing { pass: true } => &["pause"],
            Face::Away { .. } => &["pause", "resume"],
            Face::Paused => &["resume"],
            Face::Offline | Face::Missing => &["ask"],
            Face::Stopped { why: Why::Listening, .. } => &["resume"],
            Face::Stopped { .. } => &["ask"],
            Face::Unavailable { .. } | Face::Finished | Face::Empty => &[],
        }
    }

    /// Whether it changes by itself: a line that shows it has to look again.
    pub fn working(&self) -> bool {
        matches!(self, Face::Installing { .. } | Face::Models { .. } | Face::Preparing { .. } | Face::Hearing { .. })
    }

    /// Only what this one says, beside its name.
    pub(crate) fn details(&self) -> Value {
        match self {
            Face::Off { unsaved } => json!({"unsaved": unsaved}),
            Face::Unavailable { detail } => json!({"detail": detail}),
            Face::Confirming(consent) => asked(consent),
            Face::Installing { share } | Face::Models { share } => json!({"share": share}),
            Face::Hearing { played, left } => json!({"hears": if *played { "played" } else { "rest" }, "seconds_left": left.map(|left| left.as_secs())}),
            Face::Away { away } => json!({"away": away}),
            Face::Stopped { why, detail } => json!({"why": why.key(), "detail": detail}),
            Face::Offline | Face::Preparing { .. } | Face::Paused | Face::Finished | Face::Empty | Face::Missing => json!({}),
        }
    }
}

/// Everything there is to show in the question. A capability with no words of
/// its own is never left out: `says` tells it as the plugin screen does.
fn asked(consent: &Consent) -> Value {
    let runtime = consent.asks.runtime;
    let permissions: Vec<_> = consent.asks.capabilities.iter().map(|capability| {
        let (kind, domains) = match capability {
            Capability::Network { domains } => ("network", domains.clone()),
            Capability::Storage => ("storage", Vec::new()),
            _ => ("other", Vec::new()),
        };
        json!({"kind": kind, "domains": domains, "says": capability.describe_for(runtime)})
    }).collect();
    json!({
        "revision": consent.revision,
        "permissions": permissions,
        "runtime": runtime,
        "account": consent.asks.auth.as_ref().map(|auth| auth.host()),
        "notice": consent.notice,
        "package_bytes": consent.package,
        "size": match consent.package + consent.models.unwrap_or(0) { 0 => String::new(), bytes => crate::words::size(bytes) },
        "models_bytes": consent.models,
        "replaces": consent.replaces,
        "changed": consent.changed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn standing(state: Pass) -> Standing {
        Standing { state, reason: String::new(), done: 300, given_up: 2, total: 1000, played: 200, played_done: 200, on_servers: 40, away: 0 }
    }

    fn seen<'a>(setup: &'a State, standing: Option<&'a Standing>, doing: Doing) -> Face {
        Face::of(&Seen { on: Some(true), unsaved: false, setup: Some(setup), standing, doing, left: None })
    }

    #[test]
    fn every_state_has_a_face_of_its_own() {
        let ready = State::Ready;
        let rest = Face::Hearing { played: false, left: None };
        for (state, doing, face) in [
            (Pass::Never, Doing::Nothing, PREPARING),
            (Pass::Interrupted, Doing::Preparing { asked: false }, PREPARING),
            (Pass::Interrupted, Doing::Preparing { asked: true }, PREPARING),
            (Pass::Running, Doing::Hearing, rest.clone()),
            (Pass::Running, Doing::Nothing, rest.clone()),
            // The library was read before it began, or before it ended.
            (Pass::Finished, Doing::Hearing, rest.clone()),
            (Pass::Stopped, Doing::Hearing, rest),
            (Pass::Paused, Doing::Hearing, Face::Paused),
            (Pass::Paused, Doing::Nothing, Face::Paused),
            (Pass::Finished, Doing::Nothing, Face::Finished),
            (Pass::Finished, Doing::Preparing { asked: false }, Face::Finished),
        ] {
            assert_eq!(seen(&ready, Some(&standing(state)), doing), face, "{state:?}, {doing:?}");
        }
        assert_eq!(seen(&ready, None, Doing::Nothing), PREPARING, "until the library is read");
        let away = Standing { away: 12, ..standing(Pass::Away) };
        assert_eq!(seen(&ready, Some(&away), Doing::Nothing), Face::Away { away: 12 });
        let failed = Standing { reason: "it stopped".into(), ..standing(Pass::Stopped) };
        assert_eq!(seen(&ready, Some(&failed), Doing::Nothing), Face::Stopped { why: Why::Listening, detail: "it stopped".into() });
        let played = Standing { played_done: 3, ..standing(Pass::Running) };
        assert_eq!(seen(&ready, Some(&played), Doing::Hearing), Face::Hearing { played: true, left: None });
        for state in [Pass::Never, Pass::Finished] {
            let none = Standing { done: 0, total: 0, played: 0, played_done: 0, ..standing(state) };
            assert_eq!(seen(&ready, Some(&none), Doing::Nothing), Face::Empty);
        }

        // Before it is ready, the library says nothing.
        let paused = standing(Pass::Paused);
        for (state, face) in [
            (State::Off, Face::Off { unsaved: false }),
            (State::Offline, Face::Offline),
            (State::Missing, Face::Missing),
            (State::Preparing, Face::Preparing { pass: false }),
            (State::Installing { share: Some(0.5) }, Face::Installing { share: Some(0.5) }),
            (State::Models { share: None }, Face::Models { share: None }),
            (State::Stopped { why: Why::Models, detail: "no".into() }, Face::Stopped { why: Why::Models, detail: "no".into() }),
        ] {
            assert_eq!(seen(&state, Some(&paused), Doing::Hearing), face);
        }
    }

    #[test]
    fn what_was_not_answered_yet_follows_the_switch() {
        let of = |on, unsaved| Face::of(&Seen { on, unsaved, setup: None, standing: None, doing: Doing::Nothing, left: None });
        assert_eq!(of(Some(true), false), Face::Preparing { pass: false });
        assert_eq!(of(None, false), Face::Off { unsaved: false });
        assert_eq!(of(Some(false), true), Face::Off { unsaved: true });
    }

    #[test]
    fn one_that_waits_for_tracks_can_be_stopped_as_well_as_tried() {
        assert_eq!(Face::Away { away: 1 }.actions(), ["pause", "resume"]);
        assert!(!Face::Away { away: 1 }.working(), "nothing happens until the folder is back");
    }

    #[test]
    fn a_question_leaves_nothing_out() {
        let asks = crate::fixtures::manifest("0.1.4", crate::fixtures::greedy()).asks_for();
        let consent = Consent { asks, notice: "Notice".into(), package: 45, models: None, replaces: Some("0.1.3".into()), changed: true, revision: 7 };
        let said = Face::Confirming(consent).details();
        let kinds: Vec<_> = said["permissions"].as_array().unwrap().iter().map(|one| one["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, ["storage", "network", "other"]);
        assert_eq!(said["permissions"][1]["domains"][0], "models.example.org");
        assert!(said["permissions"].as_array().unwrap().iter().all(|one| !one["says"].as_str().unwrap().is_empty()));
        assert_eq!((&said["revision"], &said["package_bytes"], &said["models_bytes"]), (&json!(7), &json!(45), &Value::Null));
        assert_eq!((&said["replaces"], &said["changed"]), (&json!("0.1.3"), &json!(true)));
    }
}
