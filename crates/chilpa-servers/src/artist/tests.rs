use super::*;
use crate::model::Client;
use crate::net::testing::Canned;

fn client() -> Client {
    Client { version: "0.1.6".into(), platform: "Linux".into(), device: "desk".into(), id: "4f1c9a0b2d3e4f50".into() }
}

#[test]
fn a_subsonic_server_finds_the_artist_by_name_and_reads_its_info() {
    let server = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
    let key = Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
    let search = br#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"artist":[
        {"id":"ar-2","name":"Aimer Tribute Band"},{"id":"ar-1","name":"aimer "}]}}}"#;
    let info = br#"{"subsonic-response":{"status":"ok","version":"1.16.1","artistInfo2":{
        "biography":"Aimer is a Japanese singer &amp; lyricist. <a target='_blank' href=\"https://www.last.fm/music/Aimer\" rel=\"nofollow\">Read more on Last.fm</a>",
        "lastFmUrl":"https://www.last.fm/music/Aimer",
        "similarArtist":[{"id":"ar-9","name":"Uru"},{"name":"LiSA"},{"name":"uru"},{"name":" "}]}}}"#;
    let net = Canned::new().answer(200, search).answer(200, info);
    let about = about(&net, &server, &key, "Aimer").unwrap().unwrap();
    assert_eq!(about.bio, "Aimer is a Japanese singer & lyricist.");
    assert_eq!(about.url, "https://www.last.fm/music/Aimer");
    assert_eq!(about.similar, ["Uru", "LiSA"], "once each, none blank, artists it does not hold too");
    let asked = net.asked();
    assert!(asked[0].url.contains("/rest/search3.view?") && asked[0].url.contains("&query=Aimer&artistCount=10&albumCount=0&songCount=0"), "{}", asked[0].url);
    assert!(asked[1].url.contains("/rest/getArtistInfo2.view?") && asked[1].url.contains("&id=ar-1&count=12&includeNotPresent=true"), "the one named exactly: {}", asked[1].url);
}

#[test]
fn a_subsonic_server_without_the_artist_or_the_call_knows_nothing() {
    let server = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
    let key = Credential::Password { user: "lab".into(), password: "pw".into(), legacy: false };
    let net = Canned::new()
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{"artist":[{"id":"x","name":"Someone Else"}]}}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"ok","version":"1.16.1","searchResult3":{}}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":0,"message":"unknown call"}}}"#)
        .answer(200, br#"{"subsonic-response":{"status":"failed","version":"1.16.1","error":{"code":40,"message":"wrong"}}}"#);
    assert_eq!(about(&net, &server, &key, "Aimer").unwrap(), None);
    assert_eq!(about(&net, &server, &key, "Aimer").unwrap(), None);
    assert_eq!(about(&net, &server, &key, "Aimer").unwrap(), None, "a server without search3");
    assert!(matches!(about(&net, &server, &key, "Aimer"), Err(Failure::Refused(_))), "the sign-in still says so");
    assert_eq!(net.asked().len(), 4, "nothing is asked of an artist not found");
}

#[test]
fn jellyfin_reads_the_artist_s_overview_and_its_similar_items() {
    let server = jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
    let key = Credential::Token { token: "t".into() };
    let found = br#"{"Items":[{"Id":"a9","Name":"Aimer Live","Type":"MusicArtist"},{"Id":"a1","Name":"Aimer","Type":"MusicArtist","Overview":"<p>Japanese singer.</p>"}],"TotalRecordCount":2}"#;
    let similar = br#"{"Items":[{"Id":"a2","Name":"Uru","Type":"MusicArtist"},{"Id":"a3","Name":"Eve","Type":"MusicArtist"}],"TotalRecordCount":2}"#;
    let net = Canned::new().answer(200, found).answer(200, similar);
    let about = about(&net, &server, &key, "Aimer").unwrap().unwrap();
    assert_eq!(about, About { bio: "Japanese singer.".into(), url: String::new(), similar: vec!["Uru".into(), "Eve".into()] });
    let asked = net.asked();
    assert_eq!(
        asked[0].url,
        "http://jf.lan:8096/Items?userId=u1&searchTerm=Aimer&IncludeItemTypes=MusicArtist&Recursive=true&Limit=10&Fields=Overview&EnableImages=false&EnableUserData=false"
    );
    assert_eq!(asked[1].url, "http://jf.lan:8096/Items/a1/Similar?userId=u1&limit=12");
}

#[test]
fn jellyfin_keeps_the_overview_when_its_similar_items_fail() {
    let server = jellyfin::server("http://jf.lan:8096", client(), Vec::new(), "u1");
    let key = Credential::Token { token: "t".into() };
    let net = Canned::new().answer(200, br#"{"Items":[{"Id":"a1","Name":"Aimer","Overview":"Japanese singer."}]}"#).answer(500, b"");
    assert_eq!(about(&net, &server, &key, "Aimer").unwrap().unwrap().bio, "Japanese singer.");
}

#[test]
fn plex_looks_in_each_chosen_library_and_reads_the_artist_s_metadata() {
    let server = plex::server("http://pms.lan:32400", client(), vec!["3".into(), "7".into()], Vec::new());
    let key = Credential::Plex { account: "a".into(), server: "s".into() };
    let none = br#"{"MediaContainer":{"size":0}}"#;
    let found = br#"{"MediaContainer":{"size":2,"Metadata":[{"ratingKey":"55","title":"Aimer & Friends"},{"ratingKey":"54","title":"Aimer"}]}}"#;
    let full = br#"{"MediaContainer":{"size":1,"Metadata":[{"ratingKey":"54","title":"Aimer","summary":"Japanese singer.","Similar":[{"id":1,"tag":"Uru"},{"id":2,"tag":"LiSA"}]}]}}"#;
    let net = Canned::new().answer(200, none).answer(200, found).answer(200, full);
    let about = about(&net, &server, &key, "Aimer").unwrap().unwrap();
    assert_eq!((about.bio.as_str(), about.similar.clone()), ("Japanese singer.", vec!["Uru".to_string(), "LiSA".to_string()]));
    let asked = net.asked();
    assert_eq!(asked[0].url, "http://pms.lan:32400/library/sections/3/all?type=8&title=Aimer");
    assert_eq!(asked[1].url, "http://pms.lan:32400/library/sections/7/all?type=8&title=Aimer");
    assert_eq!(asked[2].url, "http://pms.lan:32400/library/metadata/54");
    assert!(asked[0].headers.iter().any(|(name, value)| name == "X-Plex-Token" && value == "s"));
}

#[test]
fn a_media_server_and_a_blank_name_are_not_asked() {
    let server = crate::dlna::server("http://nas.lan:8200/desc.xml", client(), Vec::new(), Default::default());
    let net = Canned::new();
    assert_eq!(about(&net, &server, &Credential::Anonymous, "Aimer").unwrap(), None);
    let subsonic = subsonic::server("http://nd.lan:4533", client(), Vec::new(), Vec::new());
    assert_eq!(about(&net, &subsonic, &Credential::Anonymous, "  ").unwrap(), None);
    assert!(net.asked().is_empty());
    assert!(offered(Kind::Subsonic) && offered(Kind::Jellyfin) && offered(Kind::Plex) && !offered(Kind::Dlna));
}
