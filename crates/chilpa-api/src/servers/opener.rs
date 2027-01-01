//! What the player asks when a track on a server comes up: where its bytes
//! are, and what to call it (`chilpa_core::remote`).
//!
//! It runs on the player's thread, with a connection to the library of its
//! own. The credential comes from `Keys`, already open: the player never
//! waits on the keyring and never holds a secret longer than one request.

use super::keys::Keys;
use chilpa_core::remote::{Described, Located, Media, RemoteOpener};
use chilpa_models::RemoteEntry;
use std::sync::{Arc, Mutex};

pub(crate) struct Opener {
    pub(crate) keys: Arc<Keys>,
    library: Mutex<Option<chilpa_library::Library>>,
    /// Sources whose track failed to open, for the facade to check.
    pub(crate) failures: Arc<Mutex<Vec<i64>>>,
    invalid:super::offline::InvalidCopies,
    /// Lossless tracks converted before they play, as each server's
    /// settings say.
    pub(crate) converter: super::convert::Converter,
}

impl Opener {
    fn signal_failure(&self,source:i64) {
        let mut failures=self.failures.lock().unwrap_or_else(|error| error.into_inner());
        if failures.len()<64 && !failures.contains(&source) {failures.push(source);}
    }
    pub(in crate::servers) fn new(keys: Arc<Keys>, failures: Arc<Mutex<Vec<i64>>>,invalid:super::offline::InvalidCopies) -> Self {
        Self { keys, library: Mutex::new(None), failures,invalid, converter: converter() }
    }

    /// An opener on a library of the test's own.
    #[cfg(test)]
    pub(in crate::servers) fn on(keys: Arc<Keys>, library: chilpa_library::Library, invalid: super::offline::InvalidCopies) -> Self {
        Self { keys, library: Mutex::new(Some(library)), failures: Arc::default(), invalid, converter: converter() }
    }

    fn stored(&self, entry: &RemoteEntry) -> Option<chilpa_library::StoredServer> {
        self.with_library(|lib| stored(lib, entry))
    }

    /// The lyrics a server keeps for one of its tracks: `None` when it has
    /// none, or when the server can no longer be asked for them.
    pub(crate) fn lyrics(&self, entry: &RemoteEntry, timeout: std::time::Duration) -> Result<Option<chilpa_servers::lyrics::Lyrics>, String> {
        let Some(stored) = self.stored(entry).filter(|stored| stored.enabled) else { return Ok(None) };
        let Some(server) = super::net::server(&stored) else { return Ok(None) };
        let key = super::net::key(&self.keys, &stored).ok_or_else(|| chilpa_i18n::t_args("sign in to {} again", &[&stored.label]))?;
        chilpa_servers::lyrics::lyrics(&super::net::Network, &server, &key, &entry.external_id, timeout).map_err(|failure| failure.to_string())
    }

    /// A media server's track as a renderer fetches it from the server
    /// itself: its original, asked for now. `None` for a server of any other
    /// kind, a disabled one, offline, or an item the server no longer has.
    pub(crate) fn original(&self, entry: &RemoteEntry) -> Result<Option<chilpa_servers::dlna::Res>, String> {
        if chilpa_core::network::current().offline { return Ok(None); }
        let Some(stored) = self.stored(entry).filter(|stored| stored.enabled) else { return Ok(None) };
        let Some(server) = super::net::server(&stored).filter(|server| server.kind == chilpa_servers::Kind::Dlna) else { return Ok(None) };
        chilpa_servers::dlna::original_res(&super::net::Network, &server, &entry.external_id).map_err(|failure| failure.to_string())
    }

    fn with_library<T>(&self, f: impl FnOnce(&chilpa_library::Library) -> Option<T>) -> Option<T> {
        let mut library = self.library.lock().unwrap_or_else(|e| e.into_inner());
        if library.is_none() {
            *library = chilpa_library::Library::open_read_only(&chilpa_library::Library::default_path()).ok();
        }
        f(library.as_ref()?)
    }
}

fn converter() -> super::convert::Converter {
    super::convert::Converter::new(chilpa_dirs::cache().join("servers").join("converted"))
}

impl crate::casting::Originals for Opener {
    fn original(&self, entry: &RemoteEntry) -> Result<Option<chilpa_servers::dlna::Res>, String> { Opener::original(self, entry) }
    fn describe(&self, entry: &RemoteEntry) -> Described { RemoteOpener::describe(self, entry) }
}

