//! What Moods says of itself, in one place: the line of its page and the rows
//! of Settings say the same thing in the same words.

use crate::face::Face;
use crate::prefs::{Speed, Tracks};
use crate::setup::Why;
use chilpa_sonic::Standing;
use serde_json::{json, Value};
use std::time::Duration;

/// How Moods stands, for whoever has a line for it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    /// What it is doing, or what is wrong. Empty with nothing to say.
    pub title: String,
    pub detail: String,
    /// How much is done, from 0 to 1, when it can be told.
    pub share: Option<f64>,
    /// Something is wrong, and it is not a wait or a choice.
    pub failed: bool,
    /// What can be pressed, by the name of the method of `Moods`, and what it
    /// is called here.
    pub buttons: Vec<(&'static str, String)>,
}

/// A row of Settings, but for its name.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// It has no place while Moods is as it is.
    pub hidden: bool,
    /// Empty when what it always says is enough.
    pub description: String,
    pub value: String,
    /// The label of its button.
    pub action: String,
    /// What it can be, and how each is called.
    pub options: Vec<(&'static str, String)>,
}

fn joined(parts: impl IntoIterator<Item = String>) -> String {
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}

fn share(done: usize, total: usize) -> Option<f64> {
    (total > 0).then(|| done as f64 / total as f64)
}

/// "about 6 min left".
fn left(time: Option<Duration>) -> String {
    let Some(time) = time else { return String::new() };
    let minutes = time.as_secs().div_ceil(60);
    match minutes {
        0 | 1 => chilpa_i18n::t("less than a minute left"),
        2..=90 => chilpa_i18n::t_args("about {} min left", &[&minutes.to_string()]),
        _ => chilpa_i18n::t_args("about {} h left", &[&(minutes as f64 / 60.0).round().to_string()]),
    }
}

/// A size as a download is spoken of.
pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1e6;
    if megabytes >= 1000.0 { format!("{:.1} GB", megabytes / 1000.0) } else { format!("{} MB", megabytes.ceil().max(1.0)) }
}

fn on_servers(standing: &Standing) -> String {
    match standing.on_servers {
        0 => String::new(),
        tracks => chilpa_i18n::tf("{} track on servers isn't included.", "{} tracks on servers aren't included.", tracks as i64, &[&tracks.to_string()]),
    }
}

fn label(face: &Face, action: &str) -> String {
    match (action, face) {
        ("ask", Face::Off { .. }) => chilpa_i18n::t("Turn on Moods"),
        ("ask", Face::Missing) => chilpa_i18n::t("Turn it back on"),
        ("pause", _) => chilpa_i18n::t("Pause"),
        ("resume", Face::Paused) => chilpa_i18n::t("Resume"),
        ("accept", _) => chilpa_i18n::t("Turn on"),
        ("decline", _) => chilpa_i18n::t("Not now"),
        ("cancel", _) => chilpa_i18n::t("Cancel"),
        _ => chilpa_i18n::t("Try again"),
    }
}

fn wrong(why: Why) -> String {
    match why {
        Why::Details | Why::Package | Why::Models => chilpa_i18n::t("The download didn't finish."),
        Why::Plugin | Why::Listening => chilpa_i18n::t("Moods stopped."),
        Why::Saving => chilpa_i18n::t("That change couldn't be saved."),
    }
}

