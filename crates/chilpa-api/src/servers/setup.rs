//! Adding a server, one step at a time (ADR-017).
//!
//! Every step that goes to the network runs on a thread of its own and is
//! picked up by `poll`, which the window calls four times a second. The
//! window reads `ServerSetup` and shows the step it is at; nothing here
//! blocks it.
//!
//! The steps:
//!
//! - **OpenSubsonic, Jellyfin:** the address, then signing in (a password,
//!   an API key, or Jellyfin's Quick Connect), then which libraries.
//! - **Plex:** a PIN confirmed at plex.tv/link, then which server when the
//!   account reaches more than one, then which music sections.
//! - **DLNA / UPnP:** the media servers a search of the network finds, or
//!   the address of a description, then the containers that hold the music,
//!   opened one level at a time and chosen by the person: no guess at which
//!   of a server's views is the music. Nothing to sign in to.
//!
//! `begin("search")` searches the network again without starting over, so
//! a server being edited can be found at its new address.

use super::net::{client, Network};
use chilpa_servers::{dlna, jellyfin, plex, subsonic, Credential, Details, Failure, Kind, Library, Probe};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

/// What the window shows of the setup.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerSetup {
    /// `idle`, `address`, `signin`, `password`, `code`, `servers`,
    /// `libraries`, `done`.
    pub step: String,
    /// The provider being added: `subsonic`, `jellyfin`, `plex`, `dlna`.
    pub kind: String,
    pub address: String,
    pub label: String,
    pub offline_folder: String,
    pub editing: bool,
    pub selected_libraries: Vec<String>,
    /// What the server said it is.
    pub product: String,
    /// OpenSubsonic: an API key may be tried instead of a password
    /// (`Probe::api_key`). An OpenSubsonic server that lists its extensions
    /// only after signing in is offered it, and the sign-in says whether it
    /// took it.
    pub api_key: bool,
    /// Jellyfin: Quick Connect is on.
    pub quick_connect: bool,
    /// The code to type elsewhere: Jellyfin's Quick Connect, Plex's PIN.
    pub code: String,
    /// Where to type it: plex.tv/link. Empty for Jellyfin, whose code is
    /// typed in a Jellyfin already signed in.
    pub link: String,
    /// The servers or the libraries to choose from: (id, name, detail).
    /// DLNA: the media servers found (the address of each description, its
    /// name, what it is), then the containers in the one open.
    pub choices: Vec<(String, String, String)>,
    /// DLNA: the way down to the container open, (id, title), the top first
    /// with no title.
    pub crumbs: Vec<(String, String)>,
    /// DLNA: the containers chosen before, when editing, each with the way
    /// down to it: (id, "Music › Library › By Folder").
    pub folders: Vec<(String, String)>,
    /// DLNA: the network is being searched for media servers.
    pub searching: bool,
    /// DLNA: the containers shown look like several views of one library
    /// (By Folder, By Album...), each listing the same songs.
    pub views: bool,
    /// DLNA: containers seen to hold such views, as a library's section
    /// does. Choosing one reads every view.
    pub view_roots: Vec<String>,
    /// DLNA: containers seen to hold no music, with why in the window's
    /// words. They cannot be chosen, and a walk does not go into them.
    pub no_music: Vec<(String, String)>,
    /// DLNA: the server's own settings a container of the level offers
    /// (`dlna::settings`), as the server words them.
    pub settings: Vec<dlna::Setting>,
    /// DLNA: how choosing one of its values went.
    pub setting_said: String,
    /// `password`: the server reads only the password itself, and only the
    /// token went; the user says whether it goes. Kept with a token, the
    /// server no longer takes one.
    pub token_kept: bool,
    /// `password`: this network is one the password went on before.
    pub network_known: bool,
    /// `password`: why this network cannot be told, when it cannot.
    pub network_unknown: String,
    pub busy: bool,
    pub error: String,
}

/// What a finished setup hands to the library.
#[derive(Clone, Debug)]
pub(crate) struct Ready {
    pub(crate) kind: Kind,
    pub(crate) instance: String,
    pub(crate) label: String,
    pub(crate) offline_folder: String,
    pub(crate) address: String,
    pub(crate) account: String,
    pub(crate) identity: String,
    pub(crate) product: String,
    pub(crate) libraries: Vec<String>,
    pub(crate) details: Details,
    pub(crate) key: Credential,
}

enum Outcome {
    Probed(Result<Probe, Failure>),
    Signed(Result<Signed, Failure>),
    /// OpenSubsonic: the server reads only the password itself, and the
    /// user is asked; with the network this computer reaches it on over
    /// plain http, or why it cannot be told.
    TakesThePasswordItself(Option<Result<String, Failure>>),
    /// The network this computer is on now, the only one kept.
    Forgot(Result<String, Failure>),
    QuickStarted(Result<(String, String), Failure>),
    QuickReady(Result<bool, Failure>),
    Pin(Result<plex::Pin, Failure>),
    PinToken(Result<Option<String>, Failure>),
    PlexServers(Result<Vec<plex::PlexServer>, Failure>),
    Reached(Result<(plex::PlexServer, String), Failure>),
    Libraries(Result<Vec<Library>, Failure>),
    /// DLNA: the media servers a search found.
    Found(Result<Vec<dlna::Found>, Failure>),
    /// DLNA: what an address describes.
    Described(Result<dlna::Found, Failure>),
    /// DLNA: the containers in one, with the way down to it, what each
    /// holds (`dlna::look_into`), and the settings one of them offers.
    Opened(Vec<(String, String)>, Result<Vec<Library>, Failure>, Vec<dlna::Inside>, Vec<dlna::Setting>),
    /// DLNA: what the containers chosen before hold, when editing.
    Inspected(Vec<dlna::Inside>),
    /// DLNA: a value of one of the server's settings was chosen, or not.
    Chosen(Result<(), Failure>),
}

struct Signed {
    key: Credential,
    account: String,
    identity: String,
    product: String,
    details: Details,
}

#[derive(Default)]
pub(crate) struct Setup {
    pub(crate) view: ServerSetup,
    pub(crate) edit_id: Option<i64>,
    kind: Option<Kind>,
    instance: String,
    label: String,
    probe: Probe,
    signed: Option<Signed>,
    /// When editing, the account saved with the server. It outlives a new
    /// sign-in, which drops `signed` (`user_for`).
    edited_account: String,
    /// The address the sign-in in `signed` was made at: one that sends the
    /// password itself goes to no other (`moved_itself`).
    signed_at: String,
    /// When editing, what was kept of the server: a new sign-in keeps the
    /// networks it knew and the switch (`Details::password_networks`).
    edited: Details,
    /// When editing, the server was kept with a token: an answer that it
    /// reads none never moves it to the password itself on its own
    /// (`subsonic::Itself::Never`).
    token_kept: bool,
    /// At the `password` step: the network this computer reaches the
    /// server on, or why it cannot be told; `None` over https.
    here: Option<Result<String, String>>,
    /// The address and user a sign-in let the password itself go to: held
    /// as the sign-in said until it is kept, and let go of when the setup
    /// ends without keeping it (`let_go`), its thread done or not.
    sent: Option<(String, String, subsonic::Attempt)>,
    quick_secret: String,
    pin: u64,
    account_token: String,
    plex: Vec<plex::PlexServer>,
    task: Option<(u64, Receiver<Outcome>)>,
    generation: u64,
    /// When to ask again whether the code was accepted.
    again: Option<Instant>,
    /// DLNA: every container offered so far, and the ones already chosen
    /// when editing, each with the way down to it: only these can be chosen.
    known: HashMap<String, String>,
}

/// How often a code is checked while the user types it elsewhere.
const CHECK_EVERY: Duration = Duration::from_secs(2);

/// DLNA: how deep the containers are opened, and how many the setup keeps
/// in mind.
const CRUMBS: usize = 32;
const KNOWN: usize = 5_000;

impl Setup {
    pub(crate) fn offline_default(&self, root: &std::path::Path) -> Option<std::path::PathBuf> {
        let signed = self.signed.as_ref()?;
        let product = if signed.product.is_empty() { &self.view.product } else { &signed.product };
        super::offline::destination(self.kind?,product,&self.instance,&signed.account,"",root).ok()
    }

