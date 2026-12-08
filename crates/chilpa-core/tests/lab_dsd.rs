//! Against a media server on the LAN: each URL in `CHILPA_DSD_LAB` (space
//! separated) is read by ranges and opened by its first bytes, as a
//! server's DSD track is. Ignored by default.

use chilpa_dsd::{Container, DsdSource};
use std::time::Instant;

#[test]
#[ignore = "needs DSD tracks on a media server named by CHILPA_DSD_LAB"]
fn dsd_tracks_on_a_media_server_open_by_their_first_bytes() {
    let Ok(urls) = std::env::var("CHILPA_DSD_LAB") else { return };
    for url in urls.split_whitespace() {
        let started = Instant::now();
        let mut media = chilpa_stream::Ranged::open(chilpa_core::RangedRequest { url: url.to_string(), headers: Vec::new() }).expect("the server answers");
        let length = media.len();
        let kind = media.content_type().map(str::to_string);
        let container = Container::of(&mut media).expect("the first bytes").expect("a DSD container");
        let mut reader: Box<dyn DsdSource> = container.read(Box::new(media)).expect("its header");
        let info = reader.info().clone();
        let first = reader.next_block().expect("a block").expect("audio");
        let landed = reader.seek(info.samples / 2).expect("a seek").expect("landed");
        let middle = reader.next_block().expect("a block after the seek").expect("audio");
        let busy = middle.iter().flatten().filter(|b| **b != 0x69 && **b != 0x96).count();
        // The last second, to the end: the last window is cut to the file.
        reader.seek(info.samples.saturating_sub(u64::from(info.dsd_rate_hz))).expect("a seek near the end");
        let mut tail = 0;
        while let Some(block) = reader.next_block().expect("a block of the last second") {
            tail += block[0].len();
        }
        println!(
            "{url}: {kind:?} {length} bytes, {container:?}, {} Hz x{}, {:.1} s, first block {} bytes a channel, seek landed at {:.1} s, {busy} non-idle bytes there, {tail} bytes a channel in the last second, {:.2} s",
            info.dsd_rate_hz,
            info.channels,
            info.seconds(),
            first[0].len(),
            landed as f64 / f64::from(info.dsd_rate_hz),
            started.elapsed().as_secs_f32()
        );
        assert_eq!(info.channels, 2);
        assert!(info.seconds() > 30.0, "a whole track");
        assert!(busy > 0, "music in the middle, not idle bits");
        assert!(tail as u64 >= u64::from(info.dsd_rate_hz) / 8 / 2, "the last second reads to the end");
    }
}
