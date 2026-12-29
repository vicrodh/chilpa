//! The thread that reads files and goes out to the network.
//!
//! One job at a time, in the order they were asked for. It does not touch
//! the library or the facade: what it finds goes back as a `Done`, and the
//! window's thread decides what to do with it.

use super::artwork::{self, Candidate, Waiting};
use super::draft::{HomeState, Read};
use super::save::{self, Plan, Written};
use super::server::{self, Outcome, Reach, ServerPlan, ServerState};
use chilpa_library::sidecar::load;
use chilpa_library::scan::ContainedTrack;
use chilpa_library::EditTrack;
use chilpa_meta::{discogs, musicbrainz, Failure, Hit, Http, Net, Provider, Release, Reply};
use chilpa_tags::edit::{inspect, placed, snapshot, Layers, Snapshot};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

pub(crate) enum Job {
    /// `hosted` has the homes on a server among the tracks, read from the
    /// library by whoever asked: the worker does not touch the library.
    /// `reach` is how to ask the record's server, when it is on one.
    Open { session: u64, tracks: Vec<EditTrack>, hosted: Vec<HomeState>, reach: Option<Reach> },
    Search { session: u64, turn: u64, provider: Provider, title: String, artist: String, catalog_number: String },
    /// `stop` is set once nobody waits for this load: its work graph
    /// stops at the next request.
    Load { session: u64, turn: u64, provider: Provider, id: String, stop: Arc<AtomicBool> },
    Beets { session: u64, turn: u64, task: super::beets::Task },
    ArtworkSearch { session: u64, turn: u64, provider: Provider, title: String, artist: String, catalog_number: String },
    ArtworkFetch { session: u64, turn: u64, provider: Provider, url: String },
    ArtworkFile { session: u64, turn: u64, path: PathBuf },
    Save { session: u64, plan: Plan },
    SaveServer { session: u64, plan: ServerPlan, reach: Reach },
    /// The library reads what a save left in these tracks.
    Settle { session: u64, library: PathBuf, ids: Vec<i64>, homes: Vec<(chilpa_library::sidecar::Home, String)> },
    /// What the record's sidecars say of it goes.
    Drop { session: u64, plan: super::drop::DropPlan },
}

pub(crate) enum Done {
    Opened { session: u64, tracks: Vec<EditTrack>, reads: Vec<Read>, homes: Vec<HomeState>, layers: Layers, server: Option<ServerState> },
    Found { session: u64, turn: u64, account_epoch:u64, hits: Result<Vec<Hit>, Failure> },
    Loaded { session: u64, turn: u64, account_epoch:u64, release: Result<Release, Failure> },
    Beets { session: u64, turn: u64, slot: Arc<super::beets::Slot> },
    Candidates { session: u64, turn: u64, account_epoch:u64, candidates: Result<Vec<Candidate>, Failure> },
    Cover { session: u64, turn: u64, cover: Result<Waiting, String> },
    Progress { session: u64, done: usize, total: usize },
    Saved { session: u64, written: Written },
    SaveFailed { session: u64, reason: String, written: Written },
    ServerSaved { session: u64, outcome: Outcome },
    Settled { session: u64, settled: super::settle::Settled },
    /// `album`: where its tracks are now, when they were read again.
    Dropped { session: u64, failed: Option<String>, contained: bool, album: Option<i64> },
}

impl Done {
    pub(crate) fn session(&self) -> u64 {
        match self {
            Done::Opened { session, .. }
            | Done::Found { session, .. }
            | Done::Loaded { session, .. }
            | Done::Beets { session, .. }
            | Done::Candidates { session, .. }
            | Done::Cover { session, .. }
            | Done::Progress { session, .. }
            | Done::Saved { session, .. }
            | Done::SaveFailed { session, .. }
            | Done::ServerSaved { session, .. }
            | Done::Settled { session, .. }
            | Done::Dropped { session, .. } => *session,
        }
    }
}

/// The network as it is: `chilpa_core::fetch`, saying who asks.
pub(crate) struct Network {
    agent: String,
}

impl Network {
    pub(crate) fn new() -> Self {
        Self { agent: chilpa_meta::user_agent(env!("CARGO_PKG_VERSION")) }
    }
}

