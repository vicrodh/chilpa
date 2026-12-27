//! What the decoder is given, out of small videos made here.
use crate::tape::Tape;
use std::io::Cursor;

fn boxed(name: &[u8; 4], body: &[u8]) -> Vec<u8> {
    [&(body.len() as u32 + 8).to_be_bytes(), name.as_slice(), body].concat()
}

fn table(name: &[u8; 4], count: u32, rows: &[u32]) -> Vec<u8> {
    let words = [0, count].into_iter().chain(rows.iter().copied());
    boxed(name, &words.flat_map(u32::to_be_bytes).collect::<Vec<_>>())
}

struct Made {
    /// Each picture as the file has it: its units, with their lengths.
    pictures: Vec<Vec<u8>>,
    /// Pairs of how many and how long, in a scale of 1,000 a second.
    lasts: Vec<u32>,
    /// Pairs of how many and how much later each is shown.
    later: Vec<u32>,
    /// Rows of the first chunk, pictures in each and which description.
    chunks: Vec<u32>,
    in_chunk: usize,
}

fn unit(bytes: &[u8]) -> Vec<u8> {
    [&(bytes.len() as u32).to_be_bytes(), bytes].concat()
}

fn three() -> Made {
    Made {
        pictures: vec![unit(&[0x65, 1, 1]), unit(&[0x41, 2]), [unit(&[0x06, 9]), unit(&[0x41, 3, 3, 3])].concat()],
        lasts: vec![3, 40],
        later: vec![],
        chunks: vec![1, 3, 1],
        in_chunk: 3,
    }
}

impl Made {
    fn file(&self) -> Vec<u8> {
        let head = boxed(b"ftyp", b"isom0000");
        let mut at = head.len() as u32 + 8;
        let mut starts = Vec::new();
        for chunk in self.pictures.chunks(self.in_chunk) {
            starts.push(at);
            at += chunk.iter().map(|one| one.len() as u32).sum::<u32>();
        }
        let sizes: Vec<u32> = std::iter::once(self.pictures.len() as u32).chain(self.pictures.iter().map(|one| one.len() as u32)).collect();
        let mut entry = vec![0u8; 78];
        entry[24..26].copy_from_slice(&64u16.to_be_bytes());
        entry[26..28].copy_from_slice(&64u16.to_be_bytes());
        let setup = [1, 100, 0, 40, 0xff, 0xe1, 0, 2, 0x67, 7, 1, 0, 2, 0x68, 8];
        let mut tables = vec![
            boxed(b"stsd", &[vec![0u8; 8], boxed(b"avc1", &[entry, boxed(b"avcC", &setup)].concat())].concat()),
            table(b"stts", self.lasts.len() as u32 / 2, &self.lasts),
            table(b"stsc", self.chunks.len() as u32 / 3, &self.chunks),
            table(b"stsz", 0, &sizes),
            table(b"stco", starts.len() as u32, &starts),
        ];
        if !self.later.is_empty() {
            tables.push(table(b"ctts", self.later.len() as u32 / 2, &self.later));
        }
        let mut handled = vec![0u8; 24];
        handled[8..12].copy_from_slice(b"vide");
        let mut timed = vec![0u8; 24];
        timed[12..16].copy_from_slice(&1_000u32.to_be_bytes());
        let media = [boxed(b"mdhd", &timed), boxed(b"hdlr", &handled), boxed(b"minf", &boxed(b"stbl", &tables.concat()))].concat();
        [head, boxed(b"mdat", &self.pictures.concat()), boxed(b"moov", &boxed(b"trak", &boxed(b"mdia", &media)))].concat()
    }

    fn tape(&self) -> Option<Tape<Cursor<Vec<u8>>>> {
        let file = self.file();
        let length = file.len() as u64;
        Tape::open(Cursor::new(file), length)
    }
}

#[test]
fn each_picture_is_read_as_the_decoder_takes_it() {
    let mut tape = three().tape().unwrap();
    let mut read = Vec::new();
    assert_eq!(tape.len(), 3);
    // What sets the decoder up goes before the first, at every turn.
    for _ in 0..2 {
        assert!(tape.read(0, &mut read));
        assert_eq!(read, [0, 0, 0, 1, 0x67, 7, 0, 0, 0, 1, 0x68, 8, 0, 0, 0, 1, 0x65, 1, 1]);
    }
    assert!(tape.read(1, &mut read));
    assert_eq!(read, [0, 0, 0, 1, 0x41, 2]);
    assert!(tape.read(2, &mut read));
    assert_eq!(read, [0, 0, 0, 1, 0x06, 9, 0, 0, 0, 1, 0x41, 3, 3, 3]);
    assert!(!tape.read(3, &mut read));
}

