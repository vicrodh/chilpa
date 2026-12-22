//! Lines that carry something private, every value invented. Each case names
//! what must not come out; the lines are said one after the other.

pub struct Case {
    pub name: &'static str,
    pub lines: &'static [&'static str],
    pub private: &'static [&'static str],
}

const fn case(name: &'static str, lines: &'static [&'static str], private: &'static [&'static str]) -> Case {
    Case { name, lines, private }
}

pub const CASES: &[Case] = &[
    // Keys, in every shape a program prints them.
    case("the greeting of a helper", &[r#"{"protocol": 1, "port": 40123, "key": "Zq8vT2mWc5RyLp0sXe7bNd4GhKj9UaFo3iQ1tVxMzBw"}"#], &["Zq8vT2mWc5RyLp0s", "MzBw"]),
    case("json without spaces", &[r#"{"protocol":1,"key":"Zq8vT2mWc5RyLp0sXe7bNd4GhKj9UaFo3iQ1tVxMzBw","port":40123}"#], &["Zq8vT2mWc5RyLp0s"]),
    case("escaped json", &[r#"reply "{\"port\":40123,\"key\":\"Zq8vT2mWc5RyLp0sXe7bNd4GhKj9UaFo3iQ1tVxMzBw\"}""#], &["Zq8vT2mWc5RyLp0s"]),
    case("a key after a colon", &["starting with key:Zq8vT2mWc5RyLp0sXe7b"], &["Zq8vT2mWc5RyLp0sXe7b"]),
    case("a key after an equals sign", &["starting key=Zq8vT2mW port=40123"], &["Zq8vT2mW"]),
    case("a short key in a list", &[r#"["ready","Zq8vT2mWc5Ry"]"#], &["Zq8vT2mWc5Ry"]),
    case("a python dict", &["config {'port': 40123, 'key': 'tr4v3s1a'}"], &["tr4v3s1a"]),
    case("a header", &["Authorization: Bearer q9Xv7Lr2Tz"], &["q9Xv7Lr2Tz"]),
    case("a header on two lines", &["Authorization:", "Bearer q9Xv7Lr2Tz"], &["q9Xv7Lr2Tz"]),
    case("a value on the next line", &["token=", "lowercasevalue"], &["lowercasevalue"]),
    case("an app header", &["X-App-Id: 798273057", "X-Session: q9Xv7Lr2Tz"], &["798273057", "q9Xv7Lr2Tz"]),
    case("cookies", &["Set-Cookie: sid=q9Xv7Lr2Tz; Path=/; HttpOnly"], &["q9Xv7Lr2Tz"]),
    case("a session in a jar", &["jar loaded sid=q9Xv7Lr2Tz uid=88123456"], &["q9Xv7Lr2Tz", "88123456"]),
    case("a jwt", &["claims eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJmaXh0dXJlIn0.c2lnbmF0dXJl"], &["eyJhbGciOiJIUzI1NiJ9", "eyJzdWIiOiJmaXh0dXJlIn0", "c2lnbmF0dXJl"]),
    case("a url with parameters", &["GET https://api.fixture.invalid/v1/file?user_id=88123456&sig=q9Xv7Lr2Tz failed"], &["fixture.invalid", "88123456", "q9Xv7Lr2Tz"]),
    case("parameters alone", &["query was user_id=88123456&request_sig=q9Xv7Lr2Tz&format=27"], &["88123456", "q9Xv7Lr2Tz"]),
    case("base64 of a login", &["login sent dXNlcjpwYXNzd29yZA=="], &["dXNlcjpwYXNzd29yZA"]),
    case("base64 with nothing around it", &["sent dXNlcjpwYXNz"], &["dXNlcjpwYXNz"]),
    case("a password in words", &["the password is correcthorse"], &["correcthorse"]),
    case("a password and a plain word", &["pwd=retry"], &["retry"]),
    case("a private key", &["-----BEGIN RSA PRIVATE KEY-----", "MIIfixturebodyone", "fixturebodytwo", "-----END RSA PRIVATE KEY-----"], &["MIIfixturebodyone", "fixturebodytwo"]),
    case("a key split by a zero width space", &["to\u{200b}ken=lowercasevalue"], &["lowercasevalue"]),
    case("a one time code", &["your verification code is 48213"], &["48213"]),
    case("a hexadecimal digest", &["digest 9f86d081884c7d65"], &["9f86d081884c7d65"]),
    // People.
    case("an address", &["signed in as ana.perez+music@fixture.invalid"], &["ana.perez", "fixture.invalid"]),
    case("an account name", &["user=anaperez plan=studio"], &["anaperez"]),
    case("an account name in words", &["logged in as Anaperez"], &["Anaperez"]),
    case("an account in json", &[r#"{"event":"login","user":{"id":88123456,"display_name":"Ana Perez"}}"#], &["88123456", "Ana Perez", "Perez"]),
    case("a user id", &["user_id: 4821"], &["4821"]),
    case("a uuid", &["device 3f2b8c1e-5d4a-4e6f-9a7b-0c1d2e3f4a5b ready"], &["3f2b8c1e", "0c1d2e3f4a5b"]),
    case("a uuid in json", &[r#"{"device":"3f2b8c1e-5d4a-4e6f-9a7b-0c1d2e3f4a5b"}"#], &["3f2b8c1e"]),
    // Places.
    case("a windows path with a space", &[r"cannot open C:\Users\Ana Perez\Music\Mi Disco\01 Cancion.flac"], &["Ana", "Perez", "Disco", "Cancion"]),
    case("a quoted windows path", &[r#"cannot open "C:\\Users\\Ana Perez\\Music""#], &["Ana", "Perez"]),
    case("a windows path that ends in a name", &[r"cannot open C:\Users\Ana Perez"], &["Ana", "Perez"]),
    case("a share", &[r"cannot open \\nas-ana\Musica de Ana\x.flac"], &["nas-ana", "Musica", "Ana"]),
    case("a linux path with accents", &["cannot open /home/josé núñez/Música/Disco Uno/x.flac: No such file"], &["josé", "núñez", "Música", "Disco"]),
    case("a mac path", &["cannot open /Users/Ana Perez/Library/Application Support/x"], &["Ana", "Perez"]),
    case("a home path", &["cannot open ~/Ana Perez/x.flac"], &["Ana", "Perez"]),
    case("a path glued to a label", &["profile=/home/anaperez/.config/x"], &["anaperez"]),
    case("an address with a port", &["refused by 192.168.7.41:8096"], &["192.168.7.41"]),
    case("an address inside json", &[r#"{"host":"192.168.7.41","port":80}"#], &["192.168.7.41"]),
    case("an address after an equals sign", &["host=192.168.7.41, retrying"], &["192.168.7.41"]),
    case("an ipv6 address", &["refused by 2001:db8:85a3::8a2e:370:7334"], &["2001:db8", "7334"]),
    case("an ipv6 address with a port", &["refused by [2001:db8:85a3::8a2e:370:7334]:8096"], &["2001:db8", "7334"]),
    case("an ipv6 address with a zone", &["refused by fe80::1ff:fe23:4567:890a%eth0"], &["fe80", "890a"]),
    case("a hardware address", &["found 3c:22:fb:9a:10:7e"], &["3c:22:fb"]),
    case("a computer on the network", &["refused by ana-laptop.local:8096"], &["ana-laptop"]),
];

/// What only a plugin says: numbers and names that nothing beside them
/// explains. In Chilpa's own lines the same numbers are its own.
#[allow(dead_code)]
pub const FROM_A_PLUGIN: &[Case] = &[
    case("4821 alone", &[r#"user 4821 logged in"#], &["4821"]),
    case("48213 alone", &[r#"account #48213 expired"#], &["48213"]),
    case("88123456 alone", &[r#"account mismatch expected=88123456 actual=99123456"#], &["88123456"]),
    case("99887766 alone", &[r#"{"event":"account_mismatch","expected":88123456,"received":99887766}"#], &["99887766"]),
    case("5512345678 alone", &[r#"sent_to=5512345678"#], &["5512345678"]),
    case("48213 alone", &[r#"enter code 48213 to sign in"#], &["48213"]),
    case("4821 alone", &[r#"pairing code 4821"#], &["4821"]),
    case("482 alone", &[r#"auth code: 482"#], &["482"]),
    case("48213 alone", &[r#"session number: 48213"#], &["48213"]),
    case("retry alone", &[r#"password sent: retry"#], &["retry"]),
    case("104 alone", &[r#"key bytes: [104, 117, 110, 116]"#], &["104"]),
    case("612 alone", &[r#"call 612.345.678"#], &["612"]),
    case("123 alone", &[r#"user 88,123,456 loaded"#], &["123"]),
    case("5678 alone", &[r#"number 1234:5678:9012"#], &["5678"]),
    case("1234 alone", &[r#"phone: 55, 1234, 5678"#], &["1234"]),
    case("4822 alone", &[r#"user_ids: [4821, 4822]"#], &["4822"]),
    case("4822 alone", &[r#"ids=4821;4822"#], &["4822"]),
    case("1987 alone", &[r#"born 14 January 1987"#], &["1987"]),
    case("1987 alone", &[r#"{"date_of_birth":{"day":14,"month":3,"year":1987}}"#], &["1987"]),
    case("19.432 alone", &[r#"{"latitude": 19.432, "longitude": -99.133}"#], &["19.432"]),
    case("99.133 alone", &[r#"{"latitude": 19.432, "longitude": -99.133}"#], &["99.133"]),
    case("90210 alone", &[r#"{"country":"US","zip":"90210"}"#], &["90210"]),
    case("4242 alone", &[r#"payment card ending in 4242"#], &["4242"]),
    case("4821 alone", &[r#"clave: 4821"#], &["4821"]),
    case("4821 alone", &[r#"Passwort: 4821"#], &["4821"]),
    case("482 alone", &[r#"pin 482"#], &["482"]),
    case("482 alone", &[r#"cvv 482"#], &["482"]),
    case("1987 alone", &[r#"1987-03-14 is the date"#], &["1987"]),
    case("Max alone", &[r#"logged in as Max"#], &["Max"]),
    case("Max alone", &[r#"hello Max"#], &["Max"]),
    case("music_library alone", &[r#"user music_library signed in"#], &["music_library"]),
    case("48217 alone", &[r#"signed in as user 48217"#], &["48217"]),
    case("88123456 alone", &[r#"subscription 88123456s old"#], &["88123456"]),
    case("4821 alone", &[r#"password 4821 ms"#], &["4821"]),
    case("a pin on the next line", &["PIN:", "4821"], &["4821"]),
    case("a failed conversion", &["FromUtf8Error { bytes: [104, 117, 110, 116, 101, 114, 50, 255], error: Utf8Error { valid_up_to: 7 } }"], &["104", "117"]),
    // Ordinary words and short numbers, which nothing around them explains.
    case("a name in words", &["login failed for player123"], &["player123"]),
    case("a password in a call", &["login('ana', 'music99')"], &["music99", "ana'"]),
    case("a first name", &[r#"{"first_name": "Will", "ok": true}"#], &["Will"]),
    case("a card's code", &["cvv code: 482", "code=482"], &["482"]),
    case("a code with an underscore", &["verification_code=1103"], &["1103"]),
    case("a password after an empty line", &["Password:", "", "music99"], &["music99"]),
];