/// A server as the library keeps it, for one of its tracks.
fn stored(lib: &chilpa_library::Library, entry: &RemoteEntry) -> Option<chilpa_library::StoredServer> {
    lib.server(lib.find_source(&entry.source.provider, &entry.source.instance).ok()??).ok()?
}

/// The name a server's track is shown with: the server's own label. Asked
/// by the window on its own connection, never on the player's.
pub(crate) fn label(lib: &chilpa_library::Library, entry: &RemoteEntry) -> Option<String> {
    stored(lib, entry).map(|stored| stored.label)
}

/// The name of the server a track comes from, when it is enabled and can
/// be asked for its lyrics.
pub(crate) fn lyrics_home(lib: &chilpa_library::Library, entry: &RemoteEntry) -> Option<String> {
    let stored = stored(lib, entry).filter(|stored| stored.enabled)?;
    let server = super::net::server(&stored)?;
    chilpa_servers::lyrics::offered(&server).then_some(stored.label)
}

/// The finished offline copy of a server's track, for what its own tags
/// say. Its bytes are not checked here: playing it checks them.
pub(crate) fn offline_file(lib: &chilpa_library::Library, entry: &RemoteEntry) -> Option<std::path::PathBuf> {
    let source = lib.find_source(&entry.source.provider, &entry.source.instance).ok()??;
    let stored = lib.server(source).ok()??;
    let copy = lib.offline_copy(source, &stored.account, &stored.identity, &entry.to_entry()).ok().flatten()?;
    Some(std::path::PathBuf::from(copy.path)).filter(|path| path.is_file())
}

impl RemoteOpener for Opener {
    fn locate(&self, entry: &RemoteEntry) -> Result<Located, String> {
        let written = entry.to_entry();
        let found = self.with_library(|lib| {
            let source = lib.find_source(&entry.source.provider, &entry.source.instance).ok()??;
            let stored = lib.server(source).ok()??;
            let (codec, revision) = lib.server_track(source, &written).ok()??;
            let copy=lib.offline_copy(source,&stored.account,&stored.identity,&written).ok().flatten();
            let loudness = lib.server_track_loudness(source, &written).ok().flatten().unwrap_or_default();
            let duration_ms = lib.server_track_card(&written).ok().flatten().map_or(0, |card| card.5);
            Some((stored, codec, revision, copy, loudness, duration_ms))
        });
        let Some((stored, codec, revision, copy, loudness, duration_ms)) = found else {
            return Err(chilpa_i18n::t("that track is no longer in the library"));
        };
        if !stored.enabled {
            return Err(chilpa_i18n::t("that server is disabled"));
        }
        let copy=copy.filter(|item| item.revision==super::offline::digest(revision.as_deref().unwrap_or("")));
        let checked=copy.as_ref().map(|item| super::offline::checked(item,|| false));
        if matches!(&checked,Some(Err(super::offline::CheckError::Invalid))) {
            if let Some(item)=&copy {
                let mut invalid=self.invalid.pending.lock().unwrap_or_else(|error| error.into_inner());
                let bytes=invalid.iter().map(chilpa_library::store::offline::Copy::retained_bytes).sum::<usize>();
                if let Some(queued)=invalid.iter().find(|copy| copy.key==item.key) {
                    if queued.checksum!=item.checksum || queued.path!=item.path || queued.bytes!=item.bytes {
                        self.invalid.scan.store(true,std::sync::atomic::Ordering::Release);
                    }
                } else if invalid.len()<64 && bytes.saturating_add(item.retained_bytes())<=chilpa_library::store::offline::MAX_SELECTION_BYTES {
                    invalid.push(item.clone());
                } else {self.invalid.scan.store(true,std::sync::atomic::Ordering::Release);}
            }
            self.signal_failure(stored.source_id);
        }
        if let Some(Ok((file,lease)))=checked {
            if !self.with_library(|lib| lib.server(stored.source_id).ok().flatten())
                .is_some_and(|current| current.enabled && current.account==stored.account && current.identity==stored.identity) {
                return Err(super::session::changed());
            }
            // The copy is the file itself: its own tags say more than the
            // server's reading of them (an album's gain, Opus's own).
            let normalization = copy.as_ref()
                .and_then(|item| chilpa_tags::read(std::path::Path::new(&item.path)).ok())
                .and_then(|info| chilpa_core::loudness::told_by(&info.tags).valid())
                .or_else(|| told(loudness));
            return Ok(Located {normalization,playback:None,media:Media::File {file,lease},extension:copy.as_ref().map(|item| item.extension.clone()),mime:None,server:stored.label});
        }
        if chilpa_core::network::current().offline {
            return Err(chilpa_i18n::t("This track has no verified offline copy. Download it while connected."));
        }
        let _session=self.keys.session();
        // A connection edit may have completed during local verification.
        if !self.with_library(|lib| lib.server(stored.source_id).ok().flatten())
            .is_some_and(|current| super::session::Scope::of(&stored).matches(&current) && current.enabled) {
            return Err(super::session::changed());
        }
        let server = super::net::server(&stored).ok_or_else(|| chilpa_i18n::t("that track is no longer in the library"))?;
        let key = super::net::key(&self.keys, &stored).ok_or_else(|| chilpa_i18n::t_args("sign in to {} again", &[&stored.label]))?;
        // Asked converted, it plays as a file once it is here whole; the
        // original stands in when it is not.
        if let Some(file) = self.converter.converted(&super::net::Network, stored.source_id, &server, &key, &written, &entry.external_id, codec.as_deref(), revision.as_deref(), duration_ms) {
            let lease: Arc<dyn Send + Sync> = Arc::new(());
            return Ok(Located { normalization: told(loudness), playback: None, media: Media::File { file, lease }, extension: Some("opus".into()), mime: None, server: stored.label });
        }
        let mut stream = chilpa_servers::stream(&server, &key, &entry.external_id, codec.as_deref(), revision.as_deref()).map_err(|failure| failure.to_string())?;
        // A proxy in front of the server asks the same of its streams.
        super::net::with_carried(&mut stream.headers, &stream.url);
        Ok(Located {
            normalization: told(loudness),
            playback: None,
            media: chilpa_core::remote::Media::Remote(chilpa_core::RangedRequest { url: stream.url, headers: stream.headers }),
            extension: stream.extension,
            mime: None,
            server: stored.label.clone(),
        })
    }

