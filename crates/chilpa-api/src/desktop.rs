//! The desktop around the window: its media controls, its tray icon and
//! the launch of a second Chilpa.
//!
//! What plays goes out to the desktop's widget, its media keys and the
//! tray's tooltip, and what they ask comes back, on every poll. The window
//! is asked only for what the facade cannot do: show itself, hide, and
//! close.

use crate::Chilpa;
#[cfg(target_os = "linux")]
use crate::NowPlaying;
#[cfg(target_os = "linux")]
use chilpa_mpris::{MediaEvent, PlaybackStatus, TrackMeta};
use std::collections::VecDeque;

#[cfg(target_os = "macos")]
use chilpa_appkit::tray::Labels as TrayLabels;
#[cfg(target_os = "linux")]
use chilpa_mpris::tray::Labels as TrayLabels;
#[cfg(windows)]
use chilpa_winshell::tray::Labels as TrayLabels;

mod launch;
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
use std::time::Duration;

/// What the desktop asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowRequest {
    /// Come to the front: the widget was clicked, or Chilpa was launched
    /// again.
    Raise,
    /// Show if hidden, hide if in sight: the tray icon was clicked.
    Toggle,
    Quit,
    /// Quit, asking first when that is wanted: the tray's Quit.
    QuitAsked,
    /// Leave the mini player for the whole window: the tray's menu.
    FullPlayer,
    /// A launch brought paths to open as temporary media: come to the
    /// front, and `take_open_request` has them.
    Open,
}

#[derive(Default)]
pub(crate) struct Desktop {
    #[cfg(target_os = "linux")]
    link: Option<(chilpa_mpris::Handle, async_channel::Receiver<MediaEvent>)>,
    /// Where the tray sends what it is asked, the same way as the controls.
    #[cfg(target_os = "linux")]
    tell: Option<async_channel::Sender<MediaEvent>>,
    #[cfg(target_os = "linux")]
    tray: Option<chilpa_mpris::tray::Handle>,
    /// The desktop's portals, inside a sandbox: its colours, and where a
    /// chosen folder lives on the host.
    #[cfg(target_os = "linux")]
    pub(crate) portal: Option<chilpa_mpris::portal::Portal>,
    /// The portal's answer the tray's glyph last followed.
    #[cfg(target_os = "linux")]
    appearance_seen: u64,
    /// What the tray's tooltip was last told.
    #[cfg(target_os = "linux")]
    tray_said: (String, String),
    /// What the desktop was last told, to tell it only what changed.
    #[cfg(target_os = "linux")]
    told: (Option<TrackMeta>, Option<PlaybackStatus>),
    /// The volume revision the desktop was last told about.
    #[cfg(target_os = "linux")]
    volume_told: u64,
    /// A jump the desktop has not heard of yet, in seconds.
    pub(crate) seeked: Option<f64>,
    /// When the back button last restarted the track, for the second press.
    pub(crate) back_restarted: Option<std::time::Instant>,
    /// What the menu-bar item and the Dock ask of a Mac.
    #[cfg(target_os = "macos")]
    mac: MacDesktop,
    /// The notification-area icon of Windows and what it asks.
    #[cfg(windows)]
    win: WinDesktop,
    pub(crate) requests: VecDeque<WindowRequest>,
    /// Whether the mini player stands for the window, hidden or not.
    mini_up: bool,
    /// Paths a launch asked to open, until the window takes them.
    pub(crate) opening: Vec<String>,
}

/// What the menu-bar item or the Dock asked, until the facade takes it.
#[cfg(target_os = "macos")]
enum MacAsked {
    Tray(chilpa_appkit::tray::Event),
    /// A media key, the Control Center widget or the lock screen.
    Media(chilpa_appkit::media::Command),
    /// The Dock or the Finder asked Chilpa to open again.
    Reopen,
}

#[cfg(target_os = "macos")]
#[derive(Default)]
struct MacDesktop {
    tell: Option<std::sync::mpsc::Sender<MacAsked>>,
    asked: Option<std::sync::mpsc::Receiver<MacAsked>>,
    /// The system's Now Playing, when it took Chilpa.
    now_playing: Option<chilpa_appkit::nowplaying::NowPlaying>,
    /// What it was last told, to tell it only what changed.
    told: (Option<chilpa_appkit::media::Track>, Option<chilpa_appkit::media::Status>),
}