    fn run(&mut self, work: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = channel();
        let _ = std::thread::Builder::new().name("chilpa-server-setup".into()).spawn(move || {
            let _ = tx.send(work());
        });
        self.task = Some((self.generation, rx));
        self.view.busy = true;
        self.view.error.clear();
    }

    fn fail(&mut self, failure: Failure) {
        self.view.busy = false;
        self.view.error = failure.to_string();
    }

    /// Starts adding a server of that kind.
    pub(crate) fn begin(&mut self, provider: &str) {
        if provider == "search" {
            return self.search();
        }
        if provider == "forget" {
            return self.forget_networks();
        }
        if let Some(value) = provider.strip_prefix("choose/") {
            return self.choose(value);
        }
        let Some(kind) = Kind::from_provider(provider) else { return };
        self.let_go();
        self.generation += 1;
        *self = Setup { generation: self.generation, ..Setup::default() };
        self.kind = Some(kind);
        self.instance = super::keys::mint();
        self.view.kind = provider.to_string();
        match kind {
            Kind::Plex => {
                self.view.step = "code".into();
                self.view.link = plex::LINK.into();
                let who = client(&self.instance);
                self.run(move || Outcome::Pin(plex::pin_start(&Network, &who)));
            }
            Kind::Dlna => {
                self.view.step = "address".into();
                self.search();
            }
            _ => self.view.step = "address".into(),
        }
    }

    /// DLNA: searches the network for media servers, at the address step.
    /// What it finds replaces the list; nothing else of the setup changes.
    fn search(&mut self) {
        if self.kind != Some(Kind::Dlna) || self.view.busy || self.view.step != "address" {
            return;
        }
        self.run(|| Outcome::Found(super::lan::media_servers()));
        self.view.searching = true;
    }

    /// I reuse the original source and sealed credential while I change its
    /// connection. I replace nothing in the library until Finish succeeds.
    pub(crate) fn begin_edit(&mut self, stored: &chilpa_library::StoredServer, key: Credential) {
        let Some(kind) = Kind::from_provider(&stored.provider) else { return };
        self.cancel();
        self.kind = Some(kind);
        self.edit_id = Some(stored.source_id);
        self.instance = stored.instance.clone();
        self.edited_account = stored.account.clone();
        self.signed_at = stored.address.clone();
        self.label = stored.label.clone();
        self.view.offline_folder = stored.offline_folder.clone();
        self.edited = serde_json::from_str(&stored.details).unwrap_or_default();
        self.token_kept = matches!(key, Credential::Password { legacy: false, .. });
        self.signed = Some(Signed {
            key,
            account: stored.account.clone(),
            identity: stored.identity.clone(),
            product: stored.product.clone(),
            details: self.edited.clone(),
        });
        self.view = ServerSetup {
            step: "address".into(), kind: stored.provider.clone(), address: stored.address.clone(),
            label: stored.label.clone(), product: stored.product.clone(), editing: true,
            selected_libraries: serde_json::from_str(&stored.libraries).unwrap_or_default(),
            ..ServerSetup::default()
        };
        // The containers chosen before stay choosable, wherever they are,
        // and keep the name they were chosen by.
        let named: HashMap<String, String> = self.signed.as_ref().map(|s| s.details.folders.iter().map(|f| (f.id.clone(), f.name.clone())).collect()).unwrap_or_default();
        self.view.folders = self.view.selected_libraries.iter().map(|id| (id.clone(), named.get(id).cloned().unwrap_or_default())).collect();
        self.known = self.view.folders.iter().cloned().collect();
        // What the folders chosen before hold is looked into on the side,
        // so one that holds no music is said; the window does not wait.
        if kind == Kind::Dlna && !self.view.folders.is_empty() {
            if let Some(signed) = self.signed.as_ref() {
                let server = dlna::server(&stored.address, client(&self.instance), Vec::new(), signed.details.clone());
                let chosen: Vec<(Library, String)> = self.view.folders.iter().map(|(id, name)| (Library { id: id.clone(), name: name.clone() }, String::new())).collect();
                self.run(move || Outcome::Inspected(dlna::look_into(&Network, &server, &chosen)));
                self.view.busy = false;
            }
        }
    }

    pub(crate) fn reauthenticate(&mut self) {
        let Some(kind) = self.kind.filter(|kind| kind.signs_in()) else { return };
        self.signed = None;
        self.view.error.clear();
        if kind == Kind::Plex {
            self.view.step = "code".into();
            self.view.link = plex::LINK.into();
            let who = client(&self.instance);
            self.run(move || Outcome::Pin(plex::pin_start(&Network, &who)));
        }
    }

    pub(crate) fn label(&mut self, label: &str) {
        self.label = label.trim().to_string();
    }

    /// "Send the password only on this network", for a server that takes
    /// the password itself over plain http, the only one it matters for:
    /// whether it is on, and how many networks the password may go on.
    pub(crate) fn password_networks(&self) -> Option<(bool, usize)> {
        let plain = self.view.address.starts_with("http://");
        if self.view.step == "password" {
            return plain.then(|| (!self.edited.password_any_network, self.edited.password_networks.len()));
        }
        let signed = self.signed.as_ref()?;
        let itself = matches!(signed.key, Credential::Password { legacy: true, .. }) && plain;
        itself.then(|| (!signed.details.password_any_network, signed.details.password_networks.len()))
    }

    /// The switch, as the user left it: a sign-in after it keeps it too.
    pub(crate) fn only_this_network(&mut self, on: bool) {
        self.edited.password_any_network = !on;
        if let Some(signed) = self.signed.as_mut() {
            signed.details.password_any_network = !on;
        }
    }

    /// Keeps, of the networks the password itself may go on, only the one
    /// this computer is on now.
    fn forget_networks(&mut self) {
        if self.view.busy || self.password_networks().is_none() {
            return;
        }
        let address = self.view.address.clone();
        self.run(move || Outcome::Forgot(subsonic::network_here(&address)));
    }

    /// A sign-in that sends the password itself, made at another address
    /// than the one the setup is at now: it is never taken there.
    fn moved_itself(&self) -> bool {
        self.signed.as_ref().is_some_and(|signed| matches!(signed.key, Credential::Password { legacy: true, .. }))
            && origin(&self.view.address) != origin(&self.signed_at)
    }

    pub(crate) fn cancel(&mut self) {
        self.let_go();
        self.generation += 1;
        *self = Setup { generation: self.generation, ..Setup::default() };
        self.view.step = "idle".into();
    }

    /// The setup ends: a sign-in that let the password itself go, and was
    /// not kept, no longer holds its server as it said. Once kept, the
    /// library's settings hold it (`subsonic::settings_changed`), and this
    /// changes nothing.
    fn let_go(&mut self) {
        if let Some((address, user, attempt)) = self.sent.take() {
            subsonic::sign_in_dropped(&address, &user, &attempt);
        }
    }

    /// The address was typed: see what answers there.
    pub(crate) fn address(&mut self, text: &str) {
        let Some(kind) = self.kind else { return };
        // A search of the network gives way to an address typed or chosen.
        if self.view.busy && !self.view.searching {
            return;
        }
        self.view.searching = false;
        let address = match chilpa_servers::normalize(text) {
            Ok(a) => a,
            Err(f) => return self.fail(f),
        };
        self.view.address = address.clone();
        // Another address is signed in to again, however its probe goes.
        if self.moved_itself() {
            self.signed = None;
            self.view.step = "address".into();
        }
        if kind == Kind::Plex {
            self.libraries();
            return;
        }
        if kind == Kind::Dlna {
            // The names its host resolves to are its own too (`Details::hosts`).
            self.run(move || {
                Outcome::Described(dlna::probe(&Network, &address).map(|mut found| {
                    found.hosts.extend(super::lan::other_names(&found.location));
                    found
                }))
            });
            return;
        }
        self.run(move || {
            Outcome::Probed(match kind {
                Kind::Subsonic => subsonic::probe(&Network, &address),
                _ => jellyfin::probe(&Network, &address),
            })
        });
    }

    /// The user a sign-in names. An API key with no user typed, on a server
    /// being edited, is the saved account's: a server that cannot say whose
    /// the key is keeps the account it was added with.
    fn user_for(&self, typed: &str, as_key: bool) -> String {
        if as_key && typed.trim().is_empty() { self.edited_account.clone() } else { typed.to_string() }
    }

