use chilpa_cast::{media_server::{ExternalAsset, RangeSource}, Error, Metadata};
use std::{io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::Arc, time::Duration};

pub(super) struct Presentation {
    pub playback: Option<Arc<dyn chilpa_core::playback_events::Observer>>,
    pub artwork: Option<PathBuf>, pub bits: Option<u8>, pub rate: Option<u32>,
    /// The DSD bits travel in another container than the track's own.
    pub repackaged: bool,
}
struct FileSource(PathBuf);
impl RangeSource for FileSource {
    fn open(&self, start: u64, length: u64) -> io::Result<Box<dyn Read + Send>> {
        let mut file = std::fs::File::open(&self.0)?; file.seek(SeekFrom::Start(start))?;
        Ok(Box::new(file.take(length)))
    }
}
// Each reader owns its position. The shared open handle pins the verified
// bytes, and only a bounded read holds its lock across concurrent ranges.
struct OpenFile {file:Arc<std::sync::Mutex<std::fs::File>>,lease:Arc<dyn Send+Sync>}
struct FileReader {file:Arc<std::sync::Mutex<std::fs::File>>,_lease:Arc<dyn Send+Sync>,position:u64,left:u64}
impl Read for FileReader {
    fn read(&mut self, output:&mut [u8]) -> io::Result<usize> {
        let amount=output.len().min(self.left.min(64*1024) as usize);
        if amount==0 {return Ok(0);}
        let mut file=self.file.lock().unwrap_or_else(|error| error.into_inner());
        file.seek(SeekFrom::Start(self.position))?;
        let count=file.read(&mut output[..amount])?;
        self.position+=count as u64;self.left-=count as u64;
        Ok(count)
    }
}
impl RangeSource for OpenFile {
    fn open(&self,start:u64,length:u64) -> io::Result<Box<dyn Read+Send>> {
        Ok(Box::new(FileReader {file:self.file.clone(),_lease:self.lease.clone(),position:start,left:length}))
    }
}
#[derive(Clone)]
struct ServerSource { request: chilpa_core::RangedRequest, length: u64 }
impl ServerSource {
    fn fetch(&self, start: u64, length: u64) -> io::Result<Vec<u8>> {
        // Some media servers read `bytes=0-0` as "from 0 to the end" and send
        // the whole file: the first byte alone is asked as the first two.
        let asked = if start == 0 && length == 1 && self.length > 1 { 2 } else { length };
        let mut headers = self.request.headers.clone();
        headers.push(("Range".into(), format!("bytes={start}-{}", start + asked - 1)));
        headers.push(("Accept-Encoding".into(), "identity".into()));
        let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &self.request.url, headers: &headers, body: None, timeout: Duration::from_secs(20), max_bytes: asked as usize }).map_err(|_| io::Error::other(Error::Asset))?;
        let expected = format!("bytes {start}-{}/{}", start + asked - 1, self.length);
        if reply.status != 206 || reply.body.len() as u64 != asked || !reply.headers.iter().any(|(k,v)| k.eq_ignore_ascii_case("content-range") && v == &expected) { return Err(io::Error::other(Error::Asset)); }
        let mut body = reply.body;
        body.truncate(length as usize);
        Ok(body)
    }
}
struct ServerReader { source: ServerSource, next: u64, left: u64, buffer: io::Cursor<Vec<u8>> }
impl Read for ServerReader {
    fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
        if output.is_empty() { return Ok(0); }
        if self.buffer.position() as usize == self.buffer.get_ref().len() && self.left > 0 {
            let amount = self.left.min(256 * 1024);
            self.buffer = io::Cursor::new(self.source.fetch(self.next, amount)?);
            self.next += amount; self.left -= amount;
        }
        self.buffer.read(output)
    }
}
impl RangeSource for ServerSource {
    fn open(&self, start: u64, length: u64) -> io::Result<Box<dyn Read + Send>> {
        Ok(Box::new(ServerReader { source: self.clone(), next: start, left: length, buffer: io::Cursor::new(Vec::new()) }))
    }
}
/// A DSD track laid out as DSF on the way out.
struct Repackaged(chilpa_core::dsf_stream::DsfStream);
impl RangeSource for Repackaged {
    fn open(&self, start: u64, length: u64) -> io::Result<Box<dyn Read + Send>> { self.0.read(start, length) }
}
fn mime(extension: &str) -> &'static str {
    match extension.to_ascii_lowercase().as_str() {
        "flac" => "audio/flac", "mp3" => "audio/mpeg", "m4a" | "alac" | "mp4" => "audio/mp4",
        "aac" => "audio/aac", "wav" => "audio/wav", "ogg" | "oga" => "audio/ogg", "opus" => "audio/opus",
        "aif" | "aiff" => "audio/aiff", "dsf" => "audio/x-dsf", "dff" => "audio/x-dff", "ape" => "audio/x-ape",
        _ => "application/octet-stream",
    }
}
/// The length of a file on a server, from a ranged request for its first
/// two bytes: some media servers read `bytes=0-0` as the whole file. A file
/// of one byte answers with that one.
fn remote_length(request: &chilpa_core::RangedRequest) -> Result<u64, Error> {
    let mut headers = request.headers.clone();
    headers.push(("Range".into(), "bytes=0-1".into())); headers.push(("Accept-Encoding".into(), "identity".into()));
    let reply = chilpa_core::call_server(&chilpa_core::Call { method: "GET", url: &request.url, headers: &headers, body: None, timeout: Duration::from_secs(20), max_bytes: 2 }).map_err(|_| Error::Asset)?;
    let (end, length) = reply.headers.iter().find(|(k,_)| k.eq_ignore_ascii_case("content-range")).and_then(|(_,v)| v.strip_prefix("bytes 0-")).and_then(|v| v.split_once('/')).and_then(|(end, length)| Some((end.parse::<u64>().ok()?, length.parse::<u64>().ok()?))).ok_or(Error::Asset)?;
    if reply.status != 206 || end > 1 || end >= length || reply.body.len() as u64 != end + 1 { return Err(Error::Asset); }
    Ok(length)
}
/// What a renderer shows of a remote track, as its opener describes it.
pub(super) fn presented(described: chilpa_core::remote::Described, playback: Option<Arc<dyn chilpa_core::playback_events::Observer>>) -> (Metadata, Presentation) {
    let metadata = Metadata { title: described.tags.title.clone().unwrap_or_default(), artist: described.tags.artist_line(), album: described.tags.album.unwrap_or_default(), duration: described.duration.as_secs_f64(), artwork: String::new() };
    (metadata, Presentation { playback, artwork: described.artwork, bits: None, rate: None, repackaged: false })
}
pub(super) fn resolve(path: &str) -> Result<(ExternalAsset, Metadata, Presentation), Error> {
    if let Some(entry) = chilpa_models::RemoteEntry::parse(path) {
        let (located, described) = crate::servers::convert::as_originals(|| chilpa_core::remote::external(&entry)).map_err(|_| Error::Asset)?;
        let mime = located.mime.clone().unwrap_or_else(|| mime(located.extension.as_deref().unwrap_or_default()).to_string());
        let (metadata, presentation) = presented(described, located.playback);
        if let chilpa_core::remote::Media::File {file,lease}=located.media {
            let length=file.metadata().map_err(|_| Error::Asset)?.len();
            return Ok((ExternalAsset {length,mime,source:Arc::new(OpenFile {file:Arc::new(std::sync::Mutex::new(file)),lease})},metadata,presentation));
        }
        let chilpa_core::remote::Media::Remote(request)=located.media else {return Err(Error::Asset)};
        let length = remote_length(&request)?;
        return Ok((ExternalAsset { length, mime, source: Arc::new(ServerSource { request, length }) }, metadata, presentation));
    }
    let path = Path::new(path);
    // A track of a CUE sheet is a range of a file that is not its own: the
    // renderer would get the whole file as one track, and Chilpa sends no
    // decoded audio. Said, not done wrong.
    if chilpa_core::cue_tracks::parse(path).is_some() { return Err(Error::Part); }
    // A track inside a disc image is no file a renderer can fetch: it goes
    // out as DSF, the same DSD bits repackaged.
    if let Some((image, _)) = chilpa_core::sacd_tracks::parse(path) {
        let stream = chilpa_core::dsf_stream::DsfStream::open(path).map_err(|_| Error::Asset)?;
        let tags = stream.tags().cloned().unwrap_or_default();
        let metadata = Metadata { title: tags.title.clone().unwrap_or_default(), artist: tags.artist_line(), album: tags.album.clone().unwrap_or_default(), duration: stream.seconds(), artwork: String::new() };
        let presentation = Presentation { playback: None, artwork: chilpa_tags::artwork_for(&image, &chilpa_core::artwork_cache()), bits: Some(1), rate: Some(stream.rate_hz()), repackaged: true };
        return Ok((ExternalAsset { length: stream.length(), mime: "audio/x-dsf".into(), source: Arc::new(Repackaged(stream)) }, metadata, presentation));
    }
    let mime = mime(path.extension().and_then(|s| s.to_str()).unwrap_or_default());
    let info = std::fs::metadata(path).map_err(|_| Error::Asset)?;
    if !info.is_file() || info.len() == 0 { return Err(Error::Asset); }
    let tags = chilpa_tags::read(path).ok();
    let metadata = Metadata {
        title: tags.as_ref().and_then(|t| t.tags.title.clone()).unwrap_or_else(|| path.file_stem().unwrap_or_default().to_string_lossy().into()),
        artist: tags.as_ref().map(|t| t.tags.artist_line()).unwrap_or_default(),
        album: tags.as_ref().and_then(|t| t.tags.album.clone()).unwrap_or_default(), duration: tags.as_ref().map(|t| t.duration.as_secs_f64()).unwrap_or_default(), artwork: String::new(),
    };
    let presentation = Presentation {
        playback: None,
        artwork: chilpa_tags::artwork_for(path, &chilpa_core::artwork_cache()),
        bits: tags.as_ref().and_then(|t| t.bit_depth), rate: tags.as_ref().and_then(|t| t.sample_rate_hz),
        repackaged: false,
    };
    // A DSDIFF goes out as DSF too, which more renderers read, one that
    // carries DST decoded first. One DSF cannot state (its layout or rate)
    // goes out as it is.
    if mime == "audio/x-dff" {
        if let Ok(stream) = chilpa_core::dsf_stream::DsfStream::open(path) {
            let presentation = Presentation { bits: Some(1), rate: Some(stream.rate_hz()), repackaged: true, ..presentation };
            return Ok((ExternalAsset { length: stream.length(), mime: "audio/x-dsf".into(), source: Arc::new(Repackaged(stream)) }, metadata, presentation));
        }
    }
    Ok((ExternalAsset { length: info.len(), mime: mime.into(), source: Arc::new(FileSource(path.into())) }, metadata, presentation))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A two-track SACD image, laid out as `chilpa-core`'s own SACD tests
    /// lay it out.
    fn sacd_image(name: &str) -> PathBuf {
        const SECTOR: usize = 2048;
        const AREA: u32 = 540;
        const AUDIO_START: u32 = 550;
        const AUDIO_END: u32 = 569;
        const SECOND: usize = 8 + 255 * 4;
        fn sector(img: &mut [u8], lsn: u32) -> &mut [u8] { let at = lsn as usize * SECTOR; &mut img[at..at + SECTOR] }
        let mut img = vec![0u8; 600 * SECTOR];
        let m = sector(&mut img, 510);
        m[..8].copy_from_slice(b"SACDMTOC"); m[8] = 1; m[9] = 20;
        m[0x40..0x44].copy_from_slice(&AREA.to_be_bytes()); m[0x54..0x56].copy_from_slice(&5u16.to_be_bytes()); m[0x80] = 1; m[0x8a] = 2;
        let t = sector(&mut img, 511);
        t[..8].copy_from_slice(b"SACDText");
        t[0x10..0x12].copy_from_slice(&0x40u16.to_be_bytes()); t[0x12..0x14].copy_from_slice(&0x80u16.to_be_bytes());
        t[0x40..0x40 + 18].copy_from_slice(b"Agents Of Fortune\0");
        let a = sector(&mut img, AREA);
        a[..8].copy_from_slice(b"TWOCHTOC"); a[0x14] = 4; a[0x15] = 2; a[0x20] = 2; a[0x41] = 2; a[0x45] = 2;
        a[0x48..0x4c].copy_from_slice(&AUDIO_START.to_be_bytes()); a[0x4c..0x50].copy_from_slice(&AUDIO_END.to_be_bytes());
        a[0x5a] = 2; a[0x80..0x82].copy_from_slice(&3u16.to_be_bytes());
        let t1 = sector(&mut img, AREA + 1);
        t1[..8].copy_from_slice(b"SACDTRL1");
        t1[8..12].copy_from_slice(&AUDIO_START.to_be_bytes()); t1[12..16].copy_from_slice(&(AUDIO_START + 10).to_be_bytes());
        t1[SECOND..SECOND + 4].copy_from_slice(&10u32.to_be_bytes()); t1[SECOND + 4..SECOND + 8].copy_from_slice(&10u32.to_be_bytes());
        let t2 = sector(&mut img, AREA + 2);
        t2[..8].copy_from_slice(b"SACDTRL2"); t2[12..16].copy_from_slice(&[0, 1, 0, 0]);
        t2[SECOND..SECOND + 4].copy_from_slice(&[0, 0, 2, 0]); t2[SECOND + 4..SECOND + 8].copy_from_slice(&[0, 0, 2, 0]);
        let b = sector(&mut img, AREA + 3);
        b[..8].copy_from_slice(b"SACDTTxt");
        b[8..10].copy_from_slice(&(SECTOR as u16 + 0x20).to_be_bytes()); b[10..12].copy_from_slice(&(SECTOR as u16 + 0x80).to_be_bytes());
        let b = sector(&mut img, AREA + 4);
        b[0x20] = 1; b[0x24] = 1; b[0x26..0x26 + 30].copy_from_slice(b"This Ain't The Summer Of Love\0");
        b[0x80] = 1; b[0x84] = 1; b[0x86..0x86 + 17].copy_from_slice(b"True Confessions\0");
        for (i, lsn) in (AUDIO_START..=AUDIO_END).enumerate() {
            let s = sector(&mut img, lsn);
            s[0] = (1 << 5) | (1 << 2);
            let w: u16 = 0x8000 | (2 << 11) | (SECTOR - 6) as u16;
            s[1..3].copy_from_slice(&w.to_be_bytes());
            s[4] = (i / 75) as u8; s[5] = (i % 75) as u8;
            s[6..].fill(0x69);
        }
        let path = std::env::temp_dir().join(format!("chilpa-cast-asset-{name}.iso"));
        std::fs::write(&path, img).unwrap();
        path
    }

    /// A two-channel DSDIFF; `compression` is what CMPR says.
    fn dff(name: &str, compression: &[u8; 4]) -> PathBuf {
        fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
            let mut out = id.to_vec();
            out.extend_from_slice(&(payload.len() as u64).to_be_bytes());
            out.extend_from_slice(payload);
            if payload.len() % 2 == 1 { out.push(0); }
            out
        }
        let mut prop = b"SND ".to_vec();
        prop.extend(chunk(b"FS  ", &2_822_400u32.to_be_bytes()));
        let mut channels = 2u16.to_be_bytes().to_vec();
        channels.extend_from_slice(b"SLFTSRGT");
        prop.extend(chunk(b"CHNL", &channels));
        let mut compression_chunk = compression.to_vec();
        compression_chunk.push(3);
        compression_chunk.extend_from_slice(b"raw");
        prop.extend(chunk(b"CMPR", &compression_chunk));
        let mut form = b"DSD ".to_vec();
        form.extend(chunk(b"FVER", &0x0105_0000u32.to_be_bytes()));
        form.extend(chunk(b"PROP", &prop));
        if compression == b"DST " {
            // Four frames that are not coded: a first byte of zero, then the
            // DSD of 1/75 of a second as it plays.
            let mut count = 4u32.to_be_bytes().to_vec();
            count.extend_from_slice(&75u16.to_be_bytes());
            let mut audio = chunk(b"FRTE", &count);
            for _ in 0..4 { audio.extend(chunk(b"DSTF", &[&[0u8][..], &vec![0x69; 9408]].concat())); }
            form.extend(chunk(b"DST ", &audio));
        } else {
            form.extend(chunk(b"DSD ", &vec![0x69; 2 * 9000]));
        }
        let path = std::env::temp_dir().join(format!("chilpa-cast-asset-{name}.dff"));
        std::fs::write(&path, chunk(b"FRM8", &form)).unwrap();
        path
    }

    /// One GET of `url` on a connection of its own: status line and headers,
    /// and the body.
    fn get(url: &str) -> (String, Vec<u8>) {
        use std::io::Write;
        let rest = url.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_at(rest.find('/').unwrap());
        let mut socket = std::net::TcpStream::connect(host).unwrap();
        socket.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        write!(socket, "GET {path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
        let mut answer = Vec::new();
        socket.read_to_end(&mut answer).unwrap();
        let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap() + 4;
        (String::from_utf8_lossy(&answer[..split]).into_owned(), answer[split..].to_vec())
    }
    fn field<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
        headers.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.trim())
    }
    /// Publishes `asset` and checks that the address, the HTTP answer and the
    /// DIDL a renderer gets all name the same format; gives back the body.
    fn served(asset: ExternalAsset, format: &str) -> Vec<u8> {
        let mime = asset.mime.clone();
        let server = chilpa_cast::media_server::MediaServer::start("127.0.0.1:9".parse().unwrap()).unwrap();
        let url = server.publish(asset).unwrap();
        assert!(url.ends_with(&format!(".{format}")), "{url}");
        assert_eq!(chilpa_cast::media_server::extension(&mime), Some(format));
        let (headers, body) = get(&url);
        assert!(headers.starts_with("HTTP/1.1 200"), "{headers}");
        assert_eq!(field(&headers, "Content-Type"), Some(mime.as_str()));
        assert_eq!(field(&headers, "contentFeatures.dlna.org"), Some(chilpa_cast::CONTENT_FEATURES));
        assert_eq!(field(&headers, "Content-Length"), Some(body.len().to_string().as_str()));
        let didl = chilpa_cast::dlna::device::build_didl_metadata(&url, &chilpa_cast::dlna::device::DlnaMetadata::default(), &mime);
        assert!(didl.contains(&format!(r#"protocolInfo="http-get:*:{mime}:{}">{url}</res>"#, chilpa_cast::CONTENT_FEATURES)), "{didl}");
        body
    }

    /// A media server for one file, answering ranges. `whole_for_zero` reads
    /// a range that ends at byte 0 as one that runs to the end of the file,
    /// as MiniDLNA 1.3.3 does; otherwise it answers as RFC 9110 says.
    fn ranged_server(file: Vec<u8>, whole_for_zero: bool) -> String {
        use std::io::Write;
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/MediaItems/876.flac", listener.local_addr().unwrap());
        std::thread::spawn(move || for stream in listener.incoming() {
            let Ok(mut stream) = stream else { break };
            let mut head = Vec::new();
            let mut byte = [0u8; 1];
            while !head.ends_with(b"\r\n\r\n") { if stream.read(&mut byte).unwrap_or(0) == 0 { break; } head.push(byte[0]); }
            let head = String::from_utf8_lossy(&head).to_ascii_lowercase();
            let asked = head.lines().find_map(|l| l.strip_prefix("range: bytes=")).and_then(|r| r.trim().split_once('-'))
                .and_then(|(a, b)| Some((a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)));
            let last = file.len() as u64 - 1;
            let (start, end) = match asked { Some((a, 0)) if whole_for_zero => (a, last), Some((a, b)) => (a, b.min(last)), None => (0, last) };
            let body = &file[start as usize..=end as usize];
            let _ = write!(stream, "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{}\r\nAccept-Ranges: bytes\r\nConnection: close\r\n\r\n", body.len(), file.len());
            let _ = stream.write_all(body);
        });
        url
    }

    #[test]
    fn a_media_server_that_sends_the_whole_file_for_byte_zero_is_still_read_by_ranges() {
        let file: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        for whole_for_zero in [true, false] {
            let request = chilpa_core::RangedRequest { url: ranged_server(file.clone(), whole_for_zero), headers: Vec::new() };
            assert!(remote_length(&request) == Ok(file.len() as u64), "the length is known (whole_for_zero={whole_for_zero})");
            let source = ServerSource { request, length: file.len() as u64 };
            let mut first = Vec::new();
            source.open(0, 1).unwrap().read_to_end(&mut first).unwrap();
            assert_eq!(first, &file[..1], "a renderer asking for byte 0 alone gets it (whole_for_zero={whole_for_zero})");
            let mut tail = Vec::new();
            source.open(4990, 10).unwrap().read_to_end(&mut tail).unwrap();
            assert_eq!(tail, &file[4990..]);
        }
    }

    #[test]
    fn a_flac_goes_out_byte_for_byte_with_its_format_named() {
        // A real FLAC: two channels, 16 bits, 44.1 kHz.
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("../chilpa-decode/tests/fixtures/offline/silence.flac");
        let original = std::fs::read(&fixture).unwrap();
        let (asset, _, presentation) = resolve(fixture.to_str().unwrap()).unwrap_or_else(|_| panic!("a FLAC resolves"));
        assert_eq!((asset.mime.as_str(), asset.length), ("audio/flac", original.len() as u64));
        assert!(!presentation.repackaged);
        assert_eq!(served(asset, "flac"), original, "the bytes the file holds, untouched");
    }

    #[test]
    fn a_dsdiff_goes_out_as_dsf_and_a_dsf_as_it_is_both_named_dsf() {
        let plain = dff("named", b"DSD ");
        let (asset, _, presentation) = resolve(plain.to_str().unwrap()).unwrap_or_else(|_| panic!("a DSDIFF resolves"));
        assert!(presentation.repackaged);
        let length = asset.length;
        let laid_out = served(asset, "dsf");
        assert_eq!((laid_out.len() as u64, &laid_out[..4]), (length, &b"DSD "[..]));
        let native = std::env::temp_dir().join("chilpa-cast-asset-native.dsf");
        std::fs::write(&native, &laid_out).unwrap();
        let (asset, _, presentation) = resolve(native.to_str().unwrap()).unwrap_or_else(|_| panic!("a DSF resolves"));
        assert_eq!(asset.mime, "audio/x-dsf");
        assert!(!presentation.repackaged, "a DSF goes out as it is");
        assert_eq!(served(asset, "dsf"), laid_out);
        for p in [plain, native] { let _ = std::fs::remove_file(p); }
    }

    #[test]
    fn a_dsdiff_is_cast_as_dsf_also_when_it_carries_dst() {
        let plain = dff("plain", b"DSD ");
        let (asset, _, presentation) = resolve(plain.to_str().unwrap()).unwrap_or_else(|_| panic!("a DSDIFF resolves"));
        assert_eq!(asset.mime, "audio/x-dsf");
        assert_eq!(asset.length, chilpa_core::dsf_stream::DsfStream::open(&plain).unwrap().length());
        assert!(presentation.repackaged);
        let dst = dff("dst", b"DST ");
        let (asset, metadata, presentation) = resolve(dst.to_str().unwrap()).unwrap_or_else(|_| panic!("a DST DSDIFF resolves"));
        assert_eq!(asset.mime, "audio/x-dsf", "it goes out decoded, as a disc track does");
        assert_eq!(asset.length, chilpa_core::dsf_stream::DsfStream::open(&dst).unwrap().length());
        assert!(presentation.repackaged);
        assert_eq!((presentation.bits, presentation.rate), (Some(1), Some(2_822_400)));
        assert!((metadata.duration - 4.0 / 75.0).abs() < 1e-9, "the length is the frames', not the chunk's: {}", metadata.duration);
        let mut head = Vec::new();
        asset.source.open(0, 4).unwrap().read_to_end(&mut head).unwrap();
        assert_eq!(head, b"DSD ");
        for p in [plain, dst] { let _ = std::fs::remove_file(p); }
    }

    #[test]
    fn a_track_of_a_cue_sheet_is_refused_with_its_own_message_and_never_sent_whole() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("image.flac"), b"not really audio").unwrap();
        let sheet = dir.path().join("image.cue");
        std::fs::write(&sheet, "FILE \"image.flac\" WAVE\n TRACK 01 AUDIO\n  INDEX 01 00:00:00\n").unwrap();
        let track = chilpa_core::cue_tracks::path_of(&sheet, 1);
        assert!(matches!(resolve(&track.display().to_string()), Err(Error::Part)));
        assert!(!Error::Part.to_string().is_empty());
    }

    #[test]
    fn a_track_inside_a_disc_image_is_cast_as_dsf() {
        let iso = sacd_image("disc-track");
        let track = format!("sacd:{}#2", iso.display());
        // Before, this was Error::Asset: a disc track is no file to serve.
        let (asset, metadata, presentation) = resolve(&track).unwrap_or_else(|_| panic!("a disc track resolves"));
        assert_eq!(asset.mime, "audio/x-dsf");
        assert_eq!(asset.length, chilpa_core::dsf_stream::DsfStream::open(Path::new(&track)).unwrap().length());
        assert_eq!((metadata.title.as_str(), metadata.album.as_str()), ("True Confessions", "Agents Of Fortune"));
        assert!(metadata.duration > 0.0);
        assert!(presentation.repackaged);
        assert_eq!((presentation.bits, presentation.rate), (Some(1), Some(2_822_400)));
        let mut head = Vec::new();
        asset.source.open(0, 4).unwrap().read_to_end(&mut head).unwrap();
        assert_eq!(head, b"DSD ");
        let mut tail = Vec::new();
        asset.source.open(asset.length - 16, 16).unwrap().read_to_end(&mut tail).unwrap();
        assert_eq!(tail.len(), 16, "the last bytes of the file read on their own");
        let _ = std::fs::remove_file(iso);
    }
}