#[cfg(windows)]
#[derive(Default)]
struct WinDesktop {
    tray: Option<chilpa_winshell::tray::Handle>,
    tell: Option<std::sync::mpsc::Sender<chilpa_winshell::tray::Event>>,
    asked: Option<std::sync::mpsc::Receiver<chilpa_winshell::tray::Event>>,
    /// What the tooltip was last told.
    said: (String, String),
    /// Whether the machine is held awake, as last asked.
    awake: bool,
    /// The system's media controls, once Chilpa's window is there.
    now_playing: Option<chilpa_winshell::nowplaying::NowPlaying>,
    media: Option<std::sync::mpsc::Receiver<chilpa_winshell::media::Command>>,
    /// When the window was last looked for, and until when it is.
    looked: Option<(std::time::Instant, std::time::Instant)>,
    /// What the media controls were last told, to tell them only what changed.
    told: (Option<chilpa_winshell::media::Track>, Option<chilpa_winshell::media::Status>),
}

/// The cover as an address the desktop can open.
#[cfg(any(target_os = "linux", target_os = "macos", test))]
fn art_url(path: &str) -> Option<String> {
    if path.is_empty() {
        None
    } else if path.contains("://") {
        Some(path.to_owned())
    } else {
        url::Url::from_file_path(path).ok().map(String::from)
    }
}

#[cfg(target_os = "linux")]
fn meta_of(now: &NowPlaying) -> TrackMeta {
    TrackMeta {
        title: now.title.clone(),
        artist: now.artist.clone(),
        album: now.album.clone(),
        duration: (now.total_seconds > 0.0).then(|| Duration::from_secs_f64(now.total_seconds)),
        art_url: art_url(&now.artwork_path),
        url: None,
    }
}

impl Chilpa {
    /// Whether this is the only Chilpa open. A second launch asks the first
    /// to show its window and is told `false`: it should end there, before
    /// it opens anything.
    pub fn only_instance() -> bool {
        #[cfg(target_os = "linux")]
        return chilpa_mpris::instance::acquire(&launch::paths_from(std::env::args_os().skip(1)));
        #[cfg(windows)]
        return chilpa_winshell::instance::acquire(&launch::paths_from(std::env::args_os().skip(1)));
        #[cfg(not(any(target_os = "linux", windows)))]
        true
    }

    /// What the process sets before the window's toolkit starts, where the
    /// platform asks for something: on Windows the taskbar identity and the
    /// font engine.
    pub fn prepare_process() {
        #[cfg(windows)]
        chilpa_winshell::prepare_process();
    }

    #[cfg(all(test, target_os = "linux"))]
    pub(crate) fn media_controls_started(&self) -> bool {
        self.desktop.tell.is_some()
    }