    fn describe(&self, entry: &RemoteEntry) -> Described {
        let card = self.with_library(|lib| lib.server_track_card(&entry.to_entry()).ok().flatten());
        let Some((title, artist, album, album_artist, artwork, duration_ms)) = card else { return Described::default() };
        let tags = chilpa_tags::Tags {
            title: Some(title),
            artists: if artist.is_empty() { Vec::new() } else { vec![artist] },
            album: Some(album).filter(|a| !a.is_empty()),
            album_artist: Some(album_artist).filter(|a| !a.is_empty()),
            ..Default::default()
        };
        Described { tags, artwork: artwork.map(std::path::PathBuf::from), duration: std::time::Duration::from_millis(duration_ms) }
    }

    fn failed(&self, entry: &RemoteEntry, _why: &str) {
        let source = self.with_library(|lib| lib.find_source(&entry.source.provider, &entry.source.instance).ok().flatten());
        if let Some(source) = source {
            self.signal_failure(source);
        }
    }
}

/// What the server said about a track's loudness, as the player reads it:
/// nothing when it said nothing.
fn told(loudness: chilpa_library::ServerLoudness) -> Option<chilpa_core::remote::Normalization> {
    use chilpa_core::loudness::Loudness;
    chilpa_core::remote::Normalization {
        track: loudness.track.map(|gain| Loudness::from_replaygain(gain, loudness.track_peak)),
        album: loudness.album.map(|gain| Loudness::from_replaygain(gain, loudness.album_peak)),
    }
    .valid()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_server_said_of_a_track_s_loudness_reaches_the_player_and_silence_is_nothing() {
        assert_eq!(told(chilpa_library::ServerLoudness::default()), None);
        let said = told(chilpa_library::ServerLoudness { track: Some(-7.5), track_peak: Some(0.98), album: Some(-6.0), album_peak: None }).unwrap();
        let track = said.track.unwrap();
        assert!((track.lufs - -10.5).abs() < 1e-4, "-18 - (-7.5): {}", track.lufs);
        assert!((said.album.unwrap().lufs - -12.0).abs() < 1e-4);
    }
}