    /// Signs in with a password, or with an API key when `as_key`. A
    /// server that reads only the password itself is asked about first
    /// (`password` step).
    pub(crate) fn sign_in(&mut self, user: &str, secret: &str, as_key: bool) {
        let itself = if self.token_kept { subsonic::Itself::Never } else { subsonic::Itself::Ask };
        self.signing_in(user, secret, as_key, itself);
    }

    /// The user said the password itself may go, at the `password` step:
    /// held to the networks it went on before and this one, or with the
    /// switch off, on any network inside the LAN. `kept` are the servers
    /// the library keeps.
    pub(crate) fn send_password(&mut self, user: &str, secret: &str, only_here: bool, kept: &[chilpa_library::StoredServer]) {
        let plain = self.view.address.starts_with("http://");
        if self.view.step != "password" || self.view.busy {
            return;
        }
        // Kept with a token, it refuses the token now: that can be another
        // machine posing as it. The password itself goes to it only from a
        // network it was signed in from, read again as it goes, whatever
        // the switch says; anywhere else, only a new setup of the server
        // sends it.
        let posing = self.token_kept && plain;
        if posing && !self.view.network_known {
            return;
        }
        self.edited.password_any_network = !only_here;
        let mut held = self.edited.clone();
        if only_here && plain && !posing {
            let Some(Ok(here)) = self.here.clone() else { return };
            held.remember_network(&here);
        }
        let (address, user_sent) = (self.view.address.clone(), user.trim().to_string());
        if self.sent.as_ref().is_some_and(|(before, who, _)| (before, who) != (&address, &user_sent)) {
            self.let_go();
        }
        // A server kept at this address and user, edited or not: a sign-in
        // that is not kept leaves it held as it is kept.
        let kept = kept
            .iter()
            .find(|stored| Kind::from_provider(&stored.provider) == Some(Kind::Subsonic) && stored.address.eq_ignore_ascii_case(&address) && stored.account == user_sent)
            .map(|stored| serde_json::from_str::<Details>(&stored.details).unwrap_or_default());
        let attempt = match &self.sent {
            Some((_, _, attempt)) => attempt.clone(),
            None => subsonic::Attempt::new(kept.as_ref()),
        };
        self.sent = Some((address, user_sent, attempt.clone()));
        self.signing_in(user, secret, false, subsonic::Itself::Send { networks: held.password_networks, any: !only_here && !posing, attempt });
    }

    fn signing_in(&mut self, user: &str, secret: &str, as_key: bool, itself: subsonic::Itself) {
        let (Some(kind), false) = (self.kind, self.view.busy) else { return };
        let (address, user, secret, who) = (self.view.address.clone(), self.user_for(user, as_key), secret.to_string(), client(&self.instance));
        // The version the probe of this address read: a server older than
        // Chilpa's is asked in its own from the first request.
        let version = self.probe.protocol_version.clone();
        let plain = address.starts_with("http://");
        self.run(move || match kind {
            Kind::Subsonic => match subsonic::sign_in(&Network, &address, &version, &user, &secret, as_key, itself) {
                Ok(subsonic::SignIn::Signed(s)) => Outcome::Signed(Ok(Signed {
                    key: s.key,
                    account: s.account,
                    identity: s.identity,
                    product: s.product,
                    details: Details {
                        extensions: s.extensions,
                        extension_versions: s.extension_versions,
                        extension_status: s.extension_status,
                        protocol_version: s.protocol_version,
                        password_networks: s.network.into_iter().collect(),
                        ..Details::default()
                    },
                })),
                Ok(subsonic::SignIn::TakesThePasswordItself) => Outcome::TakesThePasswordItself(plain.then(|| subsonic::network_here(&address))),
                Err(f) => Outcome::Signed(Err(f)),
            },
            _ => Outcome::Signed(jellyfin::sign_in(&Network, &address, &who, &user, &secret).map(|s| Signed {
                key: s.key,
                account: s.account,
                identity: String::new(),
                product: String::new(),
                details: Details { user_id: s.user_id, ..Details::default() },
            })),
        });
    }

    /// Jellyfin: signs in with a code typed in a Jellyfin already signed in.
    pub(crate) fn quick_connect(&mut self) {
        if self.kind != Some(Kind::Jellyfin) || self.view.busy {
            return;
        }
        let (address, who) = (self.view.address.clone(), client(&self.instance));
        self.run(move || Outcome::QuickStarted(jellyfin::quick_connect_start(&Network, &address, &who)));
    }

    /// Plex: an account's token obtained some other way than this PIN, as
    /// if the PIN had given it. For the lab tests, which cannot confirm a
    /// PIN at plex.tv.
    pub(crate) fn plex_account(&mut self, token: &str) {
        if self.kind != Some(Kind::Plex) {
            return;
        }
        self.generation += 1;
        self.task = None;
        self.again = None;
        self.take(Outcome::PinToken(Ok(Some(token.to_string()))));
    }

    /// Plex: the server chosen among those the account reaches. DLNA: a
    /// media server found on the network, by the address of its
    /// description; then, among its containers, the one to open.
    pub(crate) fn pick_server(&mut self, identity: &str) {
        if self.kind == Some(Kind::Dlna) {
            if self.view.step == "libraries" {
                self.open(identity);
            } else if self.view.choices.iter().any(|(id, _, _)| id == identity) {
                self.address(identity);
            }
            return;
        }
        let Some(chosen) = self.plex.iter().find(|s| s.identity == identity).cloned() else { return };
        let who = client(&self.instance);
        self.run(move || {
            Outcome::Reached(plex::reach(&Network, &who, &chosen.identity, &chosen.connections).map(|address| (chosen, address)))
        });
    }

    /// Which libraries come in. Returns what the library needs to add the
    /// server; the setup is done.
    pub(crate) fn finish(&mut self, chosen: &[String]) -> Option<Ready> {
        let kind = self.kind?;
        // Never kept for another address than the one it was signed in at.
        if self.moved_itself() {
            self.signed = None;
            self.view.step = "signin".into();
            return None;
        }
        let signed = self.signed.as_ref()?;
        if self.view.step != "libraries" {
            return None;
        }
        let all: Vec<String> = self.view.choices.iter().map(|(id, _, _)| id.clone()).collect();
        let chosen: Vec<String> = if kind == Kind::Dlna {
            // Chosen at any level, in the order they were chosen.
            let mut kept: Vec<String> = Vec::new();
            let no_music = |id: &str| self.view.no_music.iter().any(|(n, _)| n == id);
            for id in chosen.iter().filter(|id| self.known.contains_key(*id) && !no_music(id.as_str())) {
                if !kept.contains(id) {
                    kept.push(id.clone());
                }
            }
            kept
        } else {
            all.iter().filter(|id| chosen.contains(id)).cloned().collect()
        };
        // None chosen is not "all": the list below keeps "all" as empty.
        if chosen.is_empty() {
            self.view.error = if kind == Kind::Dlna {
                chilpa_i18n::t("choose at least one folder that holds your music")
            } else {
                chilpa_i18n::t("choose at least one library")
            };
            return None;
        }
        // A media server's folders keep the way down to each, to be named
        // again when the server is edited.
        let mut details = signed.details.clone();
        if kind == Kind::Dlna {
            details.folders = chosen.iter().map(|id| Library { id: id.clone(), name: self.known.get(id).cloned().unwrap_or_default() }).collect();
        }
        // All of them chosen is kept as "all": a library added later on the
        // server comes in by itself. A media server's containers are kept as
        // they were chosen: all of the ones at one level are not the server.
        let libraries = if kind != Kind::Dlna && chosen.len() == all.len() { Vec::new() } else { chosen };
        Some(Ready {
            kind,
            instance: self.instance.clone(),
            label: if self.label.is_empty() { host_of(&self.view.address) } else { self.label.clone() },
            offline_folder: self.view.offline_folder.clone(),
            address: self.view.address.clone(),
            account: signed.account.clone(),
            identity: if signed.identity.is_empty() { self.probe.identity.clone() } else { signed.identity.clone() },
            product: if signed.product.is_empty() { self.view.product.clone() } else { signed.product.clone() },
            libraries,
            details,
            key: signed.key.clone(),
        })
    }

    /// The server is being written into the library: the window waits, and
    /// `done` or `failed` says how it went.
    pub(crate) fn writing(&mut self) {
        self.view.busy = true;
        self.view.error.clear();
    }

