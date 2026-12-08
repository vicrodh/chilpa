//! What MiniDLNA 1.3.3 passes on from a library as it is: tags and folder
//! names in Windows-1252 or ISO-8859-2, and a control character XML does
//! not allow. One such entry must cost that entry, never its page, the rest
//! of its container, or a sync by `Search`.

use super::*;
use crate::model::Track;
use crate::net::{Net, Reply, Request};

const MINI: &str = "http://192.168.0.20:8200/rootDesc.xml";

fn mini(search: bool) -> Server {
    let details = Details { control: "/ctl/ContentDir".into(), search, ..Details::default() };
    let client = Client { version: "0.1.0".into(), platform: "Linux".into(), device: "desk".into(), id: "9e2b7c1d4a6f8e30".into() };
    server(MINI, client, vec!["1$4".into()], details)
}

/// The DIDL-Lite of `entries` inside a SOAP answer, escaped as MiniDLNA
/// escapes it: as bytes, so what is not UTF-8 stays as it was written.
fn answer(action: &str, entries: &[Vec<u8>], returned: u64, total: u64) -> Vec<u8> {
    let mut didl = b"<DIDL-Lite xmlns=\"urn:schemas-upnp-org:metadata-1-0/DIDL-Lite/\" \
        xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:upnp=\"urn:schemas-upnp-org:metadata-1-0/upnp/\">"
        .to_vec();
    for entry in entries {
        didl.extend_from_slice(entry);
    }
    didl.extend_from_slice(b"</DIDL-Lite>");
    let mut escaped = Vec::new();
    for byte in didl {
        match byte {
            b'<' => escaped.extend_from_slice(b"&lt;"),
            b'>' => escaped.extend_from_slice(b"&gt;"),
            b'&' => escaped.extend_from_slice(b"&amp;"),
            b'"' => escaped.extend_from_slice(b"&quot;"),
            other => escaped.push(other),
        }
    }
    let mut out = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\">\
         <s:Body><u:{action}Response xmlns:u=\"urn:schemas-upnp-org:service:ContentDirectory:1\"><Result>"
    )
    .into_bytes();
    out.extend_from_slice(&escaped);
    out.extend_from_slice(
        format!(
            "</Result><NumberReturned>{returned}</NumberReturned><TotalMatches>{total}</TotalMatches>\
             <UpdateID>1</UpdateID></u:{action}Response></s:Body></s:Envelope>"
        )
        .as_bytes(),
    );
    out
}

fn song(id: &str, title: &[u8], artist: &[u8]) -> Vec<u8> {
    [
        format!("<item id=\"{id}\" parentID=\"1$4\" restricted=\"1\"><dc:title>").as_bytes(),
        title,
        b"</dc:title><dc:creator>",
        artist,
        format!(
            "</dc:creator><upnp:album>Album</upnp:album><res protocolInfo=\"http-get:*:audio/x-flac:*\">\
             http://192.168.0.20:8200/MediaItems/{id}.flac</res><upnp:class>object.item.audioItem.musicTrack</upnp:class></item>"
        )
        .as_bytes(),
    ]
    .concat()
}

fn folder(id: &str, title: &[u8]) -> Vec<u8> {
    [
        format!("<container id=\"{id}\" parentID=\"1$4\" restricted=\"1\"><dc:title>").as_bytes(),
        title,
        b"</dc:title><upnp:class>object.container.storageFolder</upnp:class></container>",
    ]
    .concat()
}

/// A server whose answers depend on what is asked: `entries` are the
/// container's, and any page that holds one of the `unreadable` ones comes
/// back as something no listing is. It writes down each `StartingIndex`,
/// `RequestedCount` and action it was asked.
struct Library {
    entries: Vec<Vec<u8>>,
    unreadable: Vec<usize>,
    asked: std::sync::Mutex<Vec<(String, u64, u64)>>,
}

impl Library {
    fn new(entries: Vec<Vec<u8>>, unreadable: &[usize]) -> Self {
        Self { entries, unreadable: unreadable.to_vec(), asked: Default::default() }
    }
    fn asked(&self) -> Vec<(String, u64, u64)> {
        self.asked.lock().unwrap().clone()
    }
}

fn between<'a>(text: &'a str, open: &str, close: &str) -> &'a str {
    let start = text.find(open).map(|at| at + open.len()).unwrap_or(0);
    text[start..].split(close).next().unwrap_or("")
}

impl Net for Library {
    fn send(&self, request: &Request) -> Result<Reply, String> {
        let body = String::from_utf8_lossy(&request.body.as_ref().unwrap().1).into_owned();
        let action = if body.contains("<u:Search") { "Search" } else { "Browse" };
        let start: u64 = between(&body, "<StartingIndex>", "<").parse().unwrap();
        let count: u64 = between(&body, "<RequestedCount>", "<").parse().unwrap();
        self.asked.lock().unwrap().push((action.to_string(), start, count));
        let total = self.entries.len() as u64;
        let end = (start + count).min(total);
        if (start..end).any(|i| self.unreadable.contains(&(i as usize))) {
            return Ok(Reply { status: 200, body: b"<?xml version=\"1.0\"?><s:Envelope><s:Body><broken".to_vec(), ..Reply::default() });
        }
        let page: Vec<Vec<u8>> = self.entries[start.min(total) as usize..end as usize].to_vec();
        Ok(Reply { status: 200, body: answer(action, &page, end.saturating_sub(start), total), ..Reply::default() })
    }
}