/// The line of the page. `trouble` is why the last thing asked was not done.
pub fn line(face: &Face, standing: Option<&Standing>, forgetting: bool, trouble: &str) -> Line {
    let say = |title: String, detail: String| Line { title, detail, ..Line::default() };
    if forgetting {
        return say(chilpa_i18n::t("Removing what Moods learned…"), String::new());
    }
    let mut line = match face {
        Face::Off { unsaved: true } => Line { failed: true, ..say(chilpa_i18n::t("That change couldn't be saved."), String::new()) },
        Face::Off { unsaved: false } | Face::Finished => Line::default(),
        Face::Unavailable { detail } => say(chilpa_i18n::t("Not available on this system yet"), detail.clone()),
        Face::Offline => say(chilpa_i18n::t("Moods needs a connection for its first download."), chilpa_i18n::t("Offline mode is on.")),
        Face::Confirming(_) => Line::default(),
        Face::Installing { share } => Line { share: share.map(f64::from), ..say(chilpa_i18n::t("Downloading Moods"), String::new()) },
        Face::Models { share } => Line { share: share.map(f64::from), ..say(chilpa_i18n::t("Downloading the listening models"), String::new()) },
        Face::Preparing { .. } => say(chilpa_i18n::t("Getting your music ready…"), String::new()),
        Face::Hearing { played, left: time } => hearing(standing, *played, *time),
        Face::Away { away } => say(
            chilpa_i18n::tf("{} track cannot be reached now. Moods goes on when it is.", "{} tracks cannot be reached now. Moods goes on when they are.", *away as i64, &[&away.to_string()]),
            String::new()),
        Face::Paused => say(chilpa_i18n::t("Paused. What is ready keeps working."), String::new()),
        Face::Empty => say(chilpa_i18n::t("Moods works with music files on this computer."), standing.map(on_servers).unwrap_or_default()),
        Face::Stopped { why, detail } => Line { failed: true, ..say(wrong(*why), detail.clone()) },
        Face::Missing => say(chilpa_i18n::t("The Mood plugin is off or was removed. Your mixes still play."), String::new()),
    };
    if !trouble.is_empty() {
        line = Line { failed: true, ..say(chilpa_i18n::t("Moods couldn't do that."), if trouble == "busy" { chilpa_i18n::t("It was still listening. Try again in a moment.") } else { trouble.into() }) };
    }
    if !matches!(face, Face::Confirming(_)) {
        line.buttons = face.actions().iter().map(|action| (*action, label(face, action))).collect();
    }
    line
}

/// First what was played, which is what the first mixes are made of, and then
/// the rest, which nobody has to wait for.
fn hearing(standing: Option<&Standing>, played: bool, time: Option<Duration>) -> Line {
    let Some(standing) = standing else { return Line { title: chilpa_i18n::t("Getting your music ready…"), ..Line::default() } };
    let count = |done: usize, total: usize| chilpa_i18n::t_args("{} of {}", &[&done.to_string(), &total.to_string()]);
    if played {
        return Line {
            title: joined([chilpa_i18n::t("Listening to what you've played"), count(standing.played_done, standing.played), left(time)]),
            detail: chilpa_i18n::t("You can play these now. They grow as more tracks are ready."),
            share: share(standing.played_done, standing.played),
            ..Line::default()
        };
    }
    let detail = match standing.played {
        0 => chilpa_i18n::t("You can play these now. They grow as more tracks are ready."),
        played => chilpa_i18n::t_args("Ready for the {} tracks you've played. The other {} join in the background.",
            &[&played.to_string(), &standing.total.saturating_sub(played).to_string()]),
    };
    Line { title: joined([chilpa_i18n::t("Listening to the rest of your library"), left(time)]), detail, share: share(standing.done, standing.total), ..Line::default() }
}

/// The row that says how it goes. Its button is the first thing that can be
/// done about it.
pub fn progress(line: &Line, face: &Face, standing: Option<&Standing>) -> Row {
    let ready = standing.filter(|standing| standing.total > 0)
        .map(|standing| chilpa_i18n::t_args("{} of {} tracks ready", &[&standing.done.to_string(), &standing.total.to_string()])).unwrap_or_default();
    let said = match face {
        Face::Hearing { left: time, .. } => left(*time),
        _ => line.title.clone(),
    };
    let servers = standing.filter(|_| !matches!(face, Face::Empty)).map(on_servers).unwrap_or_default();
    Row {
        hidden: matches!(face, Face::Off { .. } | Face::Confirming(_)),
        description: [joined([ready, said]), if matches!(face, Face::Hearing { .. }) { String::new() } else { line.detail.clone() }, servers]
            .into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n"),
        value: match face {
            Face::Hearing { .. } => standing.and_then(|standing| share(standing.done, standing.total)),
            _ => line.share,
        }.map(|share| share.to_string()).unwrap_or_default(),
        action: line.buttons.first().map(|(_, label)| label.clone()).unwrap_or_default(),
        options: Vec::new(),
    }
}

pub fn tracks() -> Vec<(&'static str, String)> {
    Tracks::ALL.into_iter().map(|tracks| (tracks.key(), match tracks {
        Tracks::Everything => chilpa_i18n::t("Played first, then everything"),
        Tracks::Played => chilpa_i18n::t("Only what I've played"),
    })).collect()
}

