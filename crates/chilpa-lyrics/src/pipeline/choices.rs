//! What each source has for one track, so the listener can switch between
//! them.
//!
//! [`Pipeline::resolve`] ends with one document. Here everyone who may have
//! the lyrics is asked on their own, all at once, and each answer is told
//! as it comes. An answer passes the same checks as any other: lyrics for
//! another song, or a result the listener rejected, are not offered.

use super::{Answer, Pipeline, Remote, Request, Resolved};
use crate::cache::Origin;
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// Where a look at every source stands.
#[derive(Clone, Default, Debug, PartialEq)]
pub struct Choices {
    /// What was found, one for each source.
    pub found: Vec<Resolved>,
    /// Somebody is still to answer.
    pub looking: bool,
    /// Somebody could not answer: asking again may find more.
    pub failed: bool,
}

impl Choices {
    /// Takes one in, unless its source already has one here.
    pub fn add(&mut self, one: Resolved) {
        if self.of(&one.origin.provider).is_none() {
            self.found.push(one);
        }
    }

    /// As the window reads them: `{"looking","failed","sources"}`, each with
    /// its `id`, `name`, `timing` and whether it is the one shown. What came
    /// with the track is first, then its own source, then `order`.
    pub fn to_json(&self, current: Option<&str>, order: &[&str], name: &dyn Fn(&Origin) -> String) -> serde_json::Value {
        let place = |id: &str| match id {
            "file" => 0,
            "tags" => 1,
            _ => order.iter().position(|one| *one == id).map_or(2, |at| at + 3),
        };
        let mut found: Vec<&Resolved> = self.found.iter().collect();
        found.sort_by_key(|one| place(&one.origin.provider));
        let sources: Vec<_> = found.into_iter().map(|one| serde_json::json!({
            "id": one.origin.provider, "name": name(&one.origin), "timing": one.document.timing,
            "current": current == Some(one.origin.provider.as_str()),
        })).collect();
        serde_json::json!({ "looking": self.looking, "failed": self.failed, "sources": sources })
    }

    pub fn of(&self, provider: &str) -> Option<&Resolved> {
        self.found.iter().find(|one| one.origin.provider == provider)
    }
}

