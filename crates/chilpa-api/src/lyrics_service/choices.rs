//! The sources the shown lyrics can be taken from, and the change to one.
use super::{source_name, State, REMOTE_PROVIDERS};
use chilpa_lyrics::pipeline::Resolved;

impl crate::Chilpa {
    /// The providers of the service the listener allows.
    pub(super) fn lyrics_providers(&self) -> Vec<String> {
        REMOTE_PROVIDERS.iter().filter(|id| self.preference(&format!("integrations.lyrics.provider.{id}")).as_deref() != Some("false")).map(|id| id.to_string()).collect()
    }

    /// Whether another source could have the lyrics shown.
    pub(super) fn can_change_lyrics_source(&self) -> bool {
        let policy = chilpa_core::network::current();
        let (Some(origin), Some(request)) = (&self.lyrics.origin, &self.lyrics.request) else { return false };
        let named = !request.track.title.trim().is_empty() && !request.track.artist.trim().is_empty();
        let remote = named && policy.lyrics_service && !policy.offline && self.lyrics_providers().iter().any(|id| *id != origin.provider);
        let own = REMOTE_PROVIDERS.contains(&origin.provider.as_str()) && (request.path.is_some() || request.source.is_some());
        self.lyrics.document.is_some() && policy.lyrics && (remote || own)
    }

    fn lyrics_shown_at(&self, revision: &str) -> bool { self.lyrics.state == State::Found && revision.parse::<u64>().ok() == Some(self.now.lyrics_revision) }

    /// Asks every source for the lyrics of the track shown. Asked again, it
    /// only asks the ones that could not answer.
    pub fn look_for_lyrics_sources(&mut self, revision: &str) -> bool {
        if !self.lyrics_shown_at(revision) || !self.can_change_lyrics_source() { return false; }
        let (Some(document), Some(origin), Some(mut request)) = (self.lyrics.document.clone(), self.lyrics.origin.clone(), self.lyrics.request.clone()) else { return false };
        let (providers, policy) = (self.lyrics_providers(), chilpa_core::network::current());
        (request.offline, request.allow_remote) = (policy.offline, policy.lyrics && policy.lyrics_service);
        let before = self.lyrics.choices.take();
        self.lyrics.choices = self.lyrics.service.as_ref().map(|service| service.look(request, providers, Resolved { document, origin }, before));
        true
    }

    /// The sources found so far, as `chilpa_lyrics::Choices::to_json` says.
    pub fn lyrics_sources_json(&self) -> String {
        let current = self.lyrics.origin.as_ref().map(|origin| origin.provider.as_str());
        self.lyrics.choices.as_ref().map(|found| found.now()).unwrap_or_default().to_json(current, REMOTE_PROVIDERS, &source_name).to_string()
    }

    /// Shows the lyrics one of those sources has. Nothing is reported or
    /// rejected, and what the service gave is kept for the next time.
    pub fn choose_lyrics_source(&mut self, revision: &str, id: &str) -> bool {
        if !self.lyrics_shown_at(revision) || self.lyrics.origin.as_ref().is_some_and(|origin| origin.provider == id) { return false; }
        let Some(chosen) = self.lyrics.choices.as_ref().and_then(|found| found.now().of(id).cloned()) else { return false };
        self.show_lyrics(chosen, REMOTE_PROVIDERS.contains(&id))
    }
}
