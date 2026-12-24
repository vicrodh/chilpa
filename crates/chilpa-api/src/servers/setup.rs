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
//! - **Jellyfin** also lists the servers that answer a search of this
//!   network, chosen by a click into the address, or typed.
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
    /// OpenSubsonic and Jellyfin: the one at home, and the one away from it
    /// when given (`Details::connections`).
    pub address: String,
    pub away: String,
    /// What a proxy in front of the server asks for (`chilpa_servers::proxy_headers`).
    pub headers: Vec<(String, String)>,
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
    /// Editing: the sign-in, which sends the password itself, was made at
    /// another address, and is not taken to this one: it is typed again.
    pub sign_in_moved: bool,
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
    pub(crate) headers: Vec<(String, String)>,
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
    /// Jellyfin: the servers that answered a search.
    Announced(Result<Vec<jellyfin::Announced>, Failure>),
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
    /// server on, or why it cannot be told; `None` over https, and where
    /// no network is read (`network_readable`).
    here: Option<Result<String, String>>,
    /// The address the `password` step was asked at, the one `here` was
    /// read for: the password itself goes to no other.
    asked_at: String,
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
            Kind::Dlna | Kind::Jellyfin => {
                self.view.step = "address".into();
                self.search();
            }
            _ => self.view.step = "address".into(),
        }
    }

    /// DLNA and Jellyfin: searches the network for servers of the kind, at
    /// the address step. What it finds replaces the list; nothing else of
    /// the setup changes.
    fn search(&mut self) {
        if self.view.busy || self.view.step != "address" {
            return;
        }
        match self.kind {
            Some(Kind::Dlna) => self.run(|| Outcome::Found(super::lan::media_servers())),
            Some(Kind::Jellyfin) => self.run(|| Outcome::Announced(super::lan::jellyfin_servers())),
            _ => return,
        }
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
        self.label = stored.label.clone();
        self.view.offline_folder = stored.offline_folder.clone();
        self.edited = serde_json::from_str(&stored.details).unwrap_or_default();
        // Away from home it is in use at the other address: the form shows
        // home first, where it was signed in.
        let (home, away) = match (kind, self.edited.connections.as_slice()) {
            (Kind::Subsonic | Kind::Jellyfin, [home, away]) => (home.clone(), away.clone()),
            _ => (stored.address.clone(), String::new()),
        };
        self.signed_at = home.clone();
        self.token_kept = matches!(key, Credential::Password { legacy: false, .. });
        self.signed = Some(Signed {
            key,
            account: stored.account.clone(),
            identity: stored.identity.clone(),
            product: stored.product.clone(),
            details: self.edited.clone(),
        });
        self.view = ServerSetup {
            step: "address".into(), kind: stored.provider.clone(), address: home, away,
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
        self.view.sign_in_moved = false;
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

    /// Whether this computer can tell which network it reaches the server
    /// on (`network_mark::readable_for`). Where it cannot, as on macOS and
    /// Windows, the password itself goes over https, or over plain http
    /// only inside the LAN, as with the switch off; the switch is not
    /// offered, no network is kept, and a server's switch stays as it is.
    pub(crate) fn network_readable(&self) -> bool {
        chilpa_servers::network_mark::readable_for(&self.view.address)
    }

    /// "Send the password only on this network", for a server that takes
    /// the password itself over plain http, the only one it matters for:
    /// whether it is on, and how many networks the password may go on.
    pub(crate) fn password_networks(&self) -> Option<(bool, usize)> {
        let plain = self.view.address.starts_with("http://");
        if !self.network_readable() {
            return None;
        }
        if self.view.step == "password" {
            return plain.then(|| (!self.edited.password_any_network, self.edited.password_networks.len()));
        }
        let signed = self.signed.as_ref()?;
        let itself = matches!(signed.key, Credential::Password { legacy: true, .. }) && plain;
        itself.then(|| (!signed.details.password_any_network, signed.details.password_networks.len()))
    }

    /// The switch, as the user left it: a sign-in after it keeps it too.
    /// Where it is not offered, it stays as it was.
    pub(crate) fn only_this_network(&mut self, on: bool) {
        if !self.network_readable() {
            return;
        }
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

    /// What goes with the address, before it is tried: the address away
    /// from home, for a kind that keeps one, and a proxy's headers.
    /// `false` when either is wrong, and the step says why.
    pub(crate) fn extras(&mut self, away: &str, headers: &str) -> bool {
        let Some(kind) = self.kind else { return false };
        let headers = match chilpa_servers::proxy_headers::read(kind, headers) {
            Ok(headers) => headers,
            Err(why) => {
                self.view.error = why;
                return false;
            }
        };
        let away = match (kind, away.trim()) {
            (Kind::Subsonic | Kind::Jellyfin, typed) if !typed.is_empty() => match chilpa_servers::normalize(typed) {
                Ok(away) => away,
                Err(failure) => {
                    self.view.error = chilpa_i18n::t_args("The address away from home: {}", &[&failure.to_string()]);
                    return false;
                }
            },
            _ => String::new(),
        };
        self.view.error.clear();
        (self.view.away, self.view.headers) = (away, headers);
        true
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
        if address == self.view.away {
            return self.fail(Failure::Unexpected(chilpa_i18n::t("The address away from home is the server address itself.")));
        }
        self.view.address = address.clone();
        // The proxy's headers go with what is asked from here on.
        super::net::carry([address.as_str(), self.view.away.as_str()], &self.view.headers);
        // Another address is signed in to again, however its probe goes:
        // the only place the address of a sign-in that sends the password
        // itself changes, and never while a probe or a sign-in runs.
        if self.moved_itself() {
            self.signed = None;
            self.view.step = "address".into();
            self.view.sign_in_moved = true;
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
        // Only to the address the step was asked at: after another one's
        // probe failed, the step and its network are still the first's.
        if self.view.step != "password" || self.view.busy || self.asked_at != self.view.address {
            return;
        }
        // Kept with a token, it refuses the token now: that can be another
        // machine posing as it. The password itself goes to it only from a
        // network it was signed in from, read again as it goes, whatever
        // the switch says; anywhere else, only a new setup of the server
        // sends it. Where no network is read, the window warns, and it goes
        // over https or inside the LAN, as any other there.
        let readable = self.network_readable();
        let posing = self.token_kept && plain;
        if posing && readable && !self.view.network_known {
            return;
        }
        // Where no network is read, the switch is not offered: it is kept
        // as it was, and judged as off (`subsonic::password`).
        let only_here = if readable { only_here } else { !self.edited.password_any_network };
        self.edited.password_any_network = !only_here;
        let mut held = self.edited.clone();
        if only_here && plain && !posing && readable {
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
        let (address, user, secret, who) = (self.view.address.clone(), self.user_for(user, as_key), chilpa_diagnostics::secrets::remember(secret.to_string()), client(&self.instance));
        // The version the probe of this address read: a server older than
        // Chilpa's is asked in its own from the first request.
        let version = self.probe.protocol_version.clone();
        // The network is asked about over plain http, where it can be read.
        let read_here = address.starts_with("http://") && self.network_readable();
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
                Ok(subsonic::SignIn::TakesThePasswordItself) => Outcome::TakesThePasswordItself(read_here.then(|| subsonic::network_here(&address))),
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
        // Never kept for another address than the one it was signed in at,
        // however it got here: nothing is saved, and the window says why.
        if self.moved_itself() {
            self.signed = None;
            self.view.step = "signin".into();
            self.view.sign_in_moved = true;
            self.view.error = chilpa_i18n::t("The address changed, so sign in again.");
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
        // Home first, then away: the watcher moves between them.
        if matches!(kind, Kind::Subsonic | Kind::Jellyfin) {
            details.connections = if self.view.away.is_empty() { Vec::new() } else { vec![self.view.address.clone(), self.view.away.clone()] };
        }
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
            headers: self.view.headers.clone(),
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
                // One made at another address was dropped when it was typed
                // (`address`).
                let itself = self.signed.as_ref().is_some_and(|signed| matches!(signed.key, Credential::Password { legacy: true, .. }));
                let exposed = itself && chilpa_servers::plain_and_outside(&self.view.address);
                if exposed { self.signed = None; }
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
                self.view.sign_in_moved = false;
                self.libraries();
            }
            Outcome::TakesThePasswordItself(here) => {
                self.here = here.map(|here| here.map_err(|f| f.to_string()));
                self.asked_at = self.view.address.clone();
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
            Outcome::Announced(found) => {
                self.view.searching = false;
                // A Jellyfin server is usually typed: a search that could not
                // go out lists nothing and says nothing.
                let found = found.unwrap_or_else(|f| {
                    eprintln!("chilpa-servers: the search for Jellyfin servers did not go out: {f}");
                    Vec::new()
                });
                self.view.choices = found.into_iter().map(|a| (a.address.clone(), a.name, a.address)).collect();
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
mod tests;
