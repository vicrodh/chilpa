//! Adding and editing a server without a window: each step as `poll`
//! picks it up, against servers on this machine that answer as the real
//! ones did, or none.
//!
//! Only Linux and Android read which network this computer is on: the tests
//! of a password held to one run there, and the other systems are judged as
//! they are on Linux too (`test_names::read_nothing`).

use super::*;
use chilpa_servers::network_mark::test_names;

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
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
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
/// A server that took the token before and refuses it now.
const TOKEN_REFUSED: &str = r#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":41,"message":"Token authentication not supported."}}}"#;

/// The port of a server `answering` on this machine.
fn port_of(address: &str) -> u16 {
    address.rsplit(':').next().and_then(|port| port.parse().ok()).unwrap()
}

/// Until the step that runs is done, however it went.
fn ran(setup: &mut Setup) {
    let until = Instant::now() + Duration::from_secs(10);
    while setup.view.busy && Instant::now() < until {
        setup.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
}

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
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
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
    ran(&mut setup);
    assert!(setup.view.error.contains("only on the networks where you signed in"), "held back before anything went: {}", setup.view.error);
}

#[test]
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
fn a_server_kept_with_a_token_is_asked_about_and_never_moved_by_an_answer() {
    let (address, asked) = answering(vec![(200, TOKEN_REFUSED)]);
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
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
fn a_token_kept_server_gets_the_password_itself_only_on_a_network_read_again_as_it_goes() {
    // It answers the token alone: a request with the password itself
    // after it would find nothing listening, and fail as unreachable.
    let (address, asked) = answering(vec![(200, TOKEN_REFUSED)]);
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
    ran(&mut setup);
    assert!(setup.view.error.contains("only on the networks where you signed in"), "held back before it went: {}", setup.view.error);
    assert_eq!(asked.join().unwrap().len(), 1);
}

#[test]
#[cfg_attr(not(any(target_os = "linux", target_os = "android")), ignore = "only Linux and Android read which network this computer is on")]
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
        let held = chilpa_servers::subsonic::pins(&playing.url).err().map(|why| why.to_string()).unwrap_or_default();
        assert!(held.contains("only on the networks where you signed in"), "editing: {editing}: held as it is kept, not let go of: {held}");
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
    ran(&mut setup);
    assert!(!setup.view.error.is_empty() && setup.view.step == "address", "the probe failed: {}", setup.view.error);
    assert!(setup.signed.is_none() && setup.view.sign_in_moved, "the sign-in made at the kept address does not go to this one");
    assert!(setup.finish(&["1".into()]).is_none(), "nothing is saved");
    // However it got to the last step, Save writes it to no other address,
    // and says why.
    setup.signed = Some(Signed { key, account: "lab".into(), identity: "id".into(), product: String::new(), details: Details::default() });
    (setup.view.step, setup.view.error, setup.view.sign_in_moved) = ("libraries".into(), String::new(), false);
    assert!(setup.finish(&["1".into()]).is_none());
    assert!(setup.signed.is_none() && setup.view.step == "signin", "it is signed in to again");
    assert_eq!((setup.view.error.as_str(), setup.view.sign_in_moved), ("The address changed, so sign in again.", true), "never saved without a word");
}

#[test]
fn an_edit_to_another_plain_address_asks_again_before_the_password_itself_goes() {
    // It answers the probe as a server that reads no API key.
    let (address, asked) = answering(vec![(200, PONG), (404, "")]);
    let key = Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: true };
    let mut setup = Setup::default();
    setup.begin_edit(&kept_at("http://192.168.0.69:4533", "lab", &Details::default()), key);
    setup.address(&address);
    assert!(setup.signed.is_none() && setup.view.sign_in_moved, "dropped as the address is typed, before its probe");
    settle(&mut setup, "signin");
    assert!(setup.signed.is_none() && setup.view.sign_in_moved, "the window asks for the sign-in again, not with what it kept");
    let asked = asked.join().unwrap();
    assert_eq!(asked.len(), 2, "{asked:?}");
    assert!(asked.iter().all(|line| !line.contains("u=")), "nothing of the account went: {asked:?}");
    setup.reauthenticate();
    assert!(!setup.view.sign_in_moved, "said until it is signed in to again");
}

#[test]
fn the_password_itself_goes_only_to_the_address_its_step_was_asked_at() {
    let mut setup = Setup::default();
    setup.begin("subsonic");
    setup.view.address = "http://192.168.0.69:4533".into();
    setup.take(Outcome::TakesThePasswordItself(Some(Ok("a4:2b:b0:11:22:33".into()))));
    assert_eq!(setup.view.step, "password");
    // Back, another address, and its probe fails: nothing listens there.
    setup.address("http://127.0.0.1:9");
    ran(&mut setup);
    assert!(!setup.view.error.is_empty() && setup.view.step == "password", "the step stays, read for the first: {}", setup.view.error);
    setup.send_password("lab", "lab-password", true, &[]);
    assert!(!setup.view.busy && setup.sent.is_none(), "nothing goes where its network was not read");
}