#[test]
fn pictures_in_several_chunks_are_found() {
    let mut tape = Made { in_chunk: 2, chunks: vec![1, 2, 1, 2, 1, 1], ..three() }.tape().unwrap();
    let mut read = Vec::new();
    assert!(tape.read(2, &mut read));
    assert_eq!(read[..6], [0, 0, 0, 1, 0x06, 9]);
}

#[test]
fn each_is_shown_when_the_file_says() {
    let tape = Made { lasts: vec![2, 40, 1, 20], ..three() }.tape().unwrap();
    assert_eq!((0..3).map(|one| tape.shown(one)).collect::<Vec<_>>(), [0, 40_000, 80_000]);
    assert_eq!(tape.lasts(), 100_000);
}

#[test]
fn those_kept_out_of_order_are_shown_in_theirs() {
    // The second is shown last, and the wait before the first is not kept.
    let tape = Made { later: vec![1, 40, 1, 80, 1, 0], ..three() }.tape().unwrap();
    assert_eq!((0..3).map(|one| tape.shown(one)).collect::<Vec<_>>(), [0, 80_000, 40_000]);
    assert_eq!(tape.lasts(), 120_000);
}

#[test]
fn a_file_cut_or_damaged_anywhere_never_reads_past_itself() {
    let whole = three().file();
    let mut read = Vec::new();
    for at in 0..whole.len() {
        for damaged in [whole[..at].to_vec(), [&whole[..at], &[0xff], &whole[at + 1..]].concat()] {
            let length = damaged.len() as u64;
            let Some(mut tape) = Tape::open(Cursor::new(damaged), length) else { continue };
            for one in 0..tape.len().min(8) {
                tape.read(one, &mut read);
                assert!(read.len() < whole.len() * 2);
            }
        }
    }
}

#[test]
fn zeros_that_fill_a_picture_are_left_out() {
    let filled = [unit(&[0x06, 9, 0, 0, 0]), unit(&[0, 0]), unit(&[0x41, 0, 3, 0]), vec![0; 6]].concat();
    let mut tape = Made { pictures: vec![unit(&[0x65, 1]), filled, vec![0; 3]], ..three() }.tape().unwrap();
    let mut read = Vec::new();
    assert!(tape.read(1, &mut read));
    assert_eq!(read, [0, 0, 0, 1, 0x06, 9, 0, 0, 0, 1, 0x41, 0, 3]);
    assert!(tape.read(2, &mut read), "nothing but filling");
    assert!(read.is_empty());
}

#[test]
fn a_picture_of_nothing_but_filling_is_passed_over_once() {
    let mut filled = vec![0; 1 << 20];
    filled.push(1);
    let mut tape = Made { pictures: vec![unit(&[0x65, 1]), filled, unit(&[0x41, 1])], ..three() }.tape().unwrap();
    let asked = std::time::Instant::now();
    tape.read(1, &mut Vec::new());
    assert!(asked.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn one_faster_than_any_screen_is_refused() {
    assert!(Made { lasts: vec![3, 4], ..three() }.tape().is_some());
    assert!(Made { lasts: vec![3, 3], ..three() }.tape().is_none());
}

#[test]
fn one_that_would_hold_a_picture_for_hours_is_refused() {
    assert!(Made { lasts: vec![3, 1_200_000], ..three() }.tape().is_some(), "an hour");
    assert!(Made { lasts: vec![3, 1_200_001], ..three() }.tape().is_none(), "past it");
    assert!(Made { later: vec![2, 0, 1, i32::MAX as u32], ..three() }.tape().is_none(), "one shown weeks later");
}

#[test]
fn one_with_nothing_to_show_is_refused() {
    assert!(Made { pictures: vec![], ..three() }.tape().is_none());
    assert!(Made { lasts: vec![3, 0], ..three() }.tape().is_none());
}