pub fn speeds() -> Vec<(&'static str, String)> {
    Speed::ALL.into_iter().map(|speed| (speed.key(), match speed {
        Speed::Quiet => chilpa_i18n::t("Quiet"),
        Speed::Faster => chilpa_i18n::t("Faster"),
    })).collect()
}

impl Line {
    pub(crate) fn document(&self) -> Value {
        json!({
            "title": self.title,
            "detail": self.detail,
            "share": self.share,
            "failed": self.failed,
            "buttons": self.buttons.iter().map(|(act, text)| json!({"act": act, "text": text})).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_sonic::State;

    fn standing() -> Standing {
        Standing { state: State::Running, reason: String::new(), done: 340, given_up: 0, total: 27797, played: 2264, played_done: 340, on_servers: 4120, away: 0 }
    }

    fn said(face: Face) -> Line {
        line(&face, Some(&standing()), false, "")
    }

    fn pressed(line: &Line) -> Vec<(&str, &str)> {
        line.buttons.iter().map(|(act, label)| (*act, label.as_str())).collect()
    }

    #[test]
    fn what_was_played_is_told_first_and_then_the_rest() {
        let first = said(Face::Hearing { played: true, left: Some(Duration::from_secs(350)) });
        assert_eq!(first.title, "Listening to what you've played · 340 of 2264 · about 6 min left");
        assert_eq!((first.share, pressed(&first)), (Some(340.0 / 2264.0), vec![("pause", "Pause")]));
        let rest = said(Face::Hearing { played: false, left: Some(Duration::from_secs(3 * 3600)) });
        assert_eq!(rest.title, "Listening to the rest of your library · about 3 h left");
        assert_eq!(rest.detail, "Ready for the 2264 tracks you've played. The other 25533 join in the background.");
        assert_eq!(said(Face::Hearing { played: true, left: None }).title, "Listening to what you've played · 340 of 2264", "nothing is promised without a measure");
        assert_eq!((left(Some(Duration::ZERO)), left(Some(Duration::from_secs(61)))), ("less than a minute left".into(), "about 2 min left".into()));
    }

    #[test]
    fn what_went_wrong_is_said_with_its_way_out() {
        let why = |why| said(Face::Stopped { why, detail: "the reason".into() });
        for (line, title, button) in [
            (why(Why::Models), "The download didn't finish.", ("ask", "Try again")),
            (why(Why::Listening), "Moods stopped.", ("resume", "Try again")),
            (why(Why::Saving), "That change couldn't be saved.", ("ask", "Try again")),
        ] {
            assert_eq!((line.title.as_str(), line.detail.as_str(), line.failed), (title, "the reason", true));
            assert_eq!(pressed(&line), [button]);
        }
        assert_eq!(pressed(&said(Face::Missing)), [("ask", "Turn it back on")]);
        assert_eq!(pressed(&said(Face::Paused)), [("resume", "Resume")]);
        assert_eq!(pressed(&said(Face::Off { unsaved: false })), [("ask", "Turn on Moods")]);
        assert_eq!(pressed(&said(Face::Away { away: 3 })), [("pause", "Pause"), ("resume", "Try again")], "it can be stopped while it waits");
        assert_eq!(line(&Face::Paused, None, true, "").buttons, [], "nothing to press while it is removed");
        let busy = line(&Face::Off { unsaved: false }, None, false, "busy");
        assert!(busy.failed && !busy.detail.contains("busy"));
    }

    #[test]
    fn the_row_of_settings_counts_the_whole_library() {
        let row = |face: Face| progress(&said(face.clone()), &face, Some(&standing()));
        let hearing = row(Face::Hearing { played: true, left: Some(Duration::from_secs(350)) });
        assert_eq!(hearing.description, "340 of 27797 tracks ready · about 6 min left\n4120 tracks on servers aren't included.");
        assert_eq!((hearing.action.as_str(), hearing.value), ("Pause", (340.0 / 27797.0).to_string()));
        assert_eq!(row(Face::Away { away: 3 }).action, "Pause");
        assert_eq!(row(Face::Finished).action, "");
        assert!(row(Face::Off { unsaved: false }).hidden);
        let empty = row(Face::Empty).description;
        assert_eq!(empty.matches("on servers").count(), 1, "{empty}");
    }

    #[test]
    fn a_size_is_a_round_one() {
        assert_eq!([size(63_400_000), size(12), size(1_240_000_000)], ["64 MB", "1 MB", "1.2 GB"]);
    }
}