impl Http for Network {
    fn get(&self, url: &str, accept: &str, timeout: Duration, max_bytes: usize) -> Result<Reply, String> {
        let asked = chilpa_core::Fetch { url, user_agent: &self.agent, accept, timeout, max_bytes, authorization:None };
        match chilpa_core::fetch(&asked) {
            Ok(got) => Ok(Reply { status: got.status, headers: got.headers, body: got.body }),
            Err(e) => Err(e.to_string()),
        }
    }
    fn post_as(&self,url:&str,accept:&str,timeout:Duration,max_bytes:usize,authorization:&str)->Result<Reply,String> {
        let asked=chilpa_core::Fetch {url,user_agent:&self.agent,accept,timeout,max_bytes,authorization:Some(authorization)};
        let got=chilpa_core::fetch_oauth(&asked).map_err(|_|"the OAuth exchange could not be completed".to_string())?;
        Ok(Reply {status:got.status,headers:got.headers,body:got.body})
    }
    fn get_as(&self, url: &str, accept: &str, timeout: Duration, max_bytes: usize, authorization: &str) -> Result<Reply,String> {
        if !chilpa_core::permits_authorization(url,authorization) { return Err("credential destination is not allowed".into()); }
        let asked = chilpa_core::Fetch { url, user_agent:&self.agent,accept,timeout,max_bytes,authorization:Some(authorization) };
        let got = chilpa_core::fetch(&asked).map_err(|_| "the authenticated request could not be completed".to_string())?;
        Ok(Reply {status:got.status,headers:got.headers,body:got.body})
    }
}

pub(crate) struct Worker {
    jobs: Sender<Job>,
    done: Receiver<Done>,
}

impl Worker {
    pub(crate) fn start(network: Arc<dyn Http>, credential: discogs::CredentialProvider,epoch:Arc<std::sync::atomic::AtomicU64>) -> Option<Self> {
        let (jobs, asked) = channel::<Job>();
        let (finished, done) = channel::<Done>();
        std::thread::Builder::new()
            .name("chilpa-metadata".into())
            .spawn(move || {
                // Whatever was left in wait belongs to a run that is over.
                artwork::sweep();
                for job in asked {
                    run(job, network.as_ref(), &credential,epoch.load(std::sync::atomic::Ordering::Acquire), &finished);
                }
            })
            .ok()?;
        Some(Self { jobs, done })
    }

    pub(crate) fn ask(&self, job: Job) -> bool {
        self.jobs.send(job).is_ok()
    }

    /// What has finished since the last time this was asked.
    pub(crate) fn finished(&self) -> Vec<Done> {
        self.done.try_iter().collect()
    }
}

/// What a track's container says of it, as what a file would have said.
fn held(track: &EditTrack, inside: Option<&[ContainedTrack]>, xml: Option<&chilpa_core::sacd_xml::XmlMetadata>) -> Option<Snapshot> {
    let tags = inside?.iter().find(|t| t.path == track.external_id)?.info.tags.clone();
    let mut snapshot = Snapshot {
        title: tags.title,
        artist_credit: tags.artists,
        album: tags.album,
        album_artist: tags.album_artist,
        date: tags.date,
        genres: tags.genres,
        track_number: tags.track_number.map(u32::from),
        disc_number: tags.disc_number.map(u32::from),
        disc_subtitle: tags.disc_subtitle,
        work: tags.work,
        musicbrainz_recording_id: tags.musicbrainz_recording_id,
        ..Snapshot::default()
    };
    if let Some((_, number)) = chilpa_core::sacd_tracks::parse(Path::new(&track.external_id)) {
        if let Some(xml) = xml { xml.overlay_snapshot(number, &mut snapshot); }
    }
    Some(snapshot)
}