/// Every page of a sync, read to its end.
fn sync(net: &dyn Net, server: &Server) -> Vec<Page> {
    let mut pages = vec![page(net, server, None).unwrap()];
    while let Some(next) = pages.last().unwrap().next.clone() {
        assert!(pages.len() < 200, "the sync ends");
        pages.push(page(net, server, Some(&next)).unwrap());
    }
    pages
}

#[test]
fn tags_written_in_windows_1252_are_read_as_such() {
    let net = Library::new(
        vec![
            song("1", b"Read All About It", b"Emeli Sand\xE9"),
            song("2", b"Nothing\x92s Real But Love", b"Rebecca Ferguson"),
        ],
        &[],
    );
    for search in [true, false] {
        let pages = sync(&net, &mini(search));
        let tracks: Vec<&Track> = pages.iter().flat_map(|p| &p.tracks).collect();
        assert_eq!(
            tracks.iter().map(|t| (t.title.as_str(), t.artist.as_str())).collect::<Vec<_>>(),
            [("Read All About It", "Emeli Sand\u{e9}"), ("Nothing\u{2019}s Real But Love", "Rebecca Ferguson")],
            "search={search}"
        );
        assert!(pages.iter().all(|p| !p.partial && p.skipped == 0), "search={search}");
    }
}

#[test]
fn a_control_character_xml_does_not_allow_is_left_out_of_the_title() {
    let net = Library::new(vec![song("7", b"WkBadam By|k\x19 w szklank\x19", b"Kazik")], &[]);
    let pages = sync(&net, &mini(true));
    let tracks: Vec<&Track> = pages.iter().flat_map(|p| &p.tracks).collect();
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].title, "WkBadam By|k w szklank");
    assert!(pages.iter().all(|p| !p.partial));
}

#[test]
fn a_reference_to_a_character_xml_does_not_allow_is_left_out_too() {
    // Written in the DIDL-Lite, so the answer carries it escaped once more.
    let net = Library::new(vec![song("8", b"Tab&#9;Bad&#25;Hex&#x1F;End", b"Artist")], &[]);
    let pages = sync(&net, &mini(true));
    let tracks: Vec<&Track> = pages.iter().flat_map(|p| &p.tracks).collect();
    assert_eq!(tracks.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(), ["Tab\tBadHexEnd"]);
    assert!(pages.iter().all(|p| !p.partial));
}

#[test]
fn a_folder_named_in_another_encoding_does_not_hide_the_ones_beside_it() {
    let net = Library::new(
        vec![
            folder("1$4$A", b"radykalne wiadomo\xB6ci"),
            folder("1$4$B", b"kazik na \xAFywo - na \xBFywo, ale w studio"),
            folder("1$4$C", b"Tam.gdzie.ko\xF1czy.si\xEA.ulica"),
        ],
        &[],
    );
    let first = page(&net, &mini(false), None).unwrap();
    assert!(!first.partial && first.skipped == 0);
    // The walk reads the last folder it met first; the others wait.
    let cursor: Cursor = serde_json::from_str(first.next.as_deref().unwrap()).unwrap();
    let mut met: Vec<&str> = cursor.waiting.iter().chain(&cursor.current).map(|w| w.0.as_str()).collect();
    met.sort_unstable();
    assert_eq!(met, ["1$4$A", "1$4$B", "1$4$C"], "every folder is read");
}

#[test]
fn an_entry_that_cannot_be_read_is_left_out_alone_while_walking() {
    let entries: Vec<Vec<u8>> = (0..7).map(|i| song(&i.to_string(), format!("Song {i}").as_bytes(), b"Artist")).collect();
    let net = Library::new(entries, &[4]);
    let pages = sync(&net, &mini(false));
    let titles: Vec<&str> = pages.iter().flat_map(|p| &p.tracks).map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Song 0", "Song 1", "Song 2", "Song 3", "Song 5", "Song 6"], "only the unreadable one is missing");
    assert!(pages.iter().any(|p| p.partial), "the sync takes nothing out");
    assert!(pages.iter().all(|p| p.skipped == 0), "no container was left out");
    let asked = net.asked();
    assert!(asked.iter().all(|(action, _, _)| action == "Browse"));
    assert!(asked.iter().any(|(_, start, count)| (*start, *count) == (4, 1)), "the entry was asked alone: {asked:?}");
}

#[test]
fn an_unreadable_entry_does_not_turn_a_search_into_a_walk() {
    let entries: Vec<Vec<u8>> = (0..5).map(|i| song(&i.to_string(), format!("Song {i}").as_bytes(), b"Artist")).collect();
    let net = Library::new(entries, &[0]);
    let pages = sync(&net, &mini(true));
    let titles: Vec<&str> = pages.iter().flat_map(|p| &p.tracks).map(|t| t.title.as_str()).collect();
    assert_eq!(titles, ["Song 1", "Song 2", "Song 3", "Song 4"]);
    assert!(pages.iter().any(|p| p.partial));
    let asked = net.asked();
    assert!(asked.iter().all(|(action, _, _)| action == "Search"), "the sync kept searching: {asked:?}");
}
