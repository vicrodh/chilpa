//! DLNA renderers, controlled the way the reference player controls them:
//! `rupnp` for descriptions and SOAP, each call driven to completion on a
//! private current-thread runtime, so the worker stays synchronous and no
//! thread outlives a call.
pub mod device;
mod linkplay;

use crate::{trace::event, Device, Error, Kind, Metadata, RemoteTransport, Result, State, Status};
use device::{DlnaConnection, DlnaError, DlnaMetadata};
use linkplay::{Guard, Look};
use std::{future::Future, time::{Duration, Instant}};

/// The reference player's budget for reading a description and stopping
/// what the renderer kept from an earlier session.
const CONNECT_BUDGET: Duration = Duration::from_secs(10);
/// The reference player's budget for Stop and disconnect at teardown.
const TEARDOWN_BUDGET: Duration = Duration::from_millis(1500);
/// The one read of the receiver's volume and mute at connect, both together,
/// and only within what is left of `CONNECT_BUDGET`.
const LEVEL_BUDGET: Duration = Duration::from_secs(2);

fn runtime() -> Result<tokio::runtime::Runtime> {
    tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| Error::Network)
}
fn error(e: DlnaError) -> Error {
    match e {
        DlnaError::Fault(code, _) => Error::Fault(code),
        DlnaError::Timeout(_) | DlnaError::Connection(_) | DlnaError::NotConnected => Error::Network,
        DlnaError::NoService("AVTransport") => Error::Description,
        DlnaError::NoService(_) => Error::Unsupported,
        DlnaError::Playback(_) => Error::Protocol,
    }
}

/// One description GET, within `limit`: the renderer it describes. The id,
/// name and model are those of the MediaRenderer device itself, embedded or
/// root, so a renderer stored before keeps its identity.
pub fn describe_within(location: &str, limit: Duration) -> Result<Device> {
    let url = location.parse::<http::Uri>().map_err(|_| Error::Description)?;
    if url.scheme_str() != Some("http") || url.authority().is_none_or(|a| a.as_str().contains('@')) { return Err(Error::Description); }
    // A name is looked up on every read: it is given to find the renderer
    // after its address changes.
    let (host, port) = (url.host().ok_or(Error::Description)?.trim_matches(['[', ']']).to_string(), url.port_u16().unwrap_or(80));
    let runtime = runtime()?;
    let read = runtime.block_on(async {
        tokio::time::timeout(limit, async {
            let address = match host.parse() {
                Ok(ip) => std::net::SocketAddr::new(ip, port),
                Err(_) => tokio::net::lookup_host((host.as_str(), port)).await.ok()?.min_by_key(|at| !at.is_ipv4())?,
            };
            Some((address, rupnp::Device::from_url(url).await))
        }).await
    });
    // A resolver still at it is left behind, not waited for.
    runtime.shutdown_background();
    let (address, parsed) = read.ok().flatten().ok_or(Error::Network)?;
    let parsed = parsed
        .map_err(|e| match e {
            // An address that answers, but not with a description, is not a renderer.
            rupnp::Error::HttpErrorCode(_) | rupnp::Error::XmlError(_) | rupnp::Error::XmlMissingElement(..) | rupnp::Error::ParseError(_) | rupnp::Error::InvalidResponse(_) | rupnp::Error::InvalidUtf8(_) => Error::Description,
            _ => Error::Network,
        })?;
    let renderer = |spec: &rupnp::DeviceSpec| spec.device_type().to_string().contains(":device:MediaRenderer:");
    let spec: &rupnp::DeviceSpec = if renderer(&parsed) { &parsed } else { parsed.devices_iter().find(|d| renderer(d)).ok_or(Error::Description)? };
    if device::find_service_any_version(&parsed, "AVTransport").is_none() || spec.udn().trim().is_empty() { return Err(Error::Description); }
    Ok(Device {
        id: spec.udn().trim().into(), name: spec.friendly_name().trim().into(), model: spec.model_name().trim().into(),
        kind: Kind::Dlna, address, description: location.into(),
    })
}
pub fn describe(location: &str) -> Result<Device> { describe_within(location, Duration::from_secs(4)) }