fn open(session: u64, tracks: Vec<EditTrack>, hosted: Vec<HomeState>, reach: Option<Reach>) -> Done {
    // What the record's server says of its tracks stands in for what their
    // files would say.
    let (mut from_server, server) = server::read(reach.as_ref(), &tracks);
    let mut reads = Vec::with_capacity(tracks.len());
    let mut homes: Vec<HomeState> = Vec::new();
    let mut files: Vec<PathBuf> = Vec::new();
    let mut containers: HashMap<String, (Option<Vec<ContainedTrack>>, Option<chilpa_core::sacd_xml::XmlMetadata>)> = HashMap::new();
    for (at, track) in tracks.iter().enumerate() {
        let read = match &track.container {
            // Nothing of a track on a server is on this machine: what the
            // server says of it stands in for what a file would say, and
            // what the library keeps when the server could not be asked.
            _ if track.hosted.is_some() => from_server[at].take().unwrap_or_default(),
            Some(container) => {
                let (inside, xml) = containers.entry(container.clone()).or_insert_with(|| {
                    let inside = chilpa_core::track_containers::track_containers().tracks(Path::new(container));
                    let expected: Vec<_> = inside.as_ref().into_iter().flatten()
                        .filter_map(|track| chilpa_core::sacd_tracks::parse(Path::new(&track.path)).map(|(_, number)| number))
                        .collect();
                    let xml = chilpa_core::sacd_xml::read_for(Path::new(container), &expected);
                    (inside, xml)
                });
                match held(track, inside.as_deref(), xml.as_ref()) {
                    Some(said) => Read { said, known: true, placed: Vec::new() },
                    None => Read::default(),
                }
            }
            None => {
                let path = Path::new(&track.external_id);
                files.push(path.to_path_buf());
                match snapshot(path) {
                    Ok(said) => Read { said, known: true, placed: placed(path).unwrap_or_default() },
                    Err(_) => Read::default(),
                }
            }
        };
        reads.push(read);

        let home = track.home();
        if !homes.iter().any(|h| h.home == home) {
            let state = match hosted.iter().find(|h| h.home == home) {
                Some(state) => state.clone(),
                None if home.is_hosted() => HomeState { home, of: track.external_id.clone(), sidecar: None, unreadable: String::new(), xml: None, shared: false },
                None => {
                    let (sidecar, unreadable) = match load(&home, &track.external_id) {
                        Ok(sidecar) => (sidecar, String::new()),
                        Err(e) => (None, e.to_string()),
                    };
                    let xml = track.container.as_ref().and_then(|container| containers.get(container))
                        .and_then(|(_, xml)| xml.as_ref()).map(|xml| xml.path.clone());
                    HomeState { home, of: track.external_id.clone(), sidecar, unreadable, xml, shared: false }
                }
            };
            homes.push(state);
        }
    }
    Done::Opened { session, tracks, reads, homes, layers: inspect(&files), server }
}

fn run(job: Job, http: &dyn Http, credential: &discogs::CredentialProvider,account_epoch:u64, finished: &Sender<Done>) {
    let discogs_session = discogs::Session::new(http,credential.as_ref(),chilpa_core::network::current().proxy && !chilpa_core::network::current().offline);
    let done = match job {
        Job::Open { session, tracks, hosted, reach } => open(session, tracks, hosted, reach),
        Job::Search { session, turn, provider, title, artist, catalog_number } => {
            let hits = match provider {
                Provider::MusicBrainz => musicbrainz::search(&Net::musicbrainz(http), &title, &artist, &catalog_number),
                Provider::Discogs => discogs::search(&discogs_session, &artist, &title, &catalog_number),
            };
            Done::Found { session, turn, account_epoch, hits }
        }
        Job::Load { session, turn, provider, id, stop } => {
            let stopped = || stop.load(Ordering::Acquire);
            let release = match provider {
                Provider::MusicBrainz => {
                    let (net, mut works) = (Net::musicbrainz(http), chilpa_meta::work_graph::GraphCache::default());
                    musicbrainz::release_with_works(&net, &id, &mut works, &mut chilpa_meta::work_graph::Budget::per_release(&stopped)).map(|mut release| {
                        chilpa_meta::names::spell(&net, &mut release, &works.heard, &super::beets::wanted_names(), &stopped);
                        release
                    })
                }
                Provider::Discogs => discogs::release(&discogs_session, &id),
            };
            Done::Loaded { session, turn, account_epoch, release }
        }
        Job::Beets { session, turn, task } => Done::Beets { session, turn, slot:task.run(http) },
        Job::ArtworkSearch { session, turn, provider, title, artist, catalog_number } => {
            Done::Candidates { session, turn, account_epoch, candidates: artwork::find(http, session, turn, provider, &title, &artist, &catalog_number,credential) }
        }
        Job::ArtworkFetch { session, turn, provider, url } => Done::Cover { session, turn, cover: artwork::fetch(http, session, provider, &url) },
        Job::ArtworkFile { session, turn, path } => Done::Cover { session, turn, cover: artwork::from_file(session, &path) },
        Job::Save { session, plan } => save::run(session, plan, finished),
        Job::SaveServer { session, plan, reach } => server::run(session, plan, reach),
        Job::Settle { session, library, ids, homes } => super::settle::run(session, &library, &ids, &homes),
        Job::Drop { session, plan } => super::drop::run(session, plan),
    };
    let _ = finished.send(done);
}
