//! I own the renderer session here; the window only draws and dispatches.
mod asset;
mod direct;
mod heard;
mod reporting;
mod worker;
mod picker;
mod inventory;
pub(crate) use direct::Originals;
#[cfg(test)]
pub(crate) use heard::LEFT_FOR;
pub(crate) use inventory::Remote;
use crate::{Chilpa, NowPlaying, Repeat, VolumeView};
use chilpa_cast::{Device, State, Status};
use chilpa_cast::registry::EndpointKey;
use std::time::{Duration, Instant};
use worker::{Action, Event, Order, Worker};

#[derive(Default)]
pub(crate) struct Casting {
    worker: Option<Worker>, generation: u64, selected: Option<Device>, connected: bool,
    inventory: inventory::Inventory, picker: bool,
    /// The menu lists the renderers to forget instead of the outputs.
    forgetting: bool,
    pub(crate) disconnecting: bool,
    pub(crate) local_start: Option<(usize, String, Option<Duration>)>,
    local_output: (String, String),
    /// The outputs revision `local_output` was read at: the picker shows
    /// the output by its name once the stacks have answered, not by its id.
    local_output_rev: u64,
    /// When the listener paused: a track that ends meanwhile brings the next
    /// one paused. A renderer that sounds seconds later was not paused, or goes on.
    held: Option<Instant>,
    status: Status, error: String, pub(crate) order: Vec<usize>, loaded: bool, loading: bool,
    next_preload_requested: bool,
    /// The loaded track's duration as Chilpa knows it. A renderer can keep
    /// reporting the previous track's for a while after a load, so its own
    /// counts only when this is unknown.
    own_duration: f64,
    /// The listen of the track on the receiver, from its load until it ends
    /// or is left, one carried to it with its track, and one left on it.
    listen: heard::CastListen,
}
impl Casting {
    pub(crate) fn inspected_selection(&self) -> Option<&Device> { self.selected.as_ref() }
    pub(crate) fn inspected_status(&self) -> &Status { &self.status }
    pub(crate) fn inspected_error(&self) -> &str { &self.error }
    pub(crate) fn active(&self) -> bool { self.selected.is_some() }
    /// A track was sent to the receiver and it has not said it plays it.
    pub(crate) fn loading(&self) -> bool { self.loading }
    /// What the services are sent of the track the receiver plays.
    pub(crate) fn sounding(&self) -> Option<&crate::scrobble::Listen> { self.listen.sounding() }
    fn send(&self, order: Order) { if let Some(worker) = &self.worker { worker.send(self.generation, order); } }
    fn advance(&mut self) { self.generation = self.generation.wrapping_add(1); }
}
impl Chilpa {
    pub(crate) fn cast_offline(&mut self) {
        self.cast_picker(false);
        if self.casting.active() { self.cast_disconnect(); }
        self.end_cast_listens();
        if let Some(worker) = self.casting.worker.take() { std::thread::spawn(move || drop(worker)); }
        self.casting.inventory.set_online(false);
    }

    pub(crate) fn shutdown_cast(&mut self) { self.end_cast_listens(); self.casting.worker.take(); }