    /// Puts Chilpa on the desktop's media controls, where there are any,
    /// and its icon on the panel, if that is wanted.
    pub fn start_media_controls(&mut self) {
        // Not before the library is current: `start_services` starts it then.
        if self.library_upgrading() { return; }
        #[cfg(target_os = "linux")]
        {
            let (tx, rx) = async_channel::unbounded();
            let tell = tx.clone();
            let handle = chilpa_mpris::spawn(move |event| {
                let _ = tell.try_send(event);
            });
            self.desktop.link = handle.map(|handle| (handle, rx));
            self.desktop.tell = Some(tx);
            self.desktop.portal = crate::sandbox::start_portal();
            if self.tray_wanted() {
                self.start_tray();
            }
        }
        #[cfg(target_os = "macos")]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            let reopened = tx.clone();
            chilpa_appkit::reopen::on_reopen(move || {
                let _ = reopened.send(MacAsked::Reopen);
            });
            let media = tx.clone();
            let now_playing = chilpa_appkit::nowplaying::start(move |command| {
                let _ = media.send(MacAsked::Media(command));
            });
            self.desktop.mac = MacDesktop { tell: Some(tx), asked: Some(rx), now_playing, ..MacDesktop::default() };
            if self.tray_wanted() {
                self.start_tray();
            }
        }
        #[cfg(windows)]
        {
            let (tx, rx) = std::sync::mpsc::channel();
            // The media controls and the keep-awake state outlive a restart
            // of the desktop's side: dropping them would leave the machine
            // held awake, or the controls registered twice.
            let kept = std::mem::take(&mut self.desktop.win);
            self.desktop.win = WinDesktop { tell: Some(tx), asked: Some(rx), tray: None, said: Default::default(), ..kept };
            if self.tray_wanted() {
                self.start_tray();
            }
        }
    }

    /// Whether the icon is on the panel now.
    pub fn tray_present(&self) -> bool {
        #[cfg(target_os = "linux")]
        return self.desktop.tray.is_some();
        #[cfg(target_os = "macos")]
        return chilpa_appkit::tray::present();
        #[cfg(windows)]
        return self.desktop.win.tray.is_some();
        #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
        false
    }

    /// Puts the icon on the panel, if it is not there already.
    pub(crate) fn start_tray(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if self.desktop.tray.is_some() {
                return;
            }
            let Some(tell) = self.desktop.tell.clone() else { return };
            let glyph = crate::tray::glyph_of(&self.tray_glyph(), crate::sandbox::prefers_dark());
            let said = crate::tray::said(self.now.playing.then_some(&self.now), self.now.playing && !self.now.paused);
            let labels = tray_labels(self.desktop.mini_up);
            self.desktop.tray = chilpa_mpris::tray::spawn(glyph, labels, chilpa_mpris::tray::Said { title: said.0.clone(), lines: said.1.clone() }, move |event| {
                let _ = tell.try_send(event);
            });
            self.desktop.tray_said = said;
        }
        #[cfg(target_os = "macos")]
        {
            let Some(tell) = self.desktop.mac.tell.clone() else { return };
            chilpa_appkit::tray::create(&self.tray_glyph(), &tray_labels(self.desktop.mini_up), move |event| {
                let _ = tell.send(MacAsked::Tray(event));
            });
        }
        #[cfg(windows)]
        {
            if self.desktop.win.tray.is_some() {
                return;
            }
            let Some(tell) = self.desktop.win.tell.clone() else { return };
            let said = crate::tray::said(self.now.playing.then_some(&self.now), self.now.playing && !self.now.paused);
            let tell = std::sync::Mutex::new(tell);
            self.desktop.win.tray = chilpa_winshell::tray::spawn(&self.tray_glyph(), tray_labels(self.desktop.mini_up), &said.0, &said.1, move |event| {
                if let Ok(tell) = tell.lock() {
                    let _ = tell.send(event);
                }
            });
            self.desktop.win.said = said;
        }
    }

    /// Takes the icon off the panel.
    pub(crate) fn stop_tray(&mut self) {
        #[cfg(target_os = "linux")]
        {
            self.desktop.tray = None;
        }
        #[cfg(target_os = "macos")]
        chilpa_appkit::tray::remove();
        #[cfg(windows)]
        {
            self.desktop.win.tray = None;
        }
    }

    /// Shows the glyph the preference asks for now.
    pub(crate) fn recolor_tray(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.desktop.tray {
            tray.recolor(crate::tray::glyph_of(&self.tray_glyph(), crate::sandbox::prefers_dark()));
        }
        #[cfg(target_os = "macos")]
        chilpa_appkit::tray::set_glyph(&self.tray_glyph());
        #[cfg(windows)]
        if let Some(tray) = &self.desktop.win.tray {
            tray.recolor(&self.tray_glyph());
        }
    }

    /// The mini player took the window's place, or gave it back.
    pub fn mini_player_up(&mut self, up: bool) {
        self.desktop.mini_up = up;
        self.relabel_tray();
    }

    /// The tray's menu in the language of the moment.
    pub fn relabel_tray(&mut self) {
        #[cfg(target_os = "linux")]
        if let Some(tray) = &self.desktop.tray {
            tray.relabel(tray_labels(self.desktop.mini_up));
        }
        #[cfg(target_os = "macos")]
        chilpa_appkit::tray::relabel(&tray_labels(self.desktop.mini_up));
        #[cfg(windows)]
        if let Some(tray) = &self.desktop.win.tray {
            tray.relabel(tray_labels(self.desktop.mini_up));
        }
    }

    /// What the desktop asks of the window, one request at a time.
    pub fn window_request(&mut self) -> Option<WindowRequest> {
        #[cfg(target_os = "linux")]
        {
            let opened = chilpa_mpris::instance::take_opened();
            if !opened.is_empty() {
                self.desktop.opening.extend(opened);
                self.desktop.requests.push_back(WindowRequest::Open);
            }
            if chilpa_mpris::instance::take_present() {
                self.desktop.requests.push_back(WindowRequest::Raise);
            }
        }
        #[cfg(windows)]
        {
            let opened = chilpa_winshell::instance::take_opened();
            if !opened.is_empty() {
                self.desktop.opening.extend(opened);
                self.desktop.requests.push_back(WindowRequest::Open);
            }
            if chilpa_winshell::instance::take_present() {
                self.desktop.requests.push_back(WindowRequest::Raise);
            }
        }
        // Files asked for while the library is upgraded open once it is
        // current: opening one plays it, behind the startup cover.
        if self.library_upgrading() {
            let at = self.desktop.requests.iter().position(|request| *request != WindowRequest::Open)?;
            return self.desktop.requests.remove(at);
        }
        self.desktop.requests.pop_front()
    }

    /// The paths a launch asked to open, as `open_media::read` takes them
    /// under the kind `launch`: one per line. Said once.
    pub fn take_open_request(&mut self) -> Option<String> {
        if self.library_upgrading() { return None; }
        let paths = std::mem::take(&mut self.desktop.opening);
        (!paths.is_empty()).then(|| paths.join("\n"))
    }

    /// Does what the desktop asked and tells it what plays now.
    pub(crate) fn advance_desktop(&mut self) {
        #[cfg(windows)]
        {
            use chilpa_winshell::tray::Event;
            // Apart from the tray: a tray that did not start must not let
            // the machine sleep mid-track.
            let sounding = self.now.playing && !self.now.paused;
            if sounding != self.desktop.win.awake {
                chilpa_winshell::power::set_playing(sounding);
                self.desktop.win.awake = sounding;
            }
            self.win_media();
            let Some(asked) = &self.desktop.win.asked else { return };
            let events: Vec<_> = std::iter::from_fn(|| asked.try_recv().ok()).collect();
            for event in events {
                let sounding = self.now.playing && !self.now.paused;
                match event {
                    Event::PlayPause => self.set_paused(sounding),
                    Event::Next => self.next_track(),
                    Event::Previous => {
                        let (device, bit_perfect) = self.chosen_output();
                        self.back_pressed(&device, bit_perfect);
                    }
                    Event::ToggleWindow => self.desktop.requests.push_back(WindowRequest::Toggle),
                    Event::FullPlayer => self.desktop.requests.push_back(WindowRequest::FullPlayer),
                    Event::QuitAsked => self.desktop.requests.push_back(WindowRequest::QuitAsked),
                }
            }
            if let Some(tray) = &self.desktop.win.tray {
                let said = crate::tray::said(self.now.playing.then_some(&self.now), self.now.playing && !self.now.paused);
                if said != self.desktop.win.said {
                    tray.say(&said.0, &said.1);
                    self.desktop.win.said = said;
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let Some(asked) = &self.desktop.mac.asked else { return };
            let events: Vec<_> = std::iter::from_fn(|| asked.try_recv().ok()).collect();
            for event in events {
                self.mac_asked(event);
            }
            self.tell_now_playing();
        }
        #[cfg(target_os = "linux")]
        {
            // The portal said the desktop changed its colours; the "auto"
            // glyph follows them.
            let said = crate::sandbox::appearance_revision();
            if said != self.desktop.appearance_seen {
                self.desktop.appearance_seen = said;
                self.recolor_tray();
            }
            let Some((_, asked)) = &self.desktop.link else { return };
            let events: Vec<_> = std::iter::from_fn(|| asked.try_recv().ok()).collect();
            for event in events {
                self.desktop_asked(event);
            }
            let status = match (self.now.playing, self.now.paused) {
                (false, _) => PlaybackStatus::Stopped,
                (true, true) => PlaybackStatus::Paused,
                (true, false) => PlaybackStatus::Playing,
            };
            let meta = self.now.playing.then(|| meta_of(&self.now));
            let position = Duration::from_secs_f64(self.now.seconds.max(0.0));
            // The desktop's slider follows the window's. A route that locks
            // the volume reads full, so a slider moved outside snaps back.
            let (said, revision) = (&self.desktop.told, self.volume_revision);
            let due = revision != self.desktop.volume_told || meta != said.0 || said.1 != Some(status);
            let volume = due.then(|| self.player_volume());
            self.desktop.volume_told = revision;
            let Desktop { link: Some((handle, _)), told, seeked, .. } = &mut self.desktop else { return };
            if let Some(volume) = volume {
                handle.set_volume(f64::from(volume.percent) / 100.0);
            }
            let another = meta != told.0;
            if another {
                if let Some(meta) = &meta {
                    handle.set_metadata(meta);
                }
                told.0 = meta;
            }
            if another || told.1 != Some(status) {
                handle.set_playback(status, (status != PlaybackStatus::Stopped).then_some(position));
                told.1 = Some(status);
                *seeked = None;
            } else if let Some(to) = seeked.take() {
                handle.seeked(Duration::from_secs_f64(to.max(0.0)));
            } else if status == PlaybackStatus::Playing {
                handle.set_position(position);
            }
            if let Some(tray) = &self.desktop.tray {
                let said = crate::tray::said(self.now.playing.then_some(&self.now), status == PlaybackStatus::Playing);
                if said != self.desktop.tray_said {
                    tray.say(chilpa_mpris::tray::Said { title: said.0.clone(), lines: said.1.clone() });
                    self.desktop.tray_said = said;
                }
            }
        }
    }

    #[cfg(target_os = "macos")]
    fn mac_asked(&mut self, asked: MacAsked) {
        use chilpa_appkit::tray::Event;
        let sounding = self.now.playing && !self.now.paused;
        match asked {
            MacAsked::Tray(Event::PlayPause) => self.set_paused(sounding),
            MacAsked::Tray(Event::Next) => self.next_track(),
            MacAsked::Tray(Event::Previous) => {
                let (device, bit_perfect) = self.chosen_output();
                self.back_pressed(&device, bit_perfect);
            }
            MacAsked::Tray(Event::ToggleWindow) => self.desktop.requests.push_back(WindowRequest::Toggle),
            MacAsked::Tray(Event::FullPlayer) => self.desktop.requests.push_back(WindowRequest::FullPlayer),
            MacAsked::Tray(Event::QuitAsked) => self.desktop.requests.push_back(WindowRequest::QuitAsked),
            MacAsked::Reopen => self.desktop.requests.push_back(WindowRequest::Raise),
            MacAsked::Media(command) => {
                use chilpa_appkit::media::Command;
                match command {
                    Command::Play if !sounding => self.set_paused(false),
                    Command::Pause if sounding => self.set_paused(true),
                    Command::Play | Command::Pause => {}
                    Command::Toggle => self.set_paused(sounding),
                    Command::Next => self.next_track(),
                    Command::Previous => {
                        let (device, bit_perfect) = self.chosen_output();
                        self.back_pressed(&device, bit_perfect);
                    }
                    Command::Stop => self.stop(),
                    Command::SeekBy(_) | Command::SetPosition(_) => {
                        if let Some(to) = chilpa_appkit::media::seek_target(command, self.now.seconds, self.now.total_seconds) {
                            self.seek(to);
                        }
                    }
                }
            }
        }
    }

    /// Tells the system what plays and how, only when it changed.
    #[cfg(target_os = "macos")]
    fn tell_now_playing(&mut self) {
        use chilpa_appkit::media::{Status, Track};
        let status = match (self.now.playing, self.now.paused) {
            (false, _) => Status::Stopped,
            (true, true) => Status::Paused,
            (true, false) => Status::Playing,
        };
        let track = self.now.playing.then(|| Track {
            title: self.now.title.clone(),
            artist: self.now.artist.clone(),
            album: self.now.album.clone(),
            duration: (self.now.total_seconds > 0.0).then(|| Duration::from_secs_f64(self.now.total_seconds)),
            art_url: art_url(&self.now.artwork_path),
        });
        let position = Duration::from_secs_f64(self.now.seconds.max(0.0));
        let Desktop { mac, seeked, .. } = &mut self.desktop;
        let Some(now_playing) = mac.now_playing.as_mut() else { return };
        let another = track != mac.told.0;
        if another {
            match &track {
                Some(track) => now_playing.set_track(track),
                None => now_playing.clear_track(),
            }
            mac.told.0 = track;
        }
        // The system carries on from the position it is given, so it is told
        // on a change of state, of track or after a jump, not on every poll.
        if another || mac.told.1 != Some(status) || seeked.take().is_some() {
            now_playing.set_playback(status, (status != Status::Stopped).then_some(position));
            mac.told.1 = Some(status);
        }
    }

    /// The system's media controls on Windows: started once the window is
    /// shown, then what they ask is done and what plays is told to them.
    #[cfg(windows)]
    fn win_media(&mut self) {
        use chilpa_winshell::media::{seek_target, Command, Status, Track};
        use std::time::Instant;
        let win = &mut self.desktop.win;
        // Not before the desktop's side starts: during a library upgrade a
        // media key must do nothing, as on the Mac.
        if win.tell.is_none() { return; }
        if win.now_playing.is_none() {
            // Looked for once a second, for two minutes after the first look.
            let now = Instant::now();
            let (last, until) = *win.looked.get_or_insert((now - Duration::from_secs(1), now + Duration::from_secs(120)));
            if now >= until || now.duration_since(last) < Duration::from_secs(1) { return; }
            win.looked = Some((now, until));
            let Some(window) = chilpa_winshell::nowplaying::main_window() else { return };
            let (tx, rx) = std::sync::mpsc::channel();
            win.now_playing = chilpa_winshell::nowplaying::start(window, move |command| {
                let _ = tx.send(command);
            });
            // Taken or refused, it is not looked for again.
            win.looked = Some((now, now));
            win.media = win.now_playing.is_some().then_some(rx);
        }
        let commands: Vec<Command> = win.media.as_ref().map(|media| std::iter::from_fn(|| media.try_recv().ok()).collect()).unwrap_or_default();
        for command in commands {
            let sounding = self.now.playing && !self.now.paused;
            match command {
                Command::Play if !sounding => self.set_paused(false),
                Command::Pause if sounding => self.set_paused(true),
                Command::Play | Command::Pause => {}
                Command::Toggle => self.set_paused(sounding),
                Command::Next => self.next_track(),
                Command::Previous => {
                    let (device, bit_perfect) = self.chosen_output();
                    self.back_pressed(&device, bit_perfect);
                }
                Command::Stop => self.stop(),
                Command::SeekBy(_) | Command::SetPosition(_) => {
                    if let Some(to) = seek_target(command, self.now.seconds, self.now.total_seconds) {
                        self.seek(to);
                    }
                }
            }
        }
        let status = match (self.now.playing, self.now.paused) {
            (false, _) => Status::Stopped,
            (true, true) => Status::Paused,
            (true, false) => Status::Playing,
        };
        let track = self.now.playing.then(|| Track {
            title: self.now.title.clone(),
            artist: self.now.artist.clone(),
            album: self.now.album.clone(),
            duration: (self.now.total_seconds > 0.0).then(|| Duration::from_secs_f64(self.now.total_seconds)),
            art_url: chilpa_winshell::nowplaying::cover(&self.now.artwork_path),
        });
        let position = Duration::from_secs_f64(self.now.seconds.max(0.0));
        let Desktop { win, seeked, .. } = &mut self.desktop;
        let Some(now_playing) = win.now_playing.as_mut() else { return };
        let another = track != win.told.0;
        if another {
            match &track {
                Some(track) => now_playing.set_track(track),
                None => now_playing.clear_track(),
            }
            win.told.0 = track;
        }
        // The system carries on from the position it is given, so it is told
        // on a change of state, of track or after a jump, as on the Mac.
        if another || win.told.1 != Some(status) || seeked.take().is_some() {
            now_playing.set_playback(status, (status != Status::Stopped).then_some(position));
            win.told.1 = Some(status);
        }
    }

    #[cfg(target_os = "linux")]
    fn desktop_asked(&mut self, event: MediaEvent) {
        let sounding = self.now.playing && !self.now.paused;
        match event {
            // Both arrive unasked too: a desktop pauses a paused player
            // before it suspends.
            MediaEvent::Play if !sounding => self.set_paused(false),
            MediaEvent::Pause if sounding => self.set_paused(true),
            MediaEvent::Play | MediaEvent::Pause => {}
            MediaEvent::Toggle => self.set_paused(sounding),
            MediaEvent::Next => self.next_track(),
            MediaEvent::Previous => {
                let (device, bit_perfect) = self.chosen_output();
                self.back_pressed(&device, bit_perfect);
            }
            MediaEvent::Stop => self.stop(),
            MediaEvent::SeekBy(micros) => self.desktop_seek(self.now.seconds + micros as f64 / 1e6),
            MediaEvent::SetPosition(micros) => self.desktop_seek(micros as f64 / 1e6),
            MediaEvent::SetVolume(volume) => self.set_player_volume((volume.clamp(0.0, 1.0) * 100.0).round() as u8),
            MediaEvent::Raise => self.desktop.requests.push_back(WindowRequest::Raise),
            MediaEvent::ToggleWindow => self.desktop.requests.push_back(WindowRequest::Toggle),
            MediaEvent::VolumeBy(notches) => {
                let now = self.player_volume().percent;
                self.set_player_volume(crate::tray::volume_after(now, notches));
            }
            MediaEvent::Quit => self.desktop.requests.push_back(WindowRequest::Quit),
            MediaEvent::FullPlayer => self.desktop.requests.push_back(WindowRequest::FullPlayer),
            MediaEvent::QuitAsked => self.desktop.requests.push_back(WindowRequest::QuitAsked),
        }
    }

    /// A jump asked from outside, kept inside the track. Without a known
    /// length there is nowhere to jump to.
    #[cfg(target_os = "linux")]
    fn desktop_seek(&mut self, to: f64) {
        if self.now.total_seconds > 0.0 {
            self.seek(to.clamp(0.0, self.now.total_seconds));
        }
    }
}

/// The tray's menu, as it reads now. `mini` offers the way back to the
/// whole window.
#[cfg(any(target_os = "linux", target_os = "macos", windows))]
fn tray_labels(mini: bool) -> TrayLabels {
    TrayLabels {
        play_pause: chilpa_i18n::t("Play/Pause"),
        next: chilpa_i18n::t("Next Track"),
        previous: chilpa_i18n::t("Previous Track"),
        show_hide: chilpa_i18n::t("Show/Hide Window"),
        full_player: mini.then(|| chilpa_i18n::t("Back to Full Player")),
        quit: chilpa_i18n::t("Quit Chilpa"),
    }
}

#[cfg(test)]
mod tests {
    use super::art_url;

    #[test]
    fn a_cover_on_disk_goes_out_as_a_file_address() {
        assert_eq!(art_url(""), None, "no cover, no property");
        let (path, address) = if cfg!(windows) {
            ("C:/covers/a b#1.jpg", "file:///C:/covers/a%20b%231.jpg")
        } else {
            ("/covers/a b#1.jpg", "file:///covers/a%20b%231.jpg")
        };
        assert_eq!(art_url(path).as_deref(), Some(address));
        assert_eq!(art_url("https://covers.example/1.jpg").as_deref(), Some("https://covers.example/1.jpg"));
        assert_eq!(art_url("covers/1.jpg"), None, "a path that is not whole is not an address");
    }
}