impl Pipeline {
    /// Asks everyone who may have a track's lyrics: what came with it, its
    /// source, and each of `providers` through the service. `known` are not
    /// asked again. Answers whether all of them could say.
    ///
    /// It holds nothing while it waits, and it waits no longer than one
    /// lookup does. One that answers later is not heard.
    pub fn choices(&self, request: &Request, providers: &[String], known: &[String], told: &dyn Fn(Resolved)) -> bool {
        let track = &request.track;
        let wanted = |id: &str| !known.iter().any(|one| one == id);
        let rejected = |provider: &str, document: &crate::Document| self.cache.lock().unwrap_or_else(|e| e.into_inner()).is_rejected(track, provider, document);
        for found in request.path.as_deref().map(crate::local::each).unwrap_or_default() {
            if wanted(&found.origin.provider) && !rejected(&found.origin.provider, &found.document) {
                told(Resolved { document: found.document, origin: found.origin });
            }
        }
        if request.offline {
            return true;
        }
        // `None` is the track's own source; the others go by their id.
        let (tx, rx) = mpsc::channel::<(Option<String>, Answer)>();
        let mut waiting = 0;
        if let Some((source, reference)) = request.source.as_ref().filter(|(source, _)| wanted(source.id())) {
            let (tx, source, reference, track, language, limit) = (tx.clone(), source.clone(), reference.clone(), track.clone(), request.language.clone(), self.limits.source);
            std::thread::spawn(move || {
                let _ = tx.send((None, source.lyrics(&reference, &track, language.as_deref(), limit)));
            });
            waiting += 1;
        }
        let named = !track.title.trim().is_empty() && !track.artist.trim().is_empty();
        let remote: Option<&Arc<dyn Remote>> = self.remote.as_ref().filter(|_| request.allow_remote && named);
        let cooling = self.cooling.lock().unwrap_or_else(|e| e.into_inner()).is_some_and(|until| until > Instant::now());
        let asked: Vec<&String> = providers.iter().filter(|id| remote.is_some() && wanted(id)).collect();
        let mut complete = !cooling || asked.is_empty();
        for provider in asked.into_iter().filter(|_| !cooling) {
            let Some(remote) = remote else { break };
            let (tx, remote, provider, track, language, limit) = (tx.clone(), remote.clone(), provider.clone(), track.clone(), request.language.clone(), self.limits.remote);
            std::thread::spawn(move || {
                let answer = remote.resolve(&track, language.as_deref(), Some(std::slice::from_ref(&provider)), limit);
                let _ = tx.send((Some(provider), answer));
            });
            waiting += 1;
        }
        drop(tx);
        let until = Instant::now() + self.limits.remote.max(self.limits.source);
        while waiting > 0 {
            let Ok((provider, answer)) = rx.recv_timeout(until.saturating_duration_since(Instant::now())) else { return false };
            waiting -= 1;
            let found = match (answer, provider, &request.source, remote) {
                (Answer::Found(candidates), Some(provider), _, Some(remote)) =>
                    self.accept(track, remote.as_ref(), Some(std::slice::from_ref(&provider)), candidates),
                (Answer::Found(candidates), None, Some((source, _)), _) => candidates.into_iter()
                    .find(|candidate| !candidate.document.is_empty() && !rejected(source.id(), &candidate.document))
                    .map(|candidate| (candidate, Origin { provider: source.id().to_string(), name: source.name().to_string() })),
                (Answer::Failed { retry_after, .. }, provider, ..) => {
                    if let (Some(wait), Some(_)) = (retry_after, provider) {
                        *self.cooling.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now() + wait.min(Duration::from_secs(3600)));
                    }
                    complete = false;
                    None
                }
                _ => None,
            };
            if let Some((candidate, origin)) = found {
                told(Resolved { document: candidate.document, origin });
            }
        }
        complete
    }

    /// Keeps the lyrics the listener chose for a track, so they are the ones
    /// found the next time it plays, however old. Only for what the service brings: a
    /// source's own and what came with the file are found before these.
    pub fn keep(&self, request: &Request, chosen: &Resolved) {
        let claim = crate::service::claim_of(&chosen.document);
        self.cache.lock().unwrap_or_else(|e| e.into_inner()).put_chosen(&request.track, &claim, &chosen.document, &chosen.origin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::Cache;
    use crate::matching::{Claim, Track};
    use crate::model::Provenance;
    use crate::pipeline::{Limits, Source};
    use crate::wire::Candidate;
    use std::cell::RefCell;

    fn track() -> Track {
        Track { title: "Song".into(), artist: "Someone".into(), duration_ms: Some(200_000), ..Track::default() }
    }

    fn candidate(provider: &str, title: &str) -> Candidate {
        let claim = Claim { title: Some(title.into()), artist: Some("Someone".into()), duration_ms: Some(200_000), ..Claim::default() };
        let mut document = crate::lrc::parse(&format!("[00:01.00]From {provider}"));
        document.source = Some(Provenance { provider: provider.into(), name: provider.to_uppercase(), claim: Some(claim.clone()), result_id: None });
        Candidate { claim, document, raw: None }
    }

    /// Has the song at "one" and "two", another song at "three", nothing at
    /// "four"; "five" fails and "six" takes longer than anyone waits.
    struct Service;
    impl Remote for Service {
        fn id(&self) -> &str { "service" }
        fn name(&self) -> &str { "Service" }
        fn resolve(&self, _: &Track, _: Option<&str>, providers: Option<&[String]>, _: Duration) -> Answer {
            let [provider] = providers.unwrap() else { panic!("each is asked alone") };
            match provider.as_str() {
                "one" | "two" => Answer::Found(vec![candidate(provider, "Song")]),
                "three" => Answer::Found(vec![candidate(provider, "Another Tune")]),
                "five" => Answer::Failed { retry_after: None, message: "down".into() },
                "six" => { std::thread::sleep(Duration::from_secs(2)); Answer::Found(vec![candidate(provider, "Song")]) }
                _ => Answer::None,
            }
        }
    }

    struct Home;
    impl Source for Home {
        fn id(&self) -> &str { "home" }
        fn name(&self) -> &str { "Home" }
        fn lyrics(&self, _: &str, _: &Track, _: Option<&str>, _: Duration) -> Answer {
            Answer::Found(vec![candidate("inside", "Song")])
        }
    }

    fn pipeline() -> Pipeline {
        let limit = Duration::from_millis(500);
        Pipeline::new(Cache::in_memory().unwrap(), Some(Arc::new(Service)), Limits { source: limit, remote: limit, translate: limit })
    }

    fn request() -> Request {
        Request { track: track(), path: None, source: Some((Arc::new(Home), "track:1".into())), language: None, translate: false,
            romanize: false, allow_remote: true, offline: false, remote_providers: None }
    }

    fn asked(pipeline: &Pipeline, request: &Request, providers: &[&str], known: &[&str]) -> (Vec<String>, bool) {
        let all = |ids: &[&str]| ids.iter().map(|id| id.to_string()).collect::<Vec<_>>();
        let found = RefCell::new(Vec::new());
        let complete = pipeline.choices(request, &all(providers), &all(known), &|one| found.borrow_mut().push(one.origin.provider));
        let mut found = found.into_inner();
        found.sort();
        (found, complete)
    }

    #[test]
    fn every_source_that_has_the_song_is_offered_and_no_other() {
        assert_eq!(asked(&pipeline(), &request(), &["one", "two", "three", "four"], &[]), (vec!["home".into(), "one".into(), "two".into()], true));
    }

    #[test]
    fn one_already_known_is_not_asked_again() {
        assert_eq!(asked(&pipeline(), &request(), &["one", "two"], &["one", "home"]), (vec!["two".into()], true));
    }

    #[test]
    fn a_source_that_fails_or_is_late_leaves_the_rest_and_says_so() {
        assert_eq!(asked(&pipeline(), &request(), &["one", "five"], &[]), (vec!["home".into(), "one".into()], false));
        let started = Instant::now();
        assert_eq!(asked(&pipeline(), &request(), &["one", "six"], &[]), (vec!["home".into(), "one".into()], false));
        assert!(started.elapsed() < Duration::from_millis(1_500), "nobody waits for the late one");
    }

    #[test]
    fn a_rejected_result_is_not_offered_and_offline_nobody_is_asked() {
        let pipeline = pipeline();
        pipeline.reject_result(&track(), "one", &crate::cache::result_id(&candidate("one", "Song").document)).unwrap();
        assert_eq!(asked(&pipeline, &request(), &["one", "two"], &[]), (vec!["home".into(), "two".into()], true));
        assert_eq!(asked(&pipeline, &Request { offline: true, ..request() }, &["one", "two"], &[]), (vec![], true));
    }

    #[test]
    fn the_chosen_lyrics_are_the_ones_found_next_time() {
        let pipeline = pipeline();
        let found = RefCell::new(None);
        pipeline.choices(&request(), &["two".into()], &["home".into()], &|one| *found.borrow_mut() = Some(one));
        let chosen = found.into_inner().unwrap();
        let request = Request { source: None, ..request() };
        pipeline.keep(&request, &chosen);
        assert_eq!(pipeline.resolve(&request, false).resolved, Some(chosen));
    }

    #[test]
    fn a_choice_is_not_replaced_when_it_is_old_or_of_another_length() {
        let pipeline = pipeline();
        let request = Request { source: None, ..request() };
        let line = Resolved { document: candidate("two", "Song").document, origin: Origin { provider: "two".into(), name: "TWO".into() } };
        let mut text = line.clone();
        text.document.timing = crate::Timing::Unsynced;
        text.document.source.as_mut().unwrap().claim.as_mut().unwrap().duration_ms = Some(204_500);
        for chosen in [line, text] {
            pipeline.keep(&request, &chosen);
            pipeline.cache.lock().unwrap().age(Duration::from_secs(100 * 86_400));
            let next = pipeline.resolve(&request, false);
            assert_eq!((next.resolved.as_ref(), next.refresh), (Some(&chosen), false));
        }
        // A rejection ends it.
        let document = pipeline.resolve(&request, false).resolved.unwrap().document;
        pipeline.reject_result(&track(), "two", &crate::cache::result_id(&document)).unwrap();
        assert_eq!(pipeline.resolve(&Request { offline: true, ..request }, false).resolved, None);
    }

    #[test]
    fn the_file_and_its_tags_are_offered_apart() {
        let folder = std::env::temp_dir().join(format!("chilpa-lyrics-choices-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("song.flac");
        std::fs::write(&path, b"no tags").unwrap();
        std::fs::write(folder.join("song.lrc"), "[00:01.00]Beside it").unwrap();
        assert_eq!(asked(&pipeline(), &Request { path: Some(path), ..request() }, &["one"], &[]), (vec!["file".into(), "home".into(), "one".into()], true));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_window_reads_them_in_a_fixed_order_with_the_shown_one_marked() {
        let one = |provider: &str| Resolved { document: crate::lrc::parse("[00:01.00]x"), origin: Origin { provider: provider.into(), name: provider.to_uppercase() } };
        let mut choices = Choices { looking: true, ..Choices::default() };
        for provider in ["two", "one", "home", "file", "one"] { choices.add(one(provider)); }
        let said = choices.to_json(Some("one"), &["one", "two"], &|origin| origin.name.clone());
        let list = |key: &str| said["sources"].as_array().unwrap().iter().map(|source| source[key].clone()).collect::<Vec<_>>();
        assert_eq!(list("id"), ["file", "home", "one", "two"]);
        assert_eq!(list("current"), [false, false, true, false]);
        assert_eq!((said["looking"].as_bool(), said["sources"][0]["timing"].as_str()), (Some(true), Some("line")));
    }
}
