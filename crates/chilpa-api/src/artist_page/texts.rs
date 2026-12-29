//! The biography the listener keeps for an artist, and looking one up.
use chilpa_artist_notes::written::{Text, Written};
use std::sync::{atomic::{AtomicBool, Ordering}, Arc, OnceLock};

/// How a search for a biography ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BiographyAnswer {
    Found { text: String, url: String },
    Missing,
    /// A service did not answer.
    Silent,
    /// The listener does not let the services be asked.
    Off,
}

/// A search on its way. Dropping it stops it.
pub struct BiographyRequest(Arc<AtomicBool>);
impl Drop for BiographyRequest { fn drop(&mut self) { self.0.store(false, Ordering::Release); } }

fn written() -> &'static Written {
    static WRITTEN: OnceLock<Written> = OnceLock::new();
    WRITTEN.get_or_init(|| Written::new(chilpa_dirs::data().join("artist-texts.db")))
}

/// The languages an article is wanted in: the window's, then English.
fn languages(current: &str) -> Vec<String> {
    let own = current.split(['_', '-']).next().filter(|own| own.len() == 2).unwrap_or("en").to_string();
    if own == "en" { vec![own] } else { vec![own, "en".into()] }
}

impl crate::Chilpa {
    /// The listener's own biography of the artist, with its source and
    /// address; `None` when the network's is shown.
    pub fn written_biography(&self, name: &str) -> Option<(String, String, String)> {
        written().get(name).map(|kept| (kept.text, kept.source, kept.url))
    }

    /// Keeps a biography for the artist, an empty one to show none.
    pub fn write_biography(&mut self, name: &str, text: &str, source: &str, url: &str) -> bool {
        written().set(name, Some(&Text { text: text.into(), source: source.into(), url: url.into() }))
    }

    /// Goes back to the biography the network gives.
    pub fn forget_biography(&mut self, name: &str) -> bool { written().set(name, None) }

    /// Reads the artist's Wikipedia article off the caller's thread; `done`
    /// gets it there. Nothing is kept.
    pub fn look_for_biography(&self, name: &str, done: impl FnOnce(BiographyAnswer) + Send + 'static) -> BiographyRequest {
        let alive = Arc::new(AtomicBool::new(true));
        let (going, name) = (alive.clone(), name.trim().to_string());
        let allowed = self.musicbrainz_enabled();
        let id = self.artist_network.peek(&name, allowed).mbid;
        let spawned = std::thread::Builder::new().name("chilpa-biography".into()).spawn(move || {
            if !allowed { return done(BiographyAnswer::Off); }
            let http = crate::metadata::worker::Network::new();
            let found = chilpa_meta::biography::wikipedia(&chilpa_meta::Net::musicbrainz(&http), &name, &id, &|| crate::portraits::records(&name),
                &languages(chilpa_i18n::current_language()), &|| !going.load(Ordering::Acquire));
            if !going.load(Ordering::Acquire) { return; }
            done(match found {
                Ok(Some(found)) => BiographyAnswer::Found { text: found.text, url: found.url },
                Ok(None) => BiographyAnswer::Missing,
                Err(_) => BiographyAnswer::Silent,
            });
        });
        if let Err(error) = spawned { eprintln!("chilpa-biography: the search could not start: {error}"); }
        BiographyRequest(alive)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn an_article_is_wanted_in_the_windows_language_and_then_in_english() {
        assert_eq!(super::languages("es"), ["es", "en"]);
        assert_eq!(super::languages("zh_TW"), ["zh", "en"]);
        assert_eq!(super::languages("en"), ["en"]);
        assert_eq!(super::languages(""), ["en"]);
    }
}