    /// Whether this setup is the one waiting for that server to be written,
    /// and not one closed or started again since.
    pub(crate) fn is_writing(&self, instance: &str) -> bool {
        self.view.busy && self.view.step == "libraries" && self.instance == instance
    }

    pub(crate) fn done(&mut self, name: &str) {
        self.view = ServerSetup { step: "done".into(), kind: self.view.kind.clone(), product: name.to_string(), ..ServerSetup::default() };
    }

    pub(crate) fn failed(&mut self, why: String) {
        self.view.busy = false;
        self.view.error = why;
    }

    /// Picks up what a step brought back. Returns whether the view changed.
    pub(crate) fn poll(&mut self) -> bool {
        if let Some(at) = self.again {
            if Instant::now() >= at && self.task.is_none() {
                self.again = None;
                self.check_code();
            }
        }
        let Some((generation, rx)) = self.task.as_ref() else { return false };
        let outcome = match rx.try_recv() {
            Ok(outcome) => outcome,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.task = None;
                self.view.busy = false;
                return true;
            }
        };
        let stale = *generation != self.generation;
        self.task = None;
        if stale {
            return false;
        }
        self.view.busy = false;
        self.take(outcome);
        true
    }

    fn check_code(&mut self) {
        match self.kind {
            Some(Kind::Plex) => {
                let (pin, who) = (self.pin, client(&self.instance));
                self.run(move || Outcome::PinToken(plex::pin_token(&Network, &who, pin)));
            }
            Some(Kind::Jellyfin) => {
                let (address, secret) = (self.view.address.clone(), self.quick_secret.clone());
                self.run(move || Outcome::QuickReady(jellyfin::quick_connect_ready(&Network, &address, &secret)));
            }
            _ => {}
        }
        // Waiting for the person is not the window being busy.
        self.view.busy = false;
    }

    fn libraries(&mut self) {
        let (Some(kind), Some(signed)) = (self.kind, self.signed.as_ref()) else { return };
        let details = signed.details.clone();
        let server = chilpa_servers::Server { kind, address: self.view.address.clone(), client: client(&self.instance), libraries: Vec::new(), details };
        let key = signed.key.clone();
        // A media server's top is a level like any other: what each of its
        // containers holds is looked into too.
        if kind == Kind::Dlna {
            let crumbs = vec![(dlna::ROOT.to_string(), String::new())];
            self.run(move || opened(&server, dlna::ROOT, crumbs));
            return;
        }
        self.run(move || Outcome::Libraries(chilpa_servers::libraries(&Network, &server, &key)));
    }

    /// DLNA: the way down to a container, when it is one above the one open
    /// or one in it.
    fn crumbs_to(&self, id: &str) -> Option<Vec<(String, String)>> {
        let crumbs = &self.view.crumbs;
        if let Some(at) = crumbs.iter().position(|(crumb, _)| crumb == id) {
            return Some(crumbs[..=at].to_vec());
        }
        let (_, title, _) = self.view.choices.iter().find(|(choice, _, _)| choice == id)?;
        let mut crumbs = crumbs.clone();
        crumbs.push((id.to_string(), title.clone()));
        (crumbs.len() <= CRUMBS).then_some(crumbs)
    }

    /// DLNA: shows the containers in that one.
    fn open(&mut self, id: &str) {
        let (Some(signed), false) = (self.signed.as_ref(), self.view.busy) else { return };
        let Some(crumbs) = self.crumbs_to(id) else { return };
        let server = dlna::server(&self.view.address, client(&self.instance), Vec::new(), signed.details.clone());
        let id = id.to_string();
        self.run(move || opened(&server, &id, crumbs));
    }

    /// DLNA: what the window shows of the container open. Each container
    /// offered is kept with the way down to it, the name it is shown by
    /// once chosen.
    fn show_containers(&mut self, crumbs: Vec<(String, String)>, found: Vec<Library>, inside: Vec<dlna::Inside>, settings: Vec<dlna::Setting>) {
        // Said under the choice: views repeat the same songs (the window
        // advises one; the choice stays the person's).
        self.view.views = dlna::are_views(&found);
        self.take_inside(&inside);
        self.view.settings = settings;
        let way = crumbs.iter().map(|(_, title)| title.as_str()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" › ");
        for library in &found {
            if self.known.len() < KNOWN || self.known.contains_key(&library.id) {
                let name = if way.is_empty() { library.name.clone() } else { format!("{way} › {}", library.name) };
                self.known.insert(library.id.clone(), name);
            }
        }
        // One that holds no music says why where its detail goes.
        let why = |id: &str| self.view.no_music.iter().find(|(n, _)| n == id).map(|(_, why)| why.clone()).unwrap_or_default();
        self.view.choices = found.into_iter().map(|l| { let said = why(&l.id); (l.id, l.name, said) }).collect();
        self.view.crumbs = crumbs;
        self.view.step = "libraries".into();
    }

    /// DLNA: what containers hold, as `look_into` says: views of a library,
    /// and no music.
    fn take_inside(&mut self, inside: &[dlna::Inside]) {
        for container in inside {
            if container.views && self.view.view_roots.len() < KNOWN && !self.view.view_roots.contains(&container.id) {
                self.view.view_roots.push(container.id.clone());
            }
            if let Some(why) = no_music_said(container.holds) {
                if self.view.no_music.len() < KNOWN && !self.view.no_music.iter().any(|(id, _)| id == &container.id) {
                    self.view.no_music.push((container.id.clone(), why));
                }
            }
        }
    }

    /// DLNA: chooses a value of one of the server's settings, one the setup
    /// read from it and the window shows. Once, when the person asks.
    fn choose(&mut self, value: &str) {
        let offered = self.view.settings.iter().any(|s| s.values.iter().any(|(id, _)| id == value));
        let (true, false, Some(signed)) = (offered, self.view.busy, self.signed.as_ref()) else { return };
        let server = dlna::server(&self.view.address, client(&self.instance), Vec::new(), signed.details.clone());
        let value = value.to_string();
        self.view.setting_said.clear();
        self.run(move || Outcome::Chosen(dlna::choose(&Network, &server, &value)));
    }

    fn take(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Probed(Ok(probe)) => {
                if self.edit_id.is_some() && self.signed.as_ref().is_some_and(|signed| {
                    !signed.identity.is_empty() && !probe.identity.is_empty() && signed.identity != probe.identity
                }) {
                    return self.fail(Failure::Unexpected(chilpa_i18n::t("This address belongs to a different server.")));
                }
                self.view.product = probe.product.clone();
                self.view.api_key = probe.api_key;
                self.view.quick_connect = probe.quick_connect;
                if self.edit_id.is_none() || self.label.is_empty() { self.label = probe.name.clone(); }
                self.view.label = self.label.clone();
                // An edit that keeps its sign-in still speaks to the server
                // in the version this address says it has.
                if let (Some(_), Some(signed)) = (self.edit_id, self.signed.as_mut()) {
                    if !probe.protocol_version.is_empty() { signed.details.protocol_version = probe.protocol_version.clone(); }
                }
                // A sign-in that sends the password itself never goes to an
                // address anyone on the way can read: a new one is asked for.
                // Nor to another address than the one it was made at.
                let itself = self.signed.as_ref().is_some_and(|signed| matches!(signed.key, Credential::Password { legacy: true, .. }));
                let exposed = itself && chilpa_servers::plain_and_outside(&self.view.address);
                if exposed || self.moved_itself() { self.signed = None; }
                self.probe = probe;
                if self.edit_id.is_some() && self.signed.is_some() { self.libraries(); }
                else {
                    self.view.step = "signin".into();
                    if exposed { self.view.error = subsonic::password_held_back().to_string(); }
                }
            }
            Outcome::Signed(Ok(mut signed)) => {
                if !signed.product.is_empty() {
                    self.view.product = signed.product.clone();
                }
                // Signing in again from another network adds it to those
                // the server knew, and the switch stays as it was.
                if matches!(signed.key, Credential::Password { legacy: true, .. }) {
                    let taken = std::mem::replace(&mut signed.details.password_networks, self.edited.password_networks.clone());
                    taken.iter().for_each(|mark| signed.details.remember_network(mark));
                    signed.details.password_any_network = self.edited.password_any_network;
                }
                self.signed = Some(signed);
                self.signed_at = self.view.address.clone();
                self.libraries();
            }
            Outcome::TakesThePasswordItself(here) => {
                self.here = here.map(|here| here.map_err(|f| f.to_string()));
                self.view.step = "password".into();
                self.view.token_kept = self.token_kept;
                self.view.network_known = matches!(&self.here, Some(Ok(here)) if self.edited.password_networks.contains(here));
                self.view.network_unknown = match &self.here {
                    Some(Err(why)) => why.clone(),
                    _ => String::new(),
                };
            }
            Outcome::Forgot(Ok(here)) => {
                self.edited.password_networks.retain(|known| *known == here);
                if let Some(signed) = self.signed.as_mut() {
                    signed.details.password_networks.retain(|known| *known == here);
                }
            }
            Outcome::QuickStarted(Ok((secret, code))) => {
                self.quick_secret = secret;
                self.view.code = code;
                self.view.step = "code".into();
                self.again = Some(Instant::now() + CHECK_EVERY);
            }
            Outcome::QuickReady(Ok(false)) | Outcome::PinToken(Ok(None)) => self.again = Some(Instant::now() + CHECK_EVERY),
            Outcome::QuickReady(Ok(true)) => {
                let (address, secret, who) = (self.view.address.clone(), self.quick_secret.clone(), client(&self.instance));
                self.run(move || {
                    Outcome::Signed(jellyfin::quick_connect_finish(&Network, &address, &who, &secret).map(|s| Signed {
                        key: s.key,
                        account: s.account,
                        identity: String::new(),
                        product: String::new(),
                        details: Details { user_id: s.user_id, ..Details::default() },
                    }))
                });
            }
            Outcome::Pin(Ok(pin)) => {
                self.pin = pin.id;
                self.view.code = pin.code;
                self.again = Some(Instant::now() + CHECK_EVERY);
            }
            Outcome::PinToken(Ok(Some(token))) => {
                self.account_token = token.clone();
                let who = client(&self.instance);
                self.run(move || Outcome::PlexServers(plex::servers(&Network, &who, &token)));
            }
            Outcome::PlexServers(Ok(servers)) => {
                if servers.is_empty() {
                    return self.fail(Failure::Unexpected(chilpa_i18n::t("that Plex account reaches no server")));
                }
                self.view.choices = servers
                    .iter()
                    .map(|s| (s.identity.clone(), s.name.clone(), if s.owned { s.product.clone() } else { chilpa_i18n::t("shared with you") }))
                    .collect();
                self.plex = servers;
                if self.plex.len() == 1 {
                    let only = self.plex[0].identity.clone();
                    self.pick_server(&only);
                } else {
                    self.view.step = "servers".into();
                }
            }
            Outcome::Reached(Ok((server, address))) => {
                self.view.address = address;
                self.view.product = server.product.clone();
                self.label = server.name.clone();
                self.view.label = self.label.clone();
                self.probe.identity = server.identity.clone();
                self.signed = Some(Signed {
                    key: Credential::Plex { account: self.account_token.clone(), server: server.token.clone() },
                    account: String::new(),
                    identity: server.identity.clone(),
                    product: server.product.clone(),
                    details: Details { connections: server.connections.clone(), ..Details::default() },
                });
                self.libraries();
            }
            Outcome::Libraries(Ok(found)) => {
                if found.is_empty() {
                    return self.fail(Failure::Unexpected(chilpa_i18n::t("that server has no music library")));
                }
                if self.kind == Some(Kind::Dlna) {
                    return self.show_containers(vec![(dlna::ROOT.to_string(), String::new())], found, Vec::new(), Vec::new());
                }
                self.view.choices = found.into_iter().map(|l| (l.id, l.name, String::new())).collect();
                self.view.step = "libraries".into();
            }
            // A media server has no sign-in to change: it stays the one being
            // edited, and its address is tried again.
            Outcome::Libraries(Err(f)) if self.edit_id.is_some() && self.signed.is_some() && self.kind != Some(Kind::Dlna) => {
                self.signed = None;
                self.view.step = if self.kind == Some(Kind::Plex) { "address" } else { "signin" }.into();
                self.fail(f);
            }
            // None found is said by the window, next to the address field:
            // it is not a failure, the server may not answer a search.
            Outcome::Found(Ok(found)) => {
                self.view.searching = false;
                self.view.choices = found.into_iter().map(|f| (f.location, f.name, f.product)).collect();
            }
            Outcome::Described(Ok(found)) => {
                if self.edit_id.is_some() && self.signed.as_ref().is_some_and(|signed| signed.identity != found.identity) {
                    return self.fail(Failure::Unexpected(chilpa_i18n::t("This address belongs to a different server.")));
                }
                self.view.address = found.location.clone();
                self.view.product = found.product.clone();
                if self.edit_id.is_none() || self.label.is_empty() {
                    self.label = found.name.clone();
                }
                self.view.label = self.label.clone();
                self.probe.identity = found.identity.clone();
                self.signed = Some(Signed {
                    key: Credential::Anonymous,
                    account: String::new(),
                    identity: found.identity.clone(),
                    product: found.product.clone(),
                    details: found.details(),
                });
                self.libraries();
            }
            Outcome::Opened(crumbs, Ok(found), inside, settings) => self.show_containers(crumbs, found, inside, settings),
            Outcome::Inspected(inside) => self.take_inside(&inside),
            Outcome::Chosen(Ok(())) => {
                self.view.setting_said = chilpa_i18n::t("The server took it. It applies to what it sends this computer from now on.");
            }
            Outcome::Chosen(Err(f)) => {
                self.view.setting_said = chilpa_i18n::t_args("The server did not take it: {}", &[&f.to_string()]);
            }
            Outcome::Found(Err(f)) => {
                self.view.searching = false;
                self.fail(f);
            }
            Outcome::Probed(Err(f))
            | Outcome::Signed(Err(f))
            | Outcome::Forgot(Err(f))
            | Outcome::QuickStarted(Err(f))
            | Outcome::QuickReady(Err(f))
            | Outcome::Pin(Err(f))
            | Outcome::PinToken(Err(f))
            | Outcome::PlexServers(Err(f))
            | Outcome::Reached(Err(f))
            | Outcome::Libraries(Err(f))
            | Outcome::Described(Err(f))
            | Outcome::Opened(_, Err(f), _, _) => self.fail(f),
        }
    }
}

