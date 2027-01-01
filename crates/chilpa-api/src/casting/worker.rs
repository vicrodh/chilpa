use super::{asset, direct::{self, Originals}};
use chilpa_cast::{end::End, Device, Kind, Metadata, RemoteTransport, Status, media_server::MediaServer};
use std::{collections::VecDeque, sync::{Arc, atomic::{AtomicU64, Ordering}, mpsc::{self, Receiver, Sender}}, thread::JoinHandle, time::{Duration, Instant}};

pub(super) enum Action { Pause(bool), Seek(f64), Volume(f64), Mute(bool), Stop }
pub(super) enum Order {
    Connect(Device, Option<chilpa_core::player::Player>), Load(String, f64, bool, bool), Preload(String), Action(Action), Disconnect,
}
pub(super) enum Event {
    Connected, Loaded(Metadata, String, asset::Presentation),
    /// A snapshot of the receiver, and how many milliseconds of the loaded
    /// track it has played so far. A total, not a step: a stale snapshot is
    /// dropped without losing any of it.
    Status(Status, u64),
    Ended, Failed(String), ControlFailed(String), Disconnected,
}
struct Request { generation: u64, sequence: u64, connection: u64, order: Order }
struct Prepared {
    path: String,
    url: String,
    metadata: Metadata,
    mime: String,
    presentation: asset::Presentation,
}
pub(super) struct Worker {
    orders: Sender<Request>, events: Receiver<(u64, u64, u64, Event)>, sequence: AtomicU64,
    latest: Arc<AtomicU64>, connection: Arc<AtomicU64>, thread: Option<JoinHandle<()>>,
}
impl Worker {
    /// `originals` names a media server's track at the server itself, for
    /// a DLNA renderer to fetch from there.
    pub fn new(originals: Option<Arc<dyn Originals>>) -> Self {
        chilpa_cast::trace::install(chilpa_core::trace_playback);
        let (tx, orders) = mpsc::channel();
        let (events, rx) = mpsc::channel();
        let latest = Arc::new(AtomicU64::new(0));
        let connection = Arc::new(AtomicU64::new(0));
        let (generation, session) = (latest.clone(), connection.clone());
        let thread = std::thread::spawn(move || run(orders, events, generation, session, originals));
        Self { orders: tx, events: rx, sequence: AtomicU64::new(0), latest, connection, thread: Some(thread) }
    }
    pub fn send(&self, generation: u64, order: Order) {
        self.latest.store(generation, Ordering::Release);
        if matches!(&order, Order::Connect(..) | Order::Disconnect) { self.connection.fetch_add(1, Ordering::AcqRel); }
        let sequence = self.sequence.fetch_add(1, Ordering::AcqRel) + 1;
        let connection = self.connection.load(Ordering::Acquire);
        let _ = self.orders.send(Request { generation, sequence, connection, order });
    }
    pub fn poll(&self) -> Vec<(u64, Event)> {
        let serial = self.sequence.load(Ordering::Acquire);
        // Only snapshots expire with a control. A volume change must not swallow
        // a load failure or the one-shot event that advances the queue.
        let connection = self.connection.load(Ordering::Acquire);
        self.events.try_iter()
            .filter(|(session, _, stamp, event)| *session == connection && (*stamp == serial || !matches!(event, Event::Status(..))))
            .map(|(_, generation, _, event)| (generation, event)).collect()
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.latest.fetch_add(1, Ordering::AcqRel);
        self.connection.fetch_add(1, Ordering::AcqRel);
        let (dummy, _) = mpsc::channel();
        drop(std::mem::replace(&mut self.orders, dummy));
        if let Some(thread) = self.thread.take() { let _ = thread.join(); }
    }
}
fn run(orders: Receiver<Request>, events: Sender<(u64, u64, u64, Event)>, latest: Arc<AtomicU64>, session: Arc<AtomicU64>, originals: Option<Arc<dyn Originals>>) {
    let mut remote: Option<Box<dyn RemoteTransport>> = None;
    let mut kind = Kind::Dlna;
    let mut server: Option<MediaServer> = None;
    let mut end: Option<End> = None;
    let mut listening: Option<super::reporting::Listening> = None;
    let mut resume: Option<(Instant, f64)> = None;
    let mut active_connection = 0;
    let mut generation = 0;
    let mut sequence = 0;
    let mut last = Instant::now();
    let mut failures = 0;
    // The server's request count when the track playing was published.
    let mut published: Option<u64> = None;
    let mut prepared_next: Option<Prepared> = None;
    let mut promoted_next: Option<Prepared> = None;
    let mut pending = VecDeque::<Request>::new();
    loop {
        if chilpa_core::network::current().offline { break; }
        let request = match pending.pop_front() {
            Some(request) => Ok(request),
            None => orders.recv_timeout(Duration::from_millis(50)),
        };
        match request {
            Ok(Request { generation: stamp, sequence: serial, connection, order }) => {
                pending.extend(orders.try_iter());
                let stale_connection = connection != session.load(Ordering::Acquire);
                let stale_media = stamp != latest.load(Ordering::Acquire);
                if stale_connection || (stale_media && matches!(&order, Order::Action(_) | Order::Load(..) | Order::Preload(..))) {
                    // Even an abandoned connect must release the previous local DAC.
                    if let Order::Connect(_, Some(mut player)) = order { player.shutdown(); }
                    continue;
                }
                if matches!(&order, Order::Action(Action::Volume(_))) && pending.iter().any(|r| r.connection == connection && matches!(&r.order, Order::Action(Action::Volume(_)))) { continue; }
                active_connection = connection;
                generation = stamp;
                sequence = serial;
                let connecting = matches!(&order, Order::Connect(..));
                let disruptive = !matches!(&order, Order::Action(_) | Order::Preload(_)) || matches!(&order, Order::Action(Action::Stop));
                if disruptive { listening.take(); }
                let command = match &order {
                    Order::Connect(..) => "connect", Order::Load(..) => "load", Order::Preload(..) => "preload", Order::Disconnect => "disconnect",
                    Order::Action(action) => match action {
                        Action::Pause(true) => "pause", Action::Pause(false) => "play", Action::Seek(_) => "seek",
                        Action::Volume(_) => "volume", Action::Mute(_) => "mute", Action::Stop => "stop",
                    },
                };
                chilpa_core::trace_playback("cast", "command", format_args!("connection={connection} generation={stamp} sequence={serial} command={command}"));
                let result: Result<(), chilpa_cast::Error> = (|| {
                    match order {
                        Order::Connect(device, player) => {
                            end = None;
                            resume = None;
                            published = None;
                            prepared_next = None;
                            promoted_next = None;
                            server.take();
                            if let Some(mut old) = remote.take() { let _ = old.disconnect(); }
                            if let Some(mut player) = player { player.shutdown(); }
                            if connection != session.load(Ordering::Acquire) { return Ok(()); }
                            let mut transport = chilpa_cast::connect(&device)?;
                            if connection != session.load(Ordering::Acquire) { let _ = transport.disconnect(); return Ok(()); }
                            // A DLNA connection already stopped what the renderer kept.
                            if transport.loaded() { let _ = transport.stop(); }
                            kind = device.kind;
                            // A URL serves until the next track is published, a stop or a
                            // disconnect revokes it, as the reference player's does; a
                            // Cast URL also dies the moment the generation moves.
                            server = Some(MediaServer::start_guarded(device.address, (kind == Kind::Chromecast).then(|| latest.clone()))?);
                            remote = Some(transport);
                            if connection != session.load(Ordering::Acquire) { return Ok(()); }
                            failures = 0;
                            let _ = events.send((connection, latest.load(Ordering::Acquire), serial, Event::Connected));
                        }
                        Order::Load(path, position, paused, advanced) => {
                            end = None;
                            resume = None;
                            let server = server.as_ref().ok_or(chilpa_cast::Error::Network)?;
                            let transport = remote.as_mut().ok_or(chilpa_cast::Error::Network)?;
                            if let Some(prepared) = advanced.then(|| promoted_next.take()).flatten()
                                .filter(|prepared| prepared.path == path)
                            {
                                let Prepared { metadata, mime, mut presentation, .. } = prepared;
                                listening = Some(super::reporting::Listening::new(presentation.playback.take()).on(kind.word()));
                                end = Some(End::new(metadata.duration));
                                let _ = events.send((connection, stamp, serial, Event::Loaded(metadata, mime, presentation)));
                                if paused {
                                    if let Err(error) = transport.pause() { let _ = events.send((connection, stamp, serial, Event::ControlFailed(error.to_string()))); }
                                }
                                return Ok(());
                            }
                            prepared_next = None;
                            promoted_next = None;
                            // The previous URL is unregistered first, as the reference
                            // player's media command begins. A Cast receiver also stops
                            // before the replacement resolves, so its buffered audio stops
                            // even when resolving fails; a DLNA load stops the renderer
                            // right before SetAVTransportURI, and a failure stops it on
                            // the error path.
                            server.revoke();
                            if kind != Kind::Dlna && transport.loaded() { let _ = transport.stop(); }
                            // A media server's track goes to a DLNA renderer at the
                            // server's own address; the relay serves it when the
                            // server names no file or the renderer refuses it.
                            let found = direct::find(kind, originals.as_deref(), &path);
                            if stamp != latest.load(Ordering::Acquire) { return Ok(()); }
                            let pictured = |cover: &asset::Presentation| cover.artwork.as_deref().and_then(|file| server.publish_cover(file)).unwrap_or_default();
                            let handed = found.and_then(|mut found| { found.metadata.artwork = pictured(&found.presentation); direct::hand_over(&mut **transport, found) });
                            let (metadata, mime, mut presentation) = match handed {
                                Some(handed) => {
                                    published = None;
                                    chilpa_core::trace_playback("cast", "load_direct", format_args!("generation={stamp} mime={}", handed.1));
                                    handed
                                }
                                None => {
                                    let (asset, mut metadata, presentation) = asset::resolve(&path)?;
                                    metadata.artwork = pictured(&presentation);
                                    if stamp != latest.load(Ordering::Acquire) { return Ok(()); }
                                    let mime = asset.mime.clone();
                                    chilpa_core::trace_playback("cast", "asset_ready", format_args!("generation={stamp} mime={mime} bytes={}", asset.length));
                                    let before = server.requests();
                                    let url = server.publish(asset)?;
                                    // A format refused here never goes out, so nobody was to ask for it.
                                    published = (kind != Kind::Chromecast || chilpa_cast::chromecast::plays(&mime)).then_some(before);
                                    transport.load(&url, &mime, &metadata)?;
                                    (metadata, mime, presentation)
                                }
                            };
                            chilpa_core::trace_playback("cast", "load_accepted", format_args!("generation={stamp} mime={mime}"));
                            if stamp != latest.load(Ordering::Acquire) { server.revoke(); let _ = transport.stop(); return Ok(()); }
                            // Every load is measured: the facade logs it, observed or not.
                            listening = Some(super::reporting::Listening::new(presentation.playback.take()).on(kind.word()));
                            end = Some(End::new(metadata.duration));
                            let _ = events.send((connection, stamp, serial, Event::Loaded(metadata, mime, presentation)));
                            // Like the reference player, I let the renderer open the
                            // media before seeking. Failure is a control error: the
                            // loaded track remains controllable and visible.
                            // DLNA resumes only past five seconds, as the reference player does.
                            let worth = if kind == Kind::Dlna { position > 5.0 } else { position > 0.0 };
                            if worth { resume = Some((Instant::now() + Duration::from_secs(2), position)); }
                            if paused {
                                if let Err(error) = transport.pause() { let _ = events.send((connection, stamp, serial, Event::ControlFailed(error.to_string()))); }
                            }
                        }
                        Order::Preload(path) => {
                            if kind != Kind::Dlna {
                                return Ok(());
                            }
                            let server = server.as_ref().ok_or(chilpa_cast::Error::Network)?;
                            let transport = remote.as_mut().ok_or(chilpa_cast::Error::Network)?;
                            server.revoke_next();
                            let found = direct::find(kind, originals.as_deref(), &path);
                            let prepared = if let Some(mut found) = found {
                                let pictured = found.presentation.artwork.as_deref()
                                    .and_then(|file| server.publish_cover(file))
                                    .unwrap_or_default();
                                found.metadata.artwork = pictured;
                                let metadata = found.metadata.clone();
                                let mime = direct::mime_of(&found.res.protocol_info);
                                match transport.preload_next_from(&found.res.url, &found.res.protocol_info, &metadata) {
                                    Ok(()) => Some(Prepared {
                                        path: path.clone(), url: found.res.url,
                                        metadata, mime, presentation: found.presentation,
                                    }),
                                    Err(error) => {
                                        chilpa_core::trace_playback("cast", "preload_next_refused", format_args!("cause={error:?}"));
                                        None
                                    }
                                }
                            } else {
                                match asset::resolve(&path) {
                                    Ok((asset, mut metadata, presentation)) => {
                                        let mime = asset.mime.clone();
                                        metadata.artwork = presentation.artwork.as_deref()
                                            .and_then(|file| server.publish_cover(file))
                                            .unwrap_or_default();
                                        match server.publish_next(asset) {
                                            Ok(url) => match transport.preload_next(&url, &mime, &metadata) {
                                                Ok(()) => Some(Prepared {
                                                    path: path.clone(), url, metadata, mime, presentation,
                                                }),
                                                Err(error) => {
                                                    server.revoke_next();
                                                    chilpa_core::trace_playback("cast", "preload_next_refused", format_args!("cause={error:?}"));
                                                    None
                                                }
                                            },
                                            Err(error) => {
                                                chilpa_core::trace_playback("cast", "preload_next_asset", format_args!("cause={error:?}"));
                                                None
                                            }
                                        }
                                    }
                                    Err(error) => {
                                        chilpa_core::trace_playback("cast", "preload_next_asset", format_args!("cause={error:?}"));
                                        None
                                    }
                                }
                            };
                            prepared_next = prepared;
                        }
                        Order::Action(action) => {
                            let transport = remote.as_mut().ok_or(chilpa_cast::Error::Network)?;
                            match action {
                                Action::Pause(paused) => {
                                    if paused { transport.pause()?; } else { transport.play()?; }
                                }
                                Action::Seek(position) => {
                                    resume = None;
                                    transport.seek(position)?;
                                    if let Some(report) = &mut listening { report.seek(); }
                                    if let Some(end) = &mut end { end.seek(); }
                                }
                                Action::Volume(value) => transport.volume(value)?,
                                Action::Mute(value) => transport.mute(value)?,
                                Action::Stop => {
                                    end = None;
                                    resume = None;
                                    if let Some(server) = &server { server.revoke(); }
                                    transport.stop()?;
                                }
                            }
                        }
                        Order::Disconnect => {
                            end = None;
                            resume = None;
                            server.take();
                            if let Some(mut transport) = remote.take() { let _ = transport.disconnect(); }
                            let _ = events.send((connection, stamp, serial, Event::Disconnected));
                        }
                    }
                    Ok(())
                })();
                if let Err(error) = result {
                    if connection != session.load(Ordering::Acquire) { continue; }
                    // Play on a track the receiver never came for fails the same way
                    // its load does, and says the same.
                    let error = match (&server, published) { (Some(server), Some(before)) => not_reached(error, kind, server, before), _ => error };
                    chilpa_core::trace_playback("cast", "command_failed", format_args!("generation={stamp} command={command} cause={error:?} error={error}"));
                    if disruptive {
                        if let Some(server) = &server { server.revoke(); }
                        if let Some(transport) = &mut remote { let _ = transport.stop(); }
                        end = None;
                        resume = None;
                        let stamp = if connecting { latest.load(Ordering::Acquire) } else { stamp };
                        let _ = events.send((connection, stamp, serial, Event::Failed(error.to_string())));
                        if connecting { let _ = events.send((connection, stamp, serial, Event::Disconnected)); }
                    } else { let _ = events.send((connection, stamp, serial, Event::ControlFailed(error.to_string()))); }
                }
                last = Instant::now() - Duration::from_secs(1);
                // Controls already queued take priority over another network poll.
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        if generation != latest.load(Ordering::Acquire) { continue; }
        if resume.is_some_and(|(when, _)| Instant::now() >= when) {
            let (_, position) = resume.take().unwrap();
            if let Some(transport) = remote.as_mut() {
                match transport.seek(position) {
                    Ok(()) => { if let Some(end) = &mut end { end.seek(); } if let Some(report) = &mut listening { report.seek(); } }
                    Err(error) => { let _ = events.send((active_connection, generation, sequence, Event::ControlFailed(error.to_string()))); }
                }
            }
        }
        if last.elapsed() < Duration::from_secs(1) { continue; }
        last = Instant::now();
        if let Some(transport) = remote.as_mut() {
            // A DLNA poll waits a full second after the renderer answers, as the
            // reference player sleeps between reads; Cast keeps its cadence.
            let status = transport.status();
            if kind == Kind::Dlna { last = Instant::now(); }
            match status {
                Ok(status) => {
                    failures = 0;
                    if let Some(report) = &mut listening { report.tick(&status, Instant::now()); }
                    let heard = listening.as_ref().map_or(0, |report| report.heard_ms());
                    let advanced = prepared_next.as_ref()
                        .is_some_and(|prepared| status.uri.as_deref() == Some(prepared.url.as_str()));
                    if advanced {
                        promoted_next = prepared_next.take();
                    }
                    let finished = advanced || end.as_mut().is_some_and(|end| end.tick(&status));
                    let _ = events.send((active_connection, generation, sequence, Event::Status(status, heard)));
                    if finished {
                        if let Some(mut report) = listening.take() { report.finish("finished"); }
                        end = None;
                        resume = None;
                        if let Some(server) = &server {
                            if advanced { server.promote_next(); } else { server.revoke(); }
                        }
                        let _ = events.send((active_connection, generation, sequence, Event::Ended));
                    }
                }
                Err(error) => {
                    failures += 1;
                    let error = match (&server, published) { (Some(server), Some(before)) => not_reached(error, kind, server, before), _ => error };
                    if failures >= 5 || error.ends_session() {
                        if let Some(mut report) = listening.take() { report.finish("error"); }
                        end = None;
                        resume = None;
                        server.take();
                        if let Some(mut transport) = remote.take() { let _ = transport.disconnect(); }
                        let _ = events.send((active_connection, generation, sequence, Event::Failed(error.to_string())));
                        let _ = events.send((active_connection, generation, sequence, Event::Disconnected));
                    }
                }
            }
        }
    }
    server.take();
    if !chilpa_core::network::current().offline {
        if let Some(mut transport) = remote { let _ = transport.disconnect(); }
    }
}

/// A Cast receiver or a BluOS player that fails a track without ever asking this computer for
/// it did not reach the server: a firewall or another network, not the
/// format. A DLNA renderer fails for its own reasons before it fetches.
fn not_reached(error: chilpa_cast::Error, kind: Kind, server: &MediaServer, before: u64) -> chilpa_cast::Error {
    if (error == chilpa_cast::Error::Silent || kind == Kind::Chromecast && error == chilpa_cast::Error::Unsupported) && server.requests() == before {
        return chilpa_cast::Error::NotReached(server.address().port());
    }
    error
}

#[cfg(test)]
#[path = "worker_tests.rs"]
mod tests;
