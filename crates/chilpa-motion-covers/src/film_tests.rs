use crate::wire::{receive, send, Layout, Picture};
use crate::Film;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// A program just written cannot start while another test, starting its own,
/// still has it open for writing.
static STARTING: Mutex<()> = Mutex::new(());
const SOON: Duration = Duration::from_secs(10);
const LAYOUT: Layout = Layout { width: 64, height: 48, modifier: 0x0100_0000_0000_0002, offsets: [0, 64 * 48], pitches: [64, 64], modern: true, full: false };

fn memory(length: u64) -> File {
    let file = tempfile::tempfile().unwrap();
    file.set_len(length).unwrap();
    file
}

fn over(layout: &Layout, length: u64) -> Option<Picture> {
    let (here, there) = UnixStream::pair().unwrap();
    send(&here, layout, memory(length).as_fd()).unwrap();
    receive(&there)
}

#[test]
fn a_picture_arrives_as_it_was_sent() {
    let picture = over(&LAYOUT, 64 * 72).unwrap();
    assert_eq!(picture.layout, LAYOUT);
    assert_eq!(File::from(picture.memory).metadata().unwrap().len(), 64 * 72);
}

#[test]
fn one_that_does_not_fit_in_its_memory_is_refused() {
    assert!(over(&LAYOUT, 64 * 72 - 1).is_none(), "a byte short");
    for (what, wrong) in [
        ("narrower than it says", Layout { pitches: [62, 64], ..LAYOUT }),
        ("nothing to see", Layout { width: 0, ..LAYOUT }),
        ("enormous", Layout { height: 4_098, ..LAYOUT }),
        ("beyond the end", Layout { offsets: [0, u32::MAX], ..LAYOUT }),
        ("an endless line", Layout { pitches: [u32::MAX, 64], ..LAYOUT }),
    ] {
        assert!(over(&wrong, 64 * 72).is_none(), "{what}");
    }
}

#[test]
fn what_is_not_a_picture_ends_it() {
    let (mut here, there) = UnixStream::pair().unwrap();
    here.write_all(&[7; 44]).unwrap();
    assert!(receive(&there).is_none(), "no memory came with it");
    drop(here);
    assert!(receive(&there).is_none(), "nobody there");
}

fn program(folder: &Path, body: &str) -> PathBuf {
    let path = folder.join("program");
    std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn play(program: PathBuf, video: Option<PathBuf>) -> (Film, Receiver<Option<Picture>>) {
    let (tell, told) = channel();
    // Tests that hold threads run beside each other.
    let until = Instant::now() + SOON;
    loop {
        let (tell, video) = (tell.clone(), video.clone());
        if let Some(film) = Film::start(program.clone(), "/dev/a-card".into(), move |_| video, move |picture| drop(tell.send(picture))) {
            return (film, told);
        }
        assert!(Instant::now() < until, "no thread was free");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_cover_stays_when_there_is_no_video_or_no_program_for_it() {
    let _alone = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = tempfile::tempdir().unwrap();
    let video = folder.path().join("cover.mp4");
    std::fs::write(&video, "a video").unwrap();
    let ends = program(folder.path(), "exit 1");
    for (what, program, video) in [
        ("no video", ends.clone(), None),
        ("it is gone", ends.clone(), Some(folder.path().join("gone.mp4"))),
        ("no program", folder.path().join("absent"), Some(video.clone())),
        ("no hardware for it", ends, Some(video)),
    ] {
        let (_film, told) = play(program, video);
        assert!(told.recv_timeout(SOON).unwrap().is_none(), "{what}");
        assert!(told.recv_timeout(SOON).is_err(), "{what}: said once");
    }
}

#[test]
fn the_program_reads_the_video_and_ends_with_the_film() {
    let _alone = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = tempfile::tempdir().unwrap();
    let (video, seen) = (folder.path().join("cover.mp4"), folder.path().join("seen"));
    std::fs::write(&video, "a video").unwrap();
    let body = format!("cat > '{0}.new'; echo \" $1 $$\" >> '{0}.new'; mv '{0}.new' '{0}'; exec sleep 60", seen.display());
    let (film, told) = play(program(folder.path(), &body), Some(video));
    let until = Instant::now() + SOON;
    while !seen.exists() {
        assert!(Instant::now() < until, "it never ran");
        std::thread::sleep(Duration::from_millis(10));
    }
    let said = std::fs::read_to_string(&seen).unwrap();
    let words: Vec<&str> = said.split_whitespace().collect();
    assert_eq!(words[..3], ["a", "video", "/dev/a-card"]);
    let process = PathBuf::from("/proc").join(words[3]);
    assert!(process.exists());
    let began = Instant::now();
    drop(film);
    assert!(began.elapsed() < Duration::from_secs(1), "it does not wait");
    while process.exists() {
        assert!(Instant::now() < until + SOON, "it was left behind");
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(told.recv_timeout(SOON).unwrap_err(), RecvTimeoutError::Disconnected, "nothing is said once stopped");
}

#[test]
fn the_next_picture_is_asked_for_when_one_was_drawn_and_not_while_held() {
    let (ours, mut theirs) = UnixStream::pair().unwrap();
    let film = Film::on(ours);
    theirs.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let mut asked = move || theirs.read(&mut [0; 8]).unwrap_or(0);
    film.taken();
    assert_eq!(asked(), 1);
    film.pause(true);
    film.taken();
    assert_eq!(asked(), 0, "held");
    film.pause(false);
    assert_eq!(asked(), 1, "it goes on");
    film.pause(false);
    assert_eq!(asked(), 0, "and only once");
}