/// The host of an address, to name a server that has no name of its own.
/// How many containers of one level have their settings read.
const SETTINGS_READ: usize = 12;

/// DLNA: a level of a media server's containers, on the setup's thread:
/// what each holds, and the settings the ones that hold other things than
/// songs offer, as the server words them.
fn opened(server: &chilpa_servers::Server, id: &str, crumbs: Vec<(String, String)>) -> Outcome {
    match dlna::level(&Network, server, id) {
        Ok(level) => {
            let inside = dlna::look_into(&Network, server, &level);
            let settings = inside
                .iter()
                .zip(&level)
                .filter(|(container, _)| container.holds == dlna::Holds::Others)
                .take(SETTINGS_READ)
                .flat_map(|(container, (library, _))| dlna::settings(&Network, server, &container.id, &library.name))
                .collect();
            Outcome::Opened(crumbs, Ok(level.into_iter().map(|(library, _)| library).collect()), inside, settings)
        }
        Err(f) => Outcome::Opened(crumbs, Err(f), Vec::new(), Vec::new()),
    }
}

/// Why a container cannot be chosen as music, in the window's words.
fn no_music_said(holds: dlna::Holds) -> Option<String> {
    match holds {
        dlna::Holds::Empty => Some(chilpa_i18n::t("No songs in it: it is empty")),
        dlna::Holds::Pictures => Some(chilpa_i18n::t("No songs in it: it holds video or pictures")),
        dlna::Holds::Others => Some(chilpa_i18n::t("No songs in it: it holds other things, such as the server's own settings")),
        dlna::Holds::Music | dlna::Holds::Unknown => None,
    }
}

/// The scheme, host and port of an address, in lower case: where what is
/// sent to it goes.
fn origin(address: &str) -> String {
    let (scheme, rest) = address.split_once("://").unwrap_or(("", address));
    format!("{scheme}://{}", rest.split('/').next().unwrap_or("")).to_ascii_lowercase()
}