#[test]
fn where_the_network_cannot_be_read_a_server_held_to_one_is_signed_in_to_as_with_the_switch_off() {
    super::super::net::hold_back_streams();
    let (address, asked) = answering(vec![(200, NO_TOKEN), (200, PONG), (404, ""), (200, FOLDERS)]);
    test_names::read_nothing("127.0.0.1", port_of(&address));
    // Kept held to a network, the switch on, as a settings file brought
    // from Linux.
    let kept = Details { password_networks: vec!["a4:2b:b0:11:22:33".into()], protocol_version: "1.12.0".into(), ..Details::default() };
    let stored = kept_at(&address, "unread", &kept);
    let key = Credential::Password { user: "unread".into(), password: "lab-password".into(), legacy: true };
    let mut setup = Setup::default();
    setup.begin_edit(&stored, key.clone());
    assert!(!setup.network_readable());
    assert_eq!(setup.password_networks(), None, "no switch, and no network to forget");
    setup.reauthenticate();
    setup.sign_in("unread", "lab-password", false);
    settle(&mut setup, "password");
    assert!(setup.here.is_none() && setup.view.network_unknown.is_empty(), "no network is asked about");
    setup.send_password("unread", "lab-password", true, std::slice::from_ref(&stored));
    settle(&mut setup, "libraries");
    let signed = setup.signed.as_ref().unwrap();
    assert_eq!(signed.details.password_networks, kept.password_networks, "no network is added");
    assert!(!signed.details.password_any_network, "the switch is kept as it was");
    let asked = asked.join().unwrap();
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert!(asked[1..].iter().all(|line| line.contains("&p=enc:")), "{asked:?}");
    // A track of it goes as with the switch off, before and after Cancel.
    let server = chilpa_servers::Server { kind: Kind::Subsonic, address, client: client(&stored.instance), libraries: Vec::new(), details: kept };
    let playing = chilpa_servers::stream(&server, &key, "1", Some("flac"), None).unwrap();
    assert!(matches!(chilpa_servers::subsonic::pins(&playing.url), Ok(Some(_))), "inside the LAN");
    setup.cancel();
    assert!(matches!(chilpa_servers::subsonic::pins(&playing.url), Ok(Some(_))), "held as it is kept, judged as off");
}

#[test]
fn where_the_network_cannot_be_read_a_server_kept_with_a_token_gets_the_password_itself_inside_the_lan_only() {
    super::super::net::hold_back_streams();
    let (address, asked) = answering(vec![(200, TOKEN_REFUSED), (200, PONG), (404, ""), (200, FOLDERS)]);
    test_names::read_nothing("127.0.0.1", port_of(&address));
    let mut setup = Setup::default();
    setup.begin_edit(&kept_at(&address, "lab", &Details::default()), Credential::Password { user: "lab".into(), password: "lab-password".into(), legacy: false });
    setup.reauthenticate();
    setup.sign_in("lab", "lab-password", false);
    settle(&mut setup, "password");
    // The window warns that it may be another machine posing as it; no
    // network can say it is not, and the user's word lets it go.
    assert!(setup.view.token_kept && !setup.view.network_known);
    setup.send_password("lab", "lab-password", true, &[]);
    settle(&mut setup, "libraries");
    let asked = asked.join().unwrap();
    assert_eq!(asked.len(), 4, "{asked:?}");
    assert!(!asked[0].contains("&p=") && asked[1].contains("&p=enc:"), "{asked:?}");
    setup.cancel();
    // Over plain http outside the LAN it never goes, and nothing is asked.
    let mut outside = Setup::default();
    outside.begin("subsonic");
    outside.view.address = "http://203.0.113.40:4533".into();
    test_names::read_nothing("203.0.113.40", 4533);
    outside.token_kept = true;
    outside.take(Outcome::TakesThePasswordItself(None));
    outside.send_password("lab", "lab-password", true, &[]);
    ran(&mut outside);
    assert_eq!(outside.view.error, subsonic::password_held_back().to_string());
    outside.cancel();
}

#[test]
fn a_search_starts_only_at_the_address_of_a_media_server() {
    let mut setup = Setup::default();
    setup.begin("subsonic");
    setup.begin("search");
    assert!(!setup.view.busy && !setup.view.searching, "a server with an address of its own is not searched for");
    assert_eq!(setup.view.kind, "subsonic");
}

#[test]
fn the_address_away_from_home_and_a_proxy_s_headers_are_checked_before_the_address_is_tried() {
    let mut setup = Setup::default();
    setup.begin("subsonic");
    let headers = r#"[{"name":"CF-Access-Client-Id","value":"id.access"}]"#;
    assert!(setup.extras(" https://music.example.org/ ", headers));
    assert_eq!(setup.view.away, "https://music.example.org");
    assert_eq!(setup.view.headers, [("CF-Access-Client-Id".to_string(), "id.access".to_string())]);
    assert!(!setup.extras("", r#"[{"name":"Host","value":"x"}]"#));
    assert!(!setup.view.error.is_empty(), "the step says why");
    assert_eq!(setup.view.away, "https://music.example.org", "a refused change keeps what was there");
    assert!(setup.extras("", ""));
    assert_eq!((setup.view.away.as_str(), setup.view.headers.len(), setup.view.error.as_str()), ("", 0, ""), "none is none");

    assert!(setup.extras("music.example.org:4533", ""));
    setup.address("http://music.example.org:4533");
    assert!(!setup.view.error.is_empty(), "the same address twice is not two");
    assert!(!setup.view.busy, "nothing was tried");

    setup.kind = Some(Kind::Plex);
    assert!(setup.extras("https://elsewhere.example.org", ""));
    assert_eq!(setup.view.away, "", "Plex finds its own addresses");
}

#[test]
fn a_server_edited_while_away_from_home_shows_home_first() {
    let details = Details { connections: vec!["http://192.168.1.20:4533".into(), "https://music.example.org".into()], ..Details::default() };
    let mut setup = Setup::default();
    setup.begin_edit(&kept_at("https://music.example.org", "lab", &details), Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false });
    assert_eq!((setup.view.address.as_str(), setup.view.away.as_str()), ("http://192.168.1.20:4533", "https://music.example.org"));
    assert_eq!(setup.signed_at, "http://192.168.1.20:4533", "signed in at home");
}
