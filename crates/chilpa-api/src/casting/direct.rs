//! A media server's track goes to a DLNA renderer at the server's own
//! address: the renderer fetches it from the server, and this computer only
//! drives it. When the server cannot name the file, or the renderer refuses
//! it, the track goes through the relay like any other.

use super::asset::{self, Presentation};
use chilpa_cast::{Kind, Metadata, RemoteTransport};
use chilpa_core::remote::Described;
use chilpa_models::RemoteEntry;
use chilpa_servers::dlna::Res;

/// Who knows where a server's track is on that server.
pub(crate) trait Originals: Send + Sync {
    /// The track's original as its server names it now. `None` when the
    /// track is on no media server, or the server has no original for it.
    fn original(&self, entry: &RemoteEntry) -> Result<Option<Res>, String>;
    fn describe(&self, entry: &RemoteEntry) -> Described;
}

/// A track at its server, with what the renderer shows of it.
pub(super) struct Direct {
    pub res: Res,
    pub metadata: Metadata,
    pub presentation: Presentation,
}

/// The track at `path` as a renderer of `kind` fetches it from its server.
/// `None` sends it through the relay. A Cast receiver always gets the relay.
pub(super) fn find(kind: Kind, originals: Option<&dyn Originals>, path: &str) -> Option<Direct> {
    if kind != Kind::Dlna {
        return None;
    }
    let originals = originals?;
    let entry = RemoteEntry::parse(path)?;
    let res = match originals.original(&entry) {
        Ok(found) => found?,
        Err(why) => {
            chilpa_core::trace_playback("cast", "original_unknown", format_args!("cause={why}"));
            return None;
        }
    };
    let (metadata, presentation) = asset::presented(originals.describe(&entry), None);
    Some(Direct { res, metadata, presentation })
}

/// Hands `direct` to the renderer: what it loaded, and the type it was
/// given. On a refusal the renderer is left stopped and `None` says the
/// relay serves the track.
pub(super) fn hand_over(transport: &mut dyn RemoteTransport, direct: Direct) -> Option<(Metadata, String, Presentation)> {
    match transport.load_from(&direct.res.url, &direct.res.protocol_info, &direct.metadata) {
        Ok(()) => Some((direct.metadata, mime_of(&direct.res.protocol_info), direct.presentation)),
        Err(error) => {
            chilpa_core::trace_playback("cast", "direct_refused", format_args!("cause={error:?} protocol_info={}", direct.res.protocol_info));
            None
        }
    }
}

/// The type a `protocolInfo` names: its third field.
pub(super) fn mime_of(protocol_info: &str) -> String {
    protocol_info.split(':').nth(2).unwrap_or_default().trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chilpa_cast::{Error, Status};
    use std::sync::Mutex;

    const INFO: &str = "http-get:*:audio/x-flac:DLNA.ORG_OP=01;DLNA.ORG_CI=0;DLNA.ORG_FLAGS=01700000000000000000000000000000";

    struct Server { asked: Mutex<Vec<String>>, answer: Result<Option<Res>, String> }
    impl Originals for Server {
        fn original(&self, entry: &RemoteEntry) -> Result<Option<Res>, String> {
            self.asked.lock().unwrap().push(entry.external_id.clone());
            self.answer.clone()
        }
        fn describe(&self, _: &RemoteEntry) -> Described {
            Described { tags: chilpa_tags::Tags { title: Some("Lab".into()), ..Default::default() }, artwork: None, duration: std::time::Duration::from_secs(205) }
        }
    }
    fn server(answer: Result<Option<Res>, String>) -> Server { Server { asked: Mutex::default(), answer } }
    fn res() -> Res { Res { url: "http://192.168.0.69:8202/MediaItems/22.flac".into(), protocol_info: INFO.into() } }

    #[derive(Default)]
    struct Renderer { refuse: bool, given: Vec<(String, String)> }
    impl RemoteTransport for Renderer {
        fn load(&mut self, _: &str, _: &str, _: &Metadata) -> chilpa_cast::Result<()> { unreachable!("the relay is not asked here") }
        fn load_from(&mut self, url: &str, protocol_info: &str, _: &Metadata) -> chilpa_cast::Result<()> {
            self.given.push((url.into(), protocol_info.into()));
            if self.refuse { Err(Error::Fault(714)) } else { Ok(()) }
        }
        fn play(&mut self) -> chilpa_cast::Result<()> { Ok(()) }
        fn pause(&mut self) -> chilpa_cast::Result<()> { Ok(()) }
        fn stop(&mut self) -> chilpa_cast::Result<()> { Ok(()) }
        fn seek(&mut self, _: f64) -> chilpa_cast::Result<()> { Ok(()) }
        fn volume(&mut self, _: f64) -> chilpa_cast::Result<()> { Ok(()) }
        fn mute(&mut self, _: bool) -> chilpa_cast::Result<()> { Ok(()) }
        fn status(&mut self) -> chilpa_cast::Result<Status> { Ok(Status::default()) }
    }

    fn track() -> String {
        RemoteEntry::new(chilpa_models::SourceId::new("dlna", "lab"), "64$1$0").to_entry()
    }

    #[test]
    fn only_a_dlna_renderer_is_sent_to_the_server_and_only_when_it_names_the_file() {
        let found = server(Ok(Some(res())));
        assert!(find(Kind::Chromecast, Some(&found), &track()).is_none(), "a Cast receiver gets the relay");
        assert!(found.asked.lock().unwrap().is_empty(), "and its server is not asked");
        assert!(find(Kind::Dlna, Some(&found), "/music/song.flac").is_none(), "a file on this computer is served from here");
        let direct = find(Kind::Dlna, Some(&found), &track()).expect("a server's track goes direct");
        assert_eq!(*found.asked.lock().unwrap(), ["64$1$0"]);
        assert_eq!(direct.res, res());
        assert_eq!((direct.metadata.title.as_str(), direct.metadata.duration), ("Lab", 205.0));
        for answer in [Ok(None), Err("the media server refused the request (UPnP error 701)".to_string())] {
            assert!(find(Kind::Dlna, Some(&server(answer)), &track()).is_none(), "the relay, when the server names no file");
        }
        assert!(find(Kind::Dlna, None, &track()).is_none(), "the relay, when servers are not connected");
    }

    #[test]
    fn a_renderer_that_refuses_the_server_s_address_leaves_the_track_to_the_relay() {
        let direct = || find(Kind::Dlna, Some(&server(Ok(Some(res())))), &track()).unwrap();
        let mut renderer = Renderer::default();
        let (metadata, mime, _) = hand_over(&mut renderer, direct()).expect("taken at the server's address");
        assert_eq!((metadata.title.as_str(), mime.as_str()), ("Lab", "audio/x-flac"), "the type is the server's own");
        assert_eq!(renderer.given, [(res().url, INFO.to_string())]);
        let mut refusing = Renderer { refuse: true, ..Renderer::default() };
        assert!(hand_over(&mut refusing, direct()).is_none(), "a refusal goes to the relay");
    }
}