fn host_of(address: &str) -> String {
    address.split("://").nth(1).unwrap_or(address).split(['/', ':']).next().unwrap_or(address).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Subsonic server kept at `address` as `account`, with `details`;
    /// each test changes what it needs.
    fn kept_at(address: &str, account: &str, details: &Details) -> chilpa_library::StoredServer {
        chilpa_library::StoredServer {
            source_id: 17, session_revision: 0, offline_folder: String::new(), provider: "subsonic".into(),
            instance: "0123456789abcdef".into(), label: "Lab".into(), reachable: true, enabled: true,
            address: address.into(), account: account.into(), identity: format!("{address}|{account}"), product: "Supysonic".into(),
            libraries: "[]".into(), details: serde_json::to_string(details).unwrap(), added_at: 0, synced_at: None, tracks: 0, albums: 0,
        }
    }

    #[test]
    fn a_server_without_a_name_is_called_by_its_host() {
        assert_eq!(host_of("http://music.lan:4533"), "music.lan");
        assert_eq!(host_of("https://jf.example.org/jellyfin"), "jf.example.org");
    }

    #[test]
    fn a_plex_setup_starts_with_a_pin_and_the_others_with_an_address() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        assert_eq!((setup.view.step.as_str(), setup.view.busy), ("address", false));
        assert_eq!(setup.instance.len(), 16);
        setup.begin("nothing");
        assert_eq!(setup.view.kind, "subsonic", "an unknown kind changes nothing");
        setup.cancel();
        assert_eq!(setup.view.step, "idle");
    }

    #[test]
    fn a_bad_address_is_said_before_anything_goes_out() {
        let mut setup = Setup::default();
        setup.begin("jellyfin");
        setup.address("   ");
        assert!(!setup.view.error.is_empty());
        assert!(!setup.view.busy);
    }

    #[test]
    fn nothing_is_ready_before_the_libraries_are_chosen() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        assert!(setup.finish(&[]).is_none());
    }

    #[test]
    fn no_library_chosen_is_not_all_of_them() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        setup.signed = Some(Signed {
            key: Credential::ApiKey { key: "k".into() },
            account: "lab".into(),
            identity: "id".into(),
            product: "Navidrome".into(),
            details: Details::default(),
        });
        setup.view.step = "libraries".into();
        setup.view.choices = vec![("1".into(), "Music".into(), String::new()), ("2".into(), "Audiobooks".into(), String::new())];
        assert!(setup.finish(&[]).is_none(), "nothing chosen adds nothing");
        assert!(!setup.view.error.is_empty());
        assert!(setup.finish(&["9".into()]).is_none(), "an id it never offered is not a choice");
        assert_eq!(setup.finish(&["2".into()]).unwrap().libraries, vec!["2".to_string()]);
        assert!(setup.finish(&["1".into(), "2".into()]).unwrap().libraries.is_empty(), "all of them is kept as all");
    }

    #[test]
    fn a_media_server_keeps_the_containers_chosen_at_any_level_with_the_way_to_each() {
        let mut setup = Setup { kind: Some(Kind::Dlna), ..Setup::default() };
        setup.signed = Some(Signed {
            key: Credential::Anonymous,
            account: String::new(),
            identity: "uuid:lab".into(),
            product: "Lab".into(),
            details: Details::default(),
        });
        let library = |id: &str, name: &str| Library { id: id.into(), name: name.into() };
        let inside = |id: &str, views: bool, holds: dlna::Holds| dlna::Inside { id: id.into(), views, holds };
        setup.show_containers(
            vec![("0".into(), String::new())],
            vec![library("music", "Music"), library("prefs", "Preferences")],
            vec![inside("music", true, dlna::Holds::Music), inside("prefs", false, dlna::Holds::Others)],
            Vec::new(),
        );
        assert_eq!((setup.view.step.as_str(), setup.view.crumbs.len()), ("libraries", 1));
        assert!(!setup.view.views && setup.view.view_roots == ["music"], "a section that holds views is said");
        assert_eq!(setup.view.no_music.len(), 1, "one with no songs is said");
        assert_eq!(setup.view.choices[1].0, "prefs");
        assert!(!setup.view.choices[1].2.is_empty(), "with why, where its detail goes");
        setup.show_containers(
            vec![("0".into(), String::new()), ("music".into(), "Music".into())],
            vec![library("folders", "By Folder"), library("albums", "By Album"), library("artists", "All Artists")],
            Vec::new(),
            Vec::new(),
        );
        assert!(setup.view.views, "views of one library are said");
        assert_eq!(setup.view.view_roots, ["music"], "and what was seen stays");
        assert_eq!(setup.view.crumbs.last().map(|(id, _)| id.as_str()), Some("music"));
        assert_eq!(setup.crumbs_to("0"), Some(vec![("0".to_string(), String::new())]), "back up to the top");
        assert_eq!(setup.crumbs_to("folders").map(|crumbs| crumbs.len()), Some(3), "down into one it shows");
        assert_eq!(setup.crumbs_to("elsewhere"), None, "never into one it did not show");
        let ready = setup.finish(&["folders".into(), "music".into(), "prefs".into(), "nowhere".into(), "folders".into()]).unwrap();
        assert_eq!(ready.libraries, vec!["folders".to_string(), "music".to_string()], "chosen at two levels, once each");
        assert_eq!(ready.key, Credential::Anonymous);
        let names: Vec<(&str, &str)> = ready.details.folders.iter().map(|f| (f.id.as_str(), f.name.as_str())).collect();
        assert_eq!(names, [("folders", "Music › By Folder"), ("music", "Music")], "each with the way down to it");
        let every = setup.finish(&["music".into(), "folders".into(), "albums".into()]).unwrap();
        assert_eq!(every.libraries.len(), 3, "every container met is not the whole server");
        assert!(setup.finish(&[]).is_none());
        assert!(!setup.view.error.is_empty(), "nothing chosen says so");
    }

    #[test]
    fn editing_a_media_server_names_the_folders_chosen_before_and_seals_nothing() {
        let stored = chilpa_library::StoredServer {
            source_id: 7,
            session_revision: 0,
            offline_folder: String::new(),
            provider: "dlna".into(),
            instance: "0123456789abcdef".into(),
            label: "Lab".into(),
            reachable: true,
            enabled: true,
            address: "http://192.168.0.69:32469/DeviceDescription.xml".into(),
            account: String::new(),
            identity: "uuid:lab".into(),
            product: "Lab 1.0".into(),
            libraries: r#"["deep","gone"]"#.into(),
            details: r#"{"control":"/ctl","folders":[{"id":"deep","name":"Music › Lab › By Folder"}]}"#.into(),
            added_at: 0,
            synced_at: None,
            tracks: 0,
            albums: 0,
        };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, Credential::Anonymous);
        assert_eq!(setup.view.folders, vec![("deep".to_string(), "Music › Lab › By Folder".to_string()), ("gone".to_string(), String::new())]);
        setup.reauthenticate();
        assert!(setup.signed.is_some(), "no sign-in to change: the server stays the one edited");
        setup.view.step = "libraries".into();
        let ready = setup.finish(&["deep".into()]).unwrap();
        assert_eq!((ready.libraries.clone(), ready.details.folders[0].name.as_str()), (vec!["deep".to_string()], "Music › Lab › By Folder"));
        assert_eq!(ready.details.control, "/ctl", "what the server said of itself stays");
    }

    #[test]
    fn a_key_typed_without_a_user_while_editing_names_the_saved_account() {
        let stored = chilpa_library::StoredServer { source_id: 9, product: "Koel v10.0.0".into(), ..kept_at("http://music.lan:4533", "lab", &Details::default()) };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, Credential::ApiKey { key: "k".into() });
        setup.reauthenticate();
        assert!(setup.signed.is_none(), "a new sign-in drops the saved one");
        assert_eq!(setup.user_for("  ", true), "lab", "the saved account outlives it");
        assert_eq!(setup.user_for("other", true), "other", "a user typed wins");
        assert_eq!(setup.user_for("", false), "", "a password always comes with its user");
        setup.begin("subsonic");
        assert_eq!(setup.user_for("", true), "", "a new server has no saved account");
    }

    #[test]
    fn an_edit_that_keeps_its_sign_in_speaks_in_the_version_its_address_says() {
        // Nothing listens there: the libraries asked after the probe fail at
        // once, and this test does not wait for them.
        let details = Details { protocol_version: "1.16.1".into(), ..Details::default() };
        let stored = chilpa_library::StoredServer { source_id: 11, product: "Navidrome 0.64.2".into(), ..kept_at("http://127.0.0.1:9", "lab", &details) };
        let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, key.clone());
        setup.take(Outcome::Probed(Ok(Probe { product: "Airsonic-advanced".into(), protocol_version: "1.15.0".into(), ..Probe::default() })));
        let signed = setup.signed.as_ref().unwrap();
        assert_eq!((signed.details.protocol_version.as_str(), &signed.key), ("1.15.0", &key), "the version learned, the sign-in kept");
        setup.take(Outcome::Probed(Ok(Probe::default())));
        assert_eq!(setup.signed.as_ref().unwrap().details.protocol_version, "1.15.0", "an address that says none keeps what was known");
        setup.view.step = "libraries".into();
        setup.view.choices = vec![("1".into(), "Music".into(), String::new())];
        assert_eq!(setup.finish(&["1".into()]).unwrap().details.protocol_version, "1.15.0");
    }

    #[test]
    fn an_edit_to_a_plain_address_outside_drops_a_sign_in_that_sends_the_password_itself() {
        let details = Details { protocol_version: "1.12.0".into(), ..Details::default() };
        let stored = chilpa_library::StoredServer { source_id: 12, ..kept_at("http://192.168.0.69:4533", "lab", &details) };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true });
        // What `address` leaves before its probe answers.
        setup.view.address = "http://music.example.org:4533".into();
        setup.take(Outcome::Probed(Ok(Probe { protocol_version: "1.12.0".into(), ..Probe::default() })));
        assert!(setup.signed.is_none(), "nothing is asked with it there");
        assert_eq!((setup.view.step.as_str(), setup.view.error.clone()), ("signin", subsonic::password_held_back().to_string()));
    }

    #[test]
    fn an_edit_to_a_plain_address_outside_keeps_a_sign_in_by_token() {
        let details = Details { protocol_version: "1.16.1".into(), ..Details::default() };
        let stored = chilpa_library::StoredServer { source_id: 13, product: "Navidrome 0.64.2".into(), ..kept_at("http://192.168.0.69:4533", "lab", &details) };
        let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, key.clone());
        // `.invalid` never resolves (RFC 6761): the libraries asked after
        // the probe fail at once, and this test does not wait for them.
        setup.view.address = "http://music.invalid:4533".into();
        setup.take(Outcome::Probed(Ok(Probe { protocol_version: "1.16.1".into(), ..Probe::default() })));
        assert_eq!(setup.signed.as_ref().map(|signed| &signed.key), Some(&key), "a token hides the password; the sign-in is kept");
        assert!(setup.view.step != "signin" && setup.view.error.is_empty() && setup.view.busy, "its libraries are asked for");
    }

    #[test]
    fn only_a_password_kept_as_itself_over_plain_http_is_offered_the_network_switch() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        setup.view.address = "http://192.168.0.69:4533".into();
        let signed = |key: Credential| Signed { key, account: "lab".into(), identity: "id".into(), product: "Supysonic".into(), details: Details::default() };
        let password = |legacy| Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy };
        for key in [password(false), Credential::ApiKey { key: "k".into() }] {
            setup.signed = Some(signed(key.clone()));
            assert_eq!(setup.password_networks(), None, "{key:?}");
        }
        setup.signed = Some(signed(password(true)));
        setup.signed_at = setup.view.address.clone();
        assert_eq!(setup.password_networks(), Some((true, 0)), "on by default");
        setup.view.address = "https://music.example.org".into();
        assert_eq!(setup.password_networks(), None, "https needs none");
        setup.view.address = "http://192.168.0.69:4533".into();
        setup.only_this_network(false);
        setup.view.step = "libraries".into();
        setup.view.choices = vec![("1".into(), "Music".into(), String::new())];
        assert!(setup.finish(&["1".into()]).unwrap().details.password_any_network, "turned off, it is kept off");
    }

    #[test]
    fn signing_in_again_from_another_network_adds_it_and_keeps_the_last_eight() {
        let known: Vec<String> = (0..8).map(|at| format!("network {at}")).collect();
        let details = Details { password_networks: known.clone(), password_any_network: true, protocol_version: "1.12.0".into(), ..Details::default() };
        // Nothing listens there: the libraries asked after the sign-in fail
        // at once, and this test does not wait for them.
        let stored = chilpa_library::StoredServer { source_id: 14, ..kept_at("http://127.0.0.1:9", "lab", &details) };
        let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, key.clone());
        setup.reauthenticate();
        let fresh = Details { password_networks: vec!["network 8".into()], ..Details::default() };
        setup.take(Outcome::Signed(Ok(Signed { key, account: "lab".into(), identity: "id".into(), product: String::new(), details: fresh })));
        let signed = setup.signed.as_ref().unwrap();
        let mut expected = known[1..].to_vec();
        expected.push("network 8".into());
        assert_eq!(signed.details.password_networks, expected, "the oldest went");
        assert!(signed.details.password_any_network, "the switch stays as it was");
    }

    /// A server on this machine that answers one request per connection
    /// with each of `replies` in turn, and hands back the first line of
    /// every request. It gives up after ten seconds.
    fn answering(replies: Vec<(u16, &'static str)>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
        let asked = std::thread::spawn(move || {
            let (deadline, mut asked) = (Instant::now() + Duration::from_secs(10), Vec::new());
            for (status, body) in replies {
                let mut peer = loop {
                    match listener.accept() {
                        Ok((peer, _)) => break peer,
                        Err(_) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
                        Err(_) => return asked,
                    }
                };
                peer.set_nonblocking(false).unwrap();
                let mut reader = BufReader::new(peer.try_clone().unwrap());
                let (mut first, mut line) = (String::new(), String::new());
                reader.read_line(&mut first).unwrap();
                while reader.read_line(&mut line).unwrap_or(0) > 0 && line != "\r\n" {
                    line.clear();
                }
                asked.push(first);
                write!(peer, "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            }
            asked
        });
        (address, asked)
    }

    fn settle(setup: &mut Setup, step: &str) {
        let until = Instant::now() + Duration::from_secs(10);
        while (setup.view.busy || setup.view.step != step) && setup.view.error.is_empty() && Instant::now() < until {
            setup.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!((setup.view.step.as_str(), setup.view.error.as_str()), (step, ""));
    }

    /// Supysonic's answers: a token it does not read, then the password
    /// itself, its extensions it has none of, and its folders.
    const NO_TOKEN: &str = r#"{"subsonic-response":{"status":"failed","version":"1.12.0","error":{"code":10,"message":"Required parameter is missing."}}}"#;
    const PONG: &str = r#"{"subsonic-response":{"status":"ok","version":"1.12.0"}}"#;
    const FOLDERS: &str = r#"{"subsonic-response":{"status":"ok","version":"1.12.0","musicFolders":{"musicFolder":[{"id":1,"name":"Music"}]}}}"#;

    #[test]
    #[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
    fn the_password_itself_goes_only_after_the_user_says_so_and_its_libraries_are_held_as_it() {
        super::super::net::hold_back_streams();
        let (address, asked) = answering(vec![(200, NO_TOKEN), (200, PONG), (404, ""), (200, FOLDERS)]);
        let mut setup = Setup::default();
        setup.begin("subsonic");
        setup.view.address = address.clone();
        setup.sign_in("lab", "lab-password", false);
        settle(&mut setup, "password");
        assert!(!setup.view.token_kept && !setup.view.network_known && setup.view.network_unknown.is_empty(), "a new server, on a network that can be told");
        assert_eq!(setup.password_networks(), Some((true, 0)), "the switch, on to begin with");
        setup.send_password("lab", "lab-password", true, &[]);
        settle(&mut setup, "libraries");
        assert_eq!(setup.view.choices, vec![("1".to_string(), "Music".to_string(), String::new())]);
        assert_eq!(setup.password_networks(), Some((true, 1)), "this network, kept");
        let asked = asked.join().unwrap();
        assert_eq!(asked.len(), 4, "{asked:?}");
        assert!(!asked[0].contains("&p="), "the token alone before the user said so: {}", asked[0]);
        assert!(asked[1..].iter().all(|line| line.contains("&p=enc:")), "{asked:?}");
        assert!(asked[3].starts_with("GET /rest/getMusicFolders.view?"), "{}", asked[3]);
        // Closed without keeping the server: nothing holds it any more.
        let request = format!("{address}/rest/ping.view?u=lab&p=enc:00");
        assert!(chilpa_servers::subsonic::pins(&request).is_ok());
        setup.cancel();
        assert_eq!(chilpa_servers::subsonic::pins(&request), Err(subsonic::password_held_back()));
    }

    #[test]
    fn the_libraries_asked_right_after_a_sign_in_are_held_to_its_networks_too() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        // Nothing listens there: a request that went would fail as one.
        setup.view.address = "http://127.0.0.1:9".into();
        // Signed in, but the networks kept for it are not this one. The
        // holds are the program's: this test holds a user of its own.
        let key = Credential::Password { user: "held-elsewhere".into(), password: "lab-password".into(), legacy: true };
        let elsewhere = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], ..Details::default() };
        setup.take(Outcome::Signed(Ok(Signed { key, account: "held-elsewhere".into(), identity: "id".into(), product: "Supysonic".into(), details: elsewhere })));
        let until = Instant::now() + Duration::from_secs(10);
        while setup.view.busy && Instant::now() < until {
            setup.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        // Where the networks are not read, it is held back for that.
        let said = if chilpa_servers::network_mark::readable_here() { "only on the networks where you signed in" } else { "cannot tell which network" };
        assert!(setup.view.error.contains(said), "held back before anything went: {}", setup.view.error);
    }

    #[test]
    fn a_server_kept_with_a_token_is_asked_about_and_never_moved_by_an_answer() {
        let (address, asked) = answering(vec![(200, r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":41,"message":"Token authentication not supported."}}}"#)]);
        let stored = chilpa_library::StoredServer { source_id: 15, product: "Navidrome".into(), ..kept_at(&address, "lab", &Details::default()) };
        let mut setup = Setup::default();
        setup.begin_edit(&stored, Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false });
        setup.reauthenticate();
        setup.sign_in("lab", "lab-password", false);
        settle(&mut setup, "password");
        assert!(setup.view.token_kept, "said as a server that no longer takes the token");
        // From a network it was never signed in from, it may be another
        // machine posing as it: the password itself does not go, whatever
        // the user says.
        assert!(!setup.view.network_known);
        for only_here in [true, false] {
            setup.send_password("lab", "lab-password", only_here, &[]);
            assert!(!setup.view.busy && setup.view.step == "password", "nothing is sent");
        }
        let asked = asked.join().unwrap();
        assert_eq!(asked.len(), 1, "nothing more is sent: {asked:?}");
        assert!(!asked[0].contains("&p="), "{}", asked[0]);
    }

    #[test]
    fn a_token_kept_server_gets_the_password_itself_only_on_a_network_read_again_as_it_goes() {
        // It answers the token alone: a request with the password itself
        // after it would find nothing listening, and fail as unreachable.
        let (address, asked) = answering(vec![(200, r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":41,"message":"Token authentication not supported."}}}"#)]);
        let elsewhere = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], ..Details::default() };
        let mut setup = Setup::default();
        setup.begin_edit(&kept_at(&address, "lab", &elsewhere), Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false });
        setup.reauthenticate();
        setup.sign_in("lab", "lab-password", false);
        settle(&mut setup, "password");
        // The step read a network it was signed in from, and the computer
        // moved before the click: with the switch off, it is read again.
        setup.view.network_known = true;
        setup.send_password("lab", "lab-password", false, &[]);
        let until = Instant::now() + Duration::from_secs(10);
        while setup.view.busy && Instant::now() < until {
            setup.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        let said = if chilpa_servers::network_mark::readable_here() { "only on the networks where you signed in" } else { "cannot tell which network" };
        assert!(setup.view.error.contains(said), "held back before it went: {}", setup.view.error);
        assert_eq!(asked.join().unwrap().len(), 1);
    }

    #[test]
    fn a_kept_server_signed_in_to_again_and_cancelled_is_held_as_it_is_kept() {
        super::super::net::hold_back_streams();
        // Edited, or added again as a new server at its address and user.
        for editing in [true, false] {
            let (address, asked) = answering(vec![(200, NO_TOKEN), (200, PONG), (404, ""), (200, FOLDERS)]);
            // Kept held to a network this computer is not on, and signed in
            // to again with the switch off. It has built no request since
            // the program started.
            let kept = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], protocol_version: "1.12.0".into(), ..Details::default() };
            let stored = kept_at(&address, "kept", &kept);
            let key = Credential::Password { user: "kept".into(), password: "lab-password".into(), legacy: true };
            let mut setup = Setup::default();
            if editing {
                setup.begin_edit(&stored, key.clone());
                setup.reauthenticate();
            } else {
                setup.begin("subsonic");
                setup.view.address = address.clone();
            }
            setup.sign_in("kept", "lab-password", false);
            settle(&mut setup, "password");
            setup.send_password("kept", "lab-password", false, std::slice::from_ref(&stored));
            settle(&mut setup, "libraries");
            // One of its tracks plays meanwhile, as the sign-in holds it.
            let server = chilpa_servers::Server { kind: Kind::Subsonic, address, client: client(&stored.instance), libraries: Vec::new(), details: kept };
            let playing = chilpa_servers::stream(&server, &key, "1", Some("flac"), None).unwrap();
            assert_eq!(chilpa_servers::subsonic::pins(&playing.url).err(), None, "editing: {editing}");
            setup.cancel();
            let said = if chilpa_servers::network_mark::readable_here() { "only on the networks where you signed in" } else { "cannot tell which network" };
            let held = chilpa_servers::subsonic::pins(&playing.url).err().map(|why| why.to_string()).unwrap_or_default();
            assert!(held.contains(said), "editing: {editing}: held as it is kept, not let go of: {held}");
            assert_eq!(asked.join().unwrap().len(), 4);
        }
    }

    #[test]
    fn an_edit_whose_new_address_fails_its_probe_cannot_save_the_password_itself_there() {
        let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true };
        let mut setup = Setup::default();
        setup.begin_edit(&kept_at("http://192.168.0.69:4533", "lab", &Details::default()), key.clone());
        // Tested at the kept address: its libraries are offered.
        setup.view.step = "libraries".into();
        setup.view.choices = vec![("1".into(), "Music".into(), String::new())];
        // Back, another address, and its probe fails: nothing listens there.
        setup.address("http://127.0.0.1:9");
        let until = Instant::now() + Duration::from_secs(10);
        while setup.view.busy && Instant::now() < until {
            setup.poll();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(!setup.view.error.is_empty() && setup.view.step == "address", "the probe failed: {}", setup.view.error);
        assert!(setup.signed.is_none(), "the sign-in made at the kept address does not go to this one");
        assert!(setup.finish(&["1".into()]).is_none(), "nothing is saved");
        // However it got to the last step, Save writes it to no other address.
        setup.signed = Some(Signed { key, account: "lab".into(), identity: "id".into(), product: String::new(), details: Details::default() });
        setup.view.step = "libraries".into();
        assert!(setup.finish(&["1".into()]).is_none());
        assert!(setup.signed.is_none() && setup.view.step == "signin", "it is signed in to again");
    }

    #[test]
    fn an_edit_to_another_plain_address_asks_again_before_the_password_itself_goes() {
        let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true };
        let mut setup = Setup::default();
        setup.begin_edit(&kept_at("http://192.168.0.69:4533", "lab", &Details::default()), key);
        // What `address` leaves before its probe answers.
        setup.view.address = "http://192.168.0.70:4533".into();
        setup.take(Outcome::Probed(Ok(Probe { protocol_version: "1.12.0".into(), ..Probe::default() })));
        assert!(setup.signed.is_none(), "nothing is asked with it there");
        assert_eq!((setup.view.step.as_str(), setup.view.busy), ("signin", false), "its sign-in, and then the step, come again");
    }

    #[test]
    fn a_search_starts_only_at_the_address_of_a_media_server() {
        let mut setup = Setup::default();
        setup.begin("subsonic");
        setup.begin("search");
        assert!(!setup.view.busy && !setup.view.searching, "a server with an address of its own is not searched for");
        assert_eq!(setup.view.kind, "subsonic");
    }
}