    /// I also accept an explicitly addressed renderer for protocol tests.
    pub fn cast_connect_device(&mut self, device: Device) {
        if self.offline() { self.casting.error = chilpa_core::network::blocked(); return; }
        if self.casting.selected.as_ref().is_some_and(|selected| selected.id == device.id && selected.kind == device.kind) && self.casting.error.is_empty() { return; }
        self.casting.disconnecting = false; self.casting.local_start = None;
        // A track playing on another receiver goes on at this one, and its
        // listen with it.
        self.carry_cast_listen();
        self.cast_session_on(Some(&device));
        let sounded = self.now.playing && !self.now.paused;
        self.catch_up();
        // One its output failed unread goes on at the receiver all the same.
        let transfer = sounded && (self.now.playing || self.routing.failed_on().is_some());
        self.casting.advance();
        if self.casting.worker.is_none() {
            let originals = self.servers.opener.clone().map(|opener| opener as std::sync::Arc<dyn Originals>);
            self.casting.worker = Some(Worker::new(originals));
        }
        self.casting.order = self.player.as_ref().map(|_| {
            let order = self.local_order();
            if order.len() == self.queue.len() { order } else { (0..self.queue.len()).collect() }
        }).unwrap_or_else(|| if self.casting.order.len() == self.queue.len() { self.casting.order.clone() } else { (0..self.queue.len()).collect() });
        self.base = 0;
        // The player goes with the connection: its plays are settled here,
        // and the listen of the track it was playing is carried to the
        // receiver.
        let ahead = self.leave_for_next();
        let player = self.retire_player(crate::plays::Leaving::Abandoned);
        // The receiver takes the track a Next went to, not the one left.
        if let Some(ahead) = ahead { self.wait_at(ahead); }
        self.casting.selected = Some(device.clone()); self.casting.connected = false;
        self.casting.status = Status::default(); self.casting.error.clear(); self.casting.loaded = false;
        self.now.bit_perfect = false;
        self.casting.loading = false;
        self.casting.send(Order::Connect(device, player));
        if transfer && !self.queue.is_empty() {
            self.cast_hand_over(self.now.index.min(self.queue.len()-1), self.now.seconds);
        } else {
            // Nothing goes on at the receiver: what was carried is written.
            self.end_cast_listens();
            self.now.playing = false; self.rows.ran_out = false;
        }
    }
    pub fn cast_disconnect(&mut self) {
        // The track stays where it was: its listen waits for this computer.
        self.leave_cast_listens();
        self.casting.disconnecting = self.casting.worker.is_some();
        self.casting.local_start = None;
        self.cast_session_on(None);
        self.casting.advance(); self.casting.send(Order::Disconnect);
        self.casting.selected = None; self.casting.connected = false; self.casting.loaded = false;
        self.casting.loading = false; self.casting.next_preload_requested = false; self.casting.error.clear();
        self.now.playing = false; self.now.paused = false; self.now.bit_perfect = false;
        self.rows.ran_out = false;
    }
    pub fn cast_destination(&self) -> Option<String> { self.casting.selected.as_ref().map(|d| d.name.clone()) }
    pub(crate) fn cast_load(&mut self, index: usize, position: f64, paused: bool) {
        self.cast_load_order(index, position, paused, false);
    }
    fn cast_load_advanced(&mut self, index: usize, position: f64, paused: bool) {
        self.cast_load_order(index, position, paused, true);
    }
    fn cast_load_order(&mut self, index: usize, position: f64, paused: bool, advanced: bool) {
        let Some(path) = self.queue.get(index).cloned() else { return };
        self.restored_at = None; self.rows.ran_out = false;
        self.close_cast_listen(false);
        self.casting.advance(); self.casting.error.clear(); self.casting.loaded = false;
        self.casting.loading = true;
        self.casting.next_preload_requested = false;
        if self.casting.order.len() != self.queue.len() { self.cast_order(); }
        self.now = NowPlaying { path: path.clone(), index, queue_len: self.queue.len(), seconds: position.max(0.0), playing: true, paused, ..Default::default() }; self.casting.held = paused.then(Instant::now);
        self.casting.send(Order::Load(path, position.max(0.0), paused, advanced));
    }
    pub(crate) fn cast_pause(&mut self, paused: bool) {
        self.casting.error.clear(); self.now.error.clear();
        if !paused && !self.casting.loaded && !self.casting.loading {
            self.cast_load(self.now.index, self.now.seconds, false);
        } else if self.casting.loaded || self.casting.loading {
            self.casting.send(Order::Action(Action::Pause(paused)));
        }
        self.now.paused = paused; self.casting.held = paused.then(Instant::now);
    }
    pub(crate) fn cast_seek(&mut self, position: f64) {
        if !position.is_finite() { return; }
        self.casting.error.clear(); self.now.error.clear();
        self.now.seconds = position.max(0.0);
        if self.casting.loaded || self.casting.loading { self.casting.send(Order::Action(Action::Seek(self.now.seconds))); }
    }
    pub(crate) fn cast_stop(&mut self) {
        self.end_cast_listens();
        self.casting.advance(); self.casting.loaded = false; self.casting.loading = false; self.now.playing = false; self.now.paused = false; self.now.seconds = 0.0;
        self.casting.next_preload_requested = false;
        self.casting.send(Order::Action(Action::Stop));
    }
    /// The order the receiver walks the queue in, made again when it no
    /// longer fits the queue. Shuffled, it follows the rule this computer
    /// does (`set_shuffle`): what was walked up to the track in front stays
    /// behind it, and only the rest is shuffled.
    pub(crate) fn cast_order(&mut self) {
        let len = self.queue.len();
        self.casting.order = if self.shuffle {
            let walk = self.local_order();
            let walk = if walk.len() == len { walk } else { (0..len).collect() };
            self.shuffle_ahead(&walk)
        } else { (0..len).collect() };
    }
    pub(crate) fn cast_upcoming(&self) -> Vec<usize> {
        let at = self.casting.order.iter().position(|i| *i == self.now.index).unwrap_or(0);
        self.casting.order.iter().skip(at).copied().filter(|i| !self.removed.get(*i).copied().unwrap_or(false)).collect()
    }
    fn cast_next_index(&mut self, natural: bool) -> Option<usize> {
        if self.casting.order.len() != self.queue.len() {
            let order = if self.shuffle {
                let walk = self.local_order();
                let walk = if walk.len() == self.queue.len() { walk } else { (0..self.queue.len()).collect() };
                self.shuffle_ahead(&walk)
            } else { (0..self.queue.len()).collect() };
            let at = order.iter().position(|i| *i == self.now.index).unwrap_or(0);
            let upcoming = order.iter().skip(at).copied().filter(|i| !self.removed.get(*i).copied().unwrap_or(false)).collect::<Vec<_>>();
            return upcoming.iter().copied().find(|i| *i != self.now.index).or_else(|| {
                if natural && self.repeat == Repeat::One { Some(self.now.index) }
                else if self.repeat == Repeat::All { order.iter().copied().find(|i| !self.removed.get(*i).copied().unwrap_or(false)) }
                else { None }
            });
        }
        let upcoming = self.cast_upcoming();
        upcoming.iter().copied().find(|i| *i != self.now.index).or_else(|| {
            if natural && self.repeat == Repeat::One { Some(self.now.index) }
            else if self.repeat == Repeat::All { self.casting.order.iter().copied().find(|i| !self.removed.get(*i).copied().unwrap_or(false)) }
            else { None }
        })
    }
    pub(crate) fn cast_next(&mut self, natural: bool) {
        // Next leaves a track heard, not skipped, as it does on this computer.
        self.close_cast_listen(true);
        // A mark keeps the track it stopped on in view, as on this computer
        // (`finish_queue`).
        if natural && self.stop_after == Some(self.now.index) { self.cast_stop(); self.finish_queue(); return; }
        if natural && self.repeat == Repeat::One { self.cast_load_advanced(self.now.index, 0.0, self.casting.held.is_some()); return; }
        if self.casting.order.len() != self.queue.len() { self.cast_order(); }
        let next = self.cast_next_index(natural);
        match next {
            Some(index) => if natural { self.cast_load_advanced(index, 0.0, self.casting.held.is_some()) } else { self.cast_load(index, 0.0, false) },
            // The end of the queue, as on this computer (`finish_queue`).
            None => {
                let stopped = !natural && !self.now.playing && !self.rows.ran_out;
                self.cast_stop();
                if stopped { self.finish_stopped_queue(); } else { self.finish_queue(); }
            }
        }
    }
    pub(crate) fn cast_previous(&mut self) {
        let at = self.casting.order.iter().position(|i| *i == self.now.index).unwrap_or(0);
        let previous = self.casting.order[..at].iter().rev().copied().find(|i| !self.removed.get(*i).copied().unwrap_or(false));
        if let Some(index) = previous { self.cast_load(index, 0.0, false); }
        else { self.cast_seek(0.0); }
    }
    pub(crate) fn cast_volume(&self) -> VolumeView {
        VolumeView { percent: (self.casting.status.volume.unwrap_or(1.0) * 100.0).round() as u8, muted: self.casting.status.muted.unwrap_or(false), hardware: true, locked: self.casting.status.volume.is_none(), why: chilpa_i18n::t("Receiver volume") }
    }
    pub(crate) fn cast_set_volume(&mut self, percent: u8) {
        let level = f64::from(percent.min(100)) / 100.0;
        self.casting.status.volume = Some(level);
        self.casting.send(Order::Action(Action::Volume(level)));
    }
    pub(crate) fn cast_set_muted(&mut self, muted: bool) {
        self.casting.status.muted = Some(muted);
        self.casting.send(Order::Action(Action::Mute(muted)));
    }
    /// The local output as the picker names it, read at the listing's
    /// current revision.
    fn name_local_output(&mut self) {
        self.casting.local_output_rev = self.outputs_revision();
        let (output, _) = self.chosen_output();
        self.casting.local_output = self.output_names(&output);
    }
    pub(crate) fn poll_cast(&mut self) {
        self.poll_inventory();
        if self.casting.picker {
            // Somebody is looking at the local output's name: the listing keeps itself current, and the name follows it.
            self.outputs_listing.watch_for(Duration::from_secs(6));
            if self.casting.local_output_rev != self.outputs_revision() { self.name_local_output(); }
        }
        let events = self.casting.worker.as_ref().map(|w| w.poll()).unwrap_or_default();
        for (generation, event) in events {
            if generation != self.casting.generation { continue; }
            self.cast_event(event);
        }
        // A play here that went on with a track left on a receiver took
        // its listen above; one nothing went on with in time is written.
        self.settle_left_cast_listen(Instant::now());
    }
    /// What the receiver's worker said, for the session in front.
    fn cast_event(&mut self, event: Event) {
        match event {
            Event::Connected => self.casting.connected = true,
            Event::Loaded(metadata, mime, presentation) => {
                self.casting.connected = true; self.casting.loaded = true; self.casting.loading = false; self.casting.error.clear(); self.casting.held = self.casting.held.map(|_| Instant::now());
                self.now.title = metadata.title; self.now.artist = metadata.artist; self.now.album = metadata.album;
                self.now.total_seconds = metadata.duration; self.now.format = if presentation.repackaged { chilpa_i18n::t("Same DSD bits repackaged as DSF · no transcoding by Chilpa · receiver processing unknown") } else { chilpa_i18n::t("Original bytes · no transcoding by Chilpa · receiver processing unknown") };
                self.now.quality = self.sent_quality(&mime, presentation.bits, presentation.rate);
                self.now.artwork_path = presentation.artwork.map(|p| p.display().to_string()).unwrap_or_default();
                let path = std::path::PathBuf::from(&self.now.path);
                self.name_from_source(&path);
                self.name_from_heard();
                self.catalog_context(Some(sent_codec(&mime).as_deref()));
                self.casting.own_duration = self.now.total_seconds;
                self.open_cast_listen();
                self.load_lyrics(&path, None);
            }
            Event::Status(status, heard_ms) => {
                if self.casting.loaded {
                    self.now.playing = !matches!(status.state, State::Stopped | State::Finished);
                    self.now.paused = status.state == State::Paused;
                    if let Some(position) = status.position.filter(|p| p.is_finite()) { self.now.seconds = position.max(0.0); self.now.lyrics_line = self.line_at(self.now.seconds); }
                    if self.casting.own_duration <= 0.0 { if let Some(duration) = status.duration.filter(|d| d.is_finite() && *d > 0.0) { self.now.total_seconds = duration; } }
                    let duration = self.casting.own_duration.max(self.now.total_seconds);
                    let remaining = duration - status.position.unwrap_or(self.now.seconds).max(0.0);
                    if !self.casting.next_preload_requested
                        && duration > 0.0
                        && remaining <= 10.0
                        && self.stop_after != Some(self.now.index)
                    {
                        if let Some(index) = self.cast_next_index(true) {
                            if let Some(path) = self.queue.get(index).cloned() {
                                self.casting.next_preload_requested = true;
                                self.casting.send(Order::Preload(path));
                            }
                        }
                    }
                }
                if status.state == State::Playing && self.casting.held.is_some_and(|at| at.elapsed() >= Duration::from_secs(5)) { self.casting.held = None; }
                self.casting.status = status;
                // The session's own answer is this renderer's evidence: nothing else probes it.
                if let Some(device) = &self.casting.selected { self.casting.inventory.session_alive(&EndpointKey::of(device), Instant::now()); }
                self.cast_heard(heard_ms, self.casting.status.duration);
            }
            Event::Ended => { self.close_cast_listen(true); self.cast_next(true); }
            Event::Failed(error) => { self.leave_cast_listens(); self.casting.error = error.clone(); self.now.error = error; self.now.playing = false; self.now.paused = false; self.rows.ran_out = false; self.casting.loaded = false; self.casting.loading = false; }
            Event::ControlFailed(error) => { self.casting.error = error.clone(); self.now.error = error; },
            Event::Disconnected => {
                self.leave_cast_listens();
                self.casting.connected = false; self.casting.selected = None;
                self.casting.inventory.set_active(None);
                self.casting.loading = false; self.casting.loaded = false; self.casting.disconnecting = false;
                self.now.playing = false; self.now.paused = false; self.rows.ran_out = false;
                if let Some((index, device, position)) = self.casting.local_start.take() {
                    self.spawn_from(index, &device, false, position, crate::Relaunch::Track);
                }
            },
        }
    }
    /// The receiver is lost as its worker says it: a command or its status
    /// failed with `failed`, then it is gone when `gone`. For tests that
    /// have no receiver.
    #[cfg(test)]
    pub(crate) fn cast_receiver_lost(&mut self, failed: Option<&str>, gone: bool) {
        if let Some(error) = failed { self.cast_event(Event::Failed(error.to_string())); }
        if gone { self.cast_event(Event::Disconnected); }
    }
    /// A receiver chosen and answering, with no worker behind it: what is
    /// sent to it goes nowhere. For tests that have no receiver.
    #[cfg(test)]
    pub(crate) fn cast_to_a_receiver_for_tests(&mut self) {
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], 9));
        self.casting.selected = Some(Device { id: "test".into(), name: "Test".into(), model: "Test".into(), kind: chilpa_cast::Kind::Dlna, address, description: String::new() });
        self.casting.connected = true;
    }
    /// What the receiver was sent, named as the track it is: a server's or
    /// a source's track sent as plain PCM is named by the codec its source
    /// declared, not by the type it travels as (`Quality::source_codec`).
    /// A type nobody can name leaves a source's track unnamed; a server's
    /// is named by the codec its library row read from the same file.
    pub(crate) fn sent_quality(&mut self, mime: &str, bits: Option<u8>, rate: Option<u32>) -> crate::Quality {
        let path = self.now.path.clone();
        let sent = sent_codec(mime);
        let codec = match sent {
            None if crate::source_opener::of_plugin(&path).is_some() => None,
            _ => self.remote_codec_of(&path, sent.as_deref()),
        };
        crate::Quality::of_track(&path, codec.as_deref(), bits, rate)
    }
    /// Fills what is missing about the current track from the catalog.
    /// `sent` is what a receiver was sent: none before anything was sent,
    /// `Some(None)` for a type nobody can name (`sent_codec`).
    pub(crate) fn catalog_context(&mut self, sent: Option<Option<&str>>) {
        let path = self.now.path.clone();
        let track = self.library().and_then(|lib| lib.tracks_by_paths(&[path.clone()]).ok()).and_then(|mut rows| rows.pop().flatten());
        let declared = match track {
            Some(track) => {
                self.now.album_id = track.album_id.unwrap_or_default();
                if self.now.total_seconds <= 0.0 { self.now.total_seconds = track.duration_ms as f64 / 1000.0; }
                if self.now.artwork_path.is_empty() { self.now.artwork_path = track.artwork_path.unwrap_or_default(); }
                if self.now.title.is_empty() { self.now.title = track.title; }
                if self.now.artist.is_empty() { self.now.artist = track.artist; }
                if self.now.album.is_empty() { self.now.album = track.album; }
                (track.codec, track.bit_depth, track.sample_rate_hz)
            }
            // A source's track sent as a type nobody can name stays unnamed.
            None if sent == Some(None) => return,
            // Otherwise, from the format its source declared: its own, or
            // its record's.
            None => {
                let Some(format) = crate::source_opener::of_plugin(&path).and_then(|_| self.catalog.declared_format(&path)) else { return };
                (Some(format.codec).filter(|codec| !codec.is_empty()), format.bits, format.rate)
            }
        };
        // I retain measured file quality and fill missing source metadata from
        // the catalog, just as the reference player's cast presentation does.
        // A server's or a source's track is named by the rule plain PCM
        // follows, and a declared resolution goes only with the codec it was
        // declared with: DSD sent as PCM does not take DSD's rate. A file is
        // named by its extension.
        let (codec, bits, rate) = declared;
        let named = crate::Quality::source_codec(sent.flatten(), || codec.clone());
        let fits = !chilpa_models::RemoteEntry::is_remote(&path) || crate::Quality::resolution_fits(named.as_deref(), codec.as_deref());
        let (bits, rate) = if fits { (bits, rate) } else { (None, None) };
        let quality = crate::Quality::of_track(&path, named.as_deref(), self.now.quality.bits.or(bits), self.now.quality.rate_hz.or(rate));
        self.now.quality = self.with_bitrate(&path, quality);
    }
}

/// The codec a receiver was sent, by its media type: the extension the
/// media server serves that type as, or the codec another name of the type
/// says (as a server's listing gives it); "pcm" for raw PCM. None for a
/// type nobody can name, "application/octet-stream" among them.
pub(crate) fn sent_codec(mime: &str) -> Option<String> {
    if let Some(extension) = chilpa_cast::media_server::extension(mime) {
        return Some(extension.to_string());
    }
    let base = mime.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    let codec = match base.as_str() {
        "application/flac" | "application/x-flac" => "flac",
        "audio/x-mp3" | "audio/mpeg3" => "mp3",
        "audio/x-ogg" | "application/ogg" => "ogg",
        "audio/x-wavpack" => "wavpack",
        "audio/x-monkeys-audio" => "ape",
        "audio/x-dsd" => "dsd",
        "audio/l16" | "audio/l24" | "audio/lpcm" => "pcm",
        _ => return None,
    };
    Some(codec.to_string())
}