pub struct Dlna {
    runtime: tokio::runtime::Runtime,
    connection: DlnaConnection,
    /// A track was handed to the renderer and not stopped since: replacing it
    /// sends Stop first, as the reference player does.
    loaded: bool,
    /// The renderer's level when connected, then the last level sent. It is
    /// not polled: the reference player only ever sets it.
    volume: Option<f64>,
    muted: Option<bool>,
    /// The transport word last traced, cleared by each load so the first poll
    /// of a track is traced; and whether position reads are failing. Both
    /// keep the trace to changes, never one line per poll.
    traced: Option<String>,
    failing: bool,
    /// Only for a renderer built on a Linkplay module: the track in front,
    /// what it was handed over with, and a level that waits for the unmute.
    guard: Option<Guard>,
    handed: Option<(String, String, Metadata)>,
    level_due: bool,
    /// Somebody else plays on it now: nothing more is sent, not even Stop.
    taken: bool,
    /// A track handed over a second time was refused: said until the next one.
    refused: Option<Error>,
}
impl Dlna {
    pub fn connect(device: &Device) -> Result<Self> {
        let runtime = runtime()?;
        let started = std::time::Instant::now();
        let connection = runtime.block_on(async {
            tokio::time::timeout(CONNECT_BUDGET, DlnaConnection::connect(&device.description, &device.name)).await
        }).map_err(|_| Error::Network)?.map_err(error)?;
        // The slider starts where the receiver is. One read each, never again,
        // and the whole connection still ends within the reference player's
        // ten seconds.
        let left = CONNECT_BUDGET.saturating_sub(started.elapsed()).min(LEVEL_BUDGET);
        let (volume, muted) = if connection.has_rendering_control() && !left.is_zero() {
            runtime.block_on(async { tokio::time::timeout(left, async { (connection.get_volume().await.ok(), connection.get_mute().await.ok()) }).await.unwrap_or((None, None)) })
        } else { (None, None) };
        Ok(Self { runtime, connection, loaded: false, volume: volume.map(|v| f64::from(v.min(100)) / 100.0), muted, traced: None, failing: false, guard: None, handed: None, level_due: false, taken: false, refused: None })
    }
    /// `SetAVTransportURI` and `Play`, with the DIDL-Lite typed by
    /// `protocol_info`.
    fn hand_over(&mut self, url: &str, protocol_info: &str, m: &Metadata) -> Result<()> {
        // A loaded renderer is stopped first: some ignore SetAVTransportURI
        // while paused.
        if self.loaded { let _ = self.stop(); }
        let metadata = DlnaMetadata {
            title: m.title.clone(), artist: m.artist.clone(), album: m.album.clone(), artwork_url: (!m.artwork.is_empty()).then(|| m.artwork.clone()),
            duration_secs: (m.duration.is_finite() && m.duration > 0.0).then_some(m.duration as u64),
        };
        let given = (url.to_string(), protocol_info.to_string());
        let (url, protocol_info) = given.clone();
        self.traced = None; self.refused = None;
        let result = self.run(|c| Box::pin(async move { c.load_as(&url, &metadata, &protocol_info).await?; c.play().await }));
        match result {
            Ok(()) => {
                self.loaded = true;
                if self.connection.linkplay() {
                    self.guard = Some(Guard::new(&given.0, m.duration, Instant::now()));
                    self.handed = Some((given.0, given.1, m.clone()));
                }
                Ok(())
            }
            Err(e) => {
                // Best-effort reset, so the renderer does not sit half-loaded
                // on a URI it already faulted.
                let _ = self.run(|c| Box::pin(c.stop()));
                self.loaded = false;
                Err(e)
            }
        }
    }
    fn preload_next_as(&mut self, url: &str, protocol_info: &str, m: &Metadata) -> Result<()> {
        let metadata = DlnaMetadata {
            title: m.title.clone(), artist: m.artist.clone(), album: m.album.clone(),
            artwork_url: (!m.artwork.is_empty()).then(|| m.artwork.clone()),
            duration_secs: (m.duration.is_finite() && m.duration > 0.0).then_some(m.duration as u64),
        };
        self.run(|c| {
            let url = url.to_string();
            let protocol_info = protocol_info.to_string();
            Box::pin(async move { c.preload_next_as(&url, &metadata, &protocol_info).await })
        })
    }
    fn run<T>(&mut self, call: impl FnOnce(&mut DlnaConnection) -> std::pin::Pin<Box<dyn Future<Output = std::result::Result<T, DlnaError>> + '_>>) -> Result<T> {
        let Self { runtime, connection, .. } = self;
        runtime.block_on(call(connection)).map_err(error)
    }
}
impl RemoteTransport for Dlna {
    fn load(&mut self, url: &str, mime: &str, m: &Metadata) -> Result<()> {
        self.hand_over(url, &format!("http-get:*:{mime}:{}", crate::CONTENT_FEATURES), m)
    }
    fn load_from(&mut self, url: &str, protocol_info: &str, m: &Metadata) -> Result<()> {
        self.hand_over(url, protocol_info, m)
    }
    fn preload_next(&mut self, url: &str, mime: &str, m: &Metadata) -> Result<()> {
        self.preload_next_as(url, &format!("http-get:*:{mime}:{}", crate::CONTENT_FEATURES), m)
    }
    fn preload_next_from(&mut self, url: &str, protocol_info: &str, m: &Metadata) -> Result<()> {
        self.preload_next_as(url, protocol_info, m)
    }
    fn loaded(&self) -> bool { self.loaded }
    fn play(&mut self) -> Result<()> { self.run(|c| Box::pin(c.play())) }
    fn pause(&mut self) -> Result<()> { self.run(|c| Box::pin(c.pause())) }
    fn stop(&mut self) -> Result<()> { self.loaded = false; self.guard = None; self.handed = None; self.refused = None; self.run(|c| Box::pin(c.stop())) }
    fn seek(&mut self, seconds: f64) -> Result<()> {
        let position = seconds.max(0.0) as u64;
        self.run(|c| Box::pin(c.seek(position)))?;
        if let Some(guard) = &mut self.guard { guard.moved(position as f64, Instant::now()); }
        Ok(())
    }
    fn volume(&mut self, level: f64) -> Result<()> {
        let value = level.clamp(0.0, 1.0);
        // On a Linkplay module a new level also unmutes: it waits.
        self.level_due = self.connection.linkplay() && self.muted == Some(true);
        if !self.level_due { self.run(|c| Box::pin(c.set_volume(value as f32)))?; }
        self.volume = Some(value);
        Ok(())
    }
    fn mute(&mut self, muted: bool) -> Result<()> {
        self.run(|c| Box::pin(c.set_mute(muted)))?;
        self.muted = Some(muted);
        if let Some(level) = self.volume.filter(|_| !muted && std::mem::take(&mut self.level_due)) { return self.volume(level); }
        Ok(())
    }
    /// GetPositionInfo and GetTransportInfo, as the reference player polls
    /// them; a failed position read is a failed poll.
    fn status(&mut self) -> Result<Status> {
        if let Some(error) = &self.refused { return Err(error.clone()); }
        let info = match self.run(|c| Box::pin(async move { c.get_position_info().await })) {
            Ok(info) => info,
            Err(error) => {
                if !std::mem::replace(&mut self.failing, true) { event("cast.dlna", "position_unanswered", format_args!("error={error:?}")); }
                return Err(error);
            }
        };
        if std::mem::replace(&mut self.failing, false) { event("cast.dlna", "position_answered", format_args!("")); }
        let (mut transport, mut position) = (info.transport_state.trim().to_ascii_uppercase(), info.position_secs as f64);
        match self.guard.as_mut().map(|guard| guard.look(info.track_uri.as_deref(), position, Instant::now())) {
            None | Some(Look::Good) => {}
            Some(Look::Stale(about)) => { position = about; if transport == "PLAYING" { transport = "TRANSITIONING".into(); } }
            Some(Look::Over) => transport = "STOPPED".into(),
            Some(Look::Taken) => { event("cast.dlna", "taken", format_args!("")); self.taken = true; self.loaded = false; return Err(Error::Taken); }
            Some(Look::Again) => {
                event("cast.dlna", "misplaced", format_args!("position={position}s"));
                // The guard stays: a second time it is followed where it is.
                if let (Some((url, protocol_info, m)), Some(guard)) = (self.handed.take(), self.guard.take()) {
                    if let Err(error) = self.hand_over(&url, &protocol_info, &m) { self.refused = Some(error.clone()); return Err(error); }
                    self.guard = Some(guard);
                }
                (transport, position) = ("TRANSITIONING".into(), 0.0);
            }
        }
        if self.traced.as_deref() != Some(transport.as_str()) {
            event("cast.dlna", "transport", format_args!("state={transport} position={position}s duration={}s", info.duration_secs));
            self.traced = Some(transport.clone());
        }
        let state = match transport.as_str() {
            "PLAYING" => State::Playing,
            "TRANSITIONING" => State::Buffering,
            "STOPPED" | "NO_MEDIA_PRESENT" => State::Stopped,
            // The reference player shows anything else as not playing.
            _ => State::Paused,
        };
        Ok(Status {
            state, position: Some(position), uri: info.track_uri,
            duration: (info.duration_secs > 0).then_some(info.duration_secs as f64),
            volume: self.volume, muted: self.muted, transport: Some(transport), judged: false,
        })
    }
    fn disconnect(&mut self) -> Result<()> {
        self.loaded = false;
        let Self { runtime, connection, .. } = self;
        if self.taken { connection.disconnect(); return Ok(()); }
        let stopped = runtime.block_on(async { tokio::time::timeout(TEARDOWN_BUDGET, connection.stop()).await });
        connection.disconnect();
        if !matches!(stopped, Ok(Ok(()))) { event("cast.dlna", "teardown_unconfirmed", format_args!("stop={stopped:?}")); }
        match stopped { Ok(result) => result.map_err(error), Err(_) => Err(Error::Network) }
    }
}
