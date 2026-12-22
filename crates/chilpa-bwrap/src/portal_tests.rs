use super::*;
use crate::fake_portal::{FakePortal, PrivateBus};
use std::fs::File;
use std::io::{BufRead, BufReader, PipeReader, PipeWriter, Write};
use std::os::fd::AsFd;
use std::time::Instant;

const RUNNER: &str = "/app/libexec/chilpa-plugin-runner";

/// Spawns `script` behind the runner's options, as the backend would, and
/// keeps its input and output.
fn spawn(portal: &Arc<Portal>, cwd: &Path, script: &str, network: bool, writable: &[&File], readable: &[&File])
    -> (Arc<PortalProcess>, PipeWriter, BufReader<PipeReader>) {
    let (child_input, input) = std::io::pipe().unwrap();
    let (output, child_output) = std::io::pipe().unwrap();
    let errors = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
    let request = Spawn {
        cwd,
        argv: [RUNNER, "--nofile=256", "--", "/bin/sh", "-c", script].map(OsStr::new).to_vec(),
        env: vec![("MARK", "set".into())],
        stdio: [child_input.as_fd(), child_output.as_fd(), errors.as_fd()],
        descriptors: Vec::new(),
        network,
        writable: writable.iter().map(|file| file.as_fd()).collect(),
        readable: readable.iter().map(|file| file.as_fd()).collect(),
    };
    let process = portal.spawn(&request).unwrap();
    (process, input, BufReader::new(output))
}

fn ended_within(process: &PortalProcess, bound: Duration) -> bool {
    let start = Instant::now();
    process.wait();
    !process.alive() && start.elapsed() < bound
}

#[test]
fn a_spawn_asks_for_a_sandbox_of_its_own_and_hands_over_three_descriptors() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect(&bus.bus()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let root_path = root.path().canonicalize().unwrap();
    for name in ["package", "data"] { std::fs::create_dir(root_path.join(name)).unwrap(); }
    let (package, data) = (File::open(root_path.join("package")).unwrap(), File::open(root_path.join("data")).unwrap());
    let (process, mut input, mut output) = spawn(&portal, &root_path, "read line; printf '%s %s %s\\n' \"$line\" \"$MARK\" \"$(pwd)\"",
        false, &[&data], &[&package]);
    writeln!(input, "hello").unwrap();
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), format!("hello set {}", root_path.display()), "its standard input and output are the pipes handed over");
    assert!(ended_within(&process, Duration::from_secs(5)), "the shell exited after one line");

    let spawned = fake.spawned();
    assert_eq!(spawned.len(), 1);
    let spawned = &spawned[0];
    assert_eq!(spawned.flags, CLEAR_ENV | SANDBOX | WATCH_BUS | NO_NETWORK);
    assert_eq!(spawned.flags & (32 | 128), 0, "no pids are exposed or shared");
    assert_eq!(spawned.sandbox_flags, Some(0), "no display, sound, GPU, bus, devices or shared memory");
    assert_eq!(spawned.fds, vec![0, 1, 2]);
    assert_eq!(spawned.env, HashMap::from([("MARK".to_string(), "set".to_string())]));
    assert_eq!(spawned.argv[0], format!("{RUNNER}\0").into_bytes());
    assert!(spawned.argv.iter().chain([&spawned.cwd]).all(|bytes| bytes.ends_with(&[0]) && !bytes[..bytes.len() - 1].contains(&0)),
        "each byte string ends with one NUL");
    assert_eq!(spawned.cwd, format!("{}\0", root_path.display()).into_bytes());
    let paths = |exposed: &[crate::fake_portal::Exposed]| exposed.iter().map(|e| e.path.clone()).collect::<Vec<_>>();
    assert_eq!(paths(&spawned.writable), vec![root_path.join("data")]);
    assert_eq!(paths(&spawned.readable), vec![root_path.join("package")]);
    assert!(fake.signals().is_empty(), "a process that ended on its own is not signalled");
}

/// A variable of this process, which cargo sets for every test run.
const INHERITED: &str = "CARGO_MANIFEST_DIR";

/// Asked to clear the environment, a version 7 portal starts `flatpak run`
/// with no variable at all, which Flatpak 1.16 cannot do: nothing starts.
/// Not asked, it hands the sandbox the environment Chilpa was started with.
#[test]
fn a_version_7_portal_is_told_what_to_unset_and_not_to_clear() {
    assert!(std::env::var_os(INHERITED).is_some(), "the test needs a variable of its own to lose");
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 7);
    let portal = Portal::connect(&bus.bus()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let script = format!("printf '%s %s\\n' \"${{{INHERITED}-gone}}\" \"$MARK\"");
    let (confined, _input, mut output) = spawn(&portal, root.path(), &script, false, &[], &[]);
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "gone set", "no variable of Chilpa's own is in the sandbox, and what the spawn sets is");
    let (connected, _input, _output) = spawn(&portal, root.path(), "exit 0", true, &[], &[]);
    confined.wait();
    connected.wait();
    let spawned = fake.spawned();
    assert_eq!(spawned[0].flags, SANDBOX | WATCH_BUS | NO_NETWORK);
    assert_eq!(spawned[1].flags, SANDBOX | WATCH_BUS);
    let unset = spawned[0].unset_env.as_ref().expect("it names what to unset");
    assert!(unset.iter().any(|name| name == INHERITED), "{unset:?}");
    assert!(!unset.iter().any(|name| name == "MARK"), "what the spawn sets is never unset: the portal lets the unset win");
}

/// Every other version starts the sandbox when asked to clear the
/// environment, so it is asked. The names go too from version 5, the first
/// with `unset-env`: a version 8 portal does not empty what the sandbox
/// starts with.
#[test]
fn every_other_version_is_asked_to_clear_and_from_version_5_what_to_unset() {
    for (version, names) in [(3, false), (4, false), (5, true), (6, true), (8, true)] {
        let bus = PrivateBus::start();
        let fake = FakePortal::serve(&bus, version);
        let portal = Portal::connect(&bus.bus()).unwrap();
        let root = tempfile::tempdir().unwrap();
        let (process, _input, _output) = spawn(&portal, root.path(), "exit 0", false, &[], &[]);
        process.wait();
        let spawned = &fake.spawned()[0];
        assert_eq!(spawned.flags, CLEAR_ENV | SANDBOX | WATCH_BUS | NO_NETWORK, "version {version}");
        assert_eq!(spawned.unset_env.is_some(), names, "version {version}");
        assert!(spawned.unset_env.iter().flatten().any(|name| name == INHERITED) == names, "version {version}");
    }
}

/// A version 8 portal starts the sandbox from Chilpa's environment even
/// when asked to clear it: only the names to unset keep a variable out.
#[test]
fn behind_a_version_8_portal_only_the_unset_keeps_a_variable_out() {
    assert!(std::env::var_os(INHERITED).is_some(), "the test needs a variable of its own to lose");
    let bus = PrivateBus::start();
    let _fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect(&bus.bus()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let script = format!("printf '%s %s\\n' \"${{{INHERITED}-gone}}\" \"$MARK\"");
    let (process, _input, mut output) = spawn(&portal, root.path(), &script, false, &[], &[]);
    let mut line = String::new();
    output.read_line(&mut line).unwrap();
    assert_eq!(line.trim_end(), "gone set");
    process.wait();
}

#[test]
fn only_names_the_portal_takes_and_the_spawn_does_not_set_are_unset() {
    use std::os::unix::ffi::OsStringExt;
    let own = ["TOKEN", "PATH", "", "A=B", "HOME", "TOKEN", "SESSION", "A\u{d1}O"].map(std::ffi::OsString::from).into_iter()
        .chain([std::ffi::OsString::from_vec(vec![b'N', 0xff])]);
    let set = [("PATH", "/usr/bin".to_string()), ("HOME", "/data".to_string())];
    assert_eq!(unset_names(own, &set), ["SESSION", "TOKEN"],
        "sorted and once each; no name the spawn sets, none empty or with an equals sign, which the portal refuses, and none outside ASCII, which `flatpak run` refuses under a C locale");
}

#[test]
fn an_exit_wakes_whoever_waits_and_a_second_end_sends_nothing() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect(&bus.bus()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (process, _input, _output) = spawn(&portal, root.path(), "exec sleep 30", true, &[], &[]);
    assert_eq!(fake.spawned()[0].flags, CLEAR_ENV | SANDBOX | WATCH_BUS, "given the network, it keeps it");
    assert!(process.alive());
    let waiting = { let process = process.clone(); std::thread::spawn(move || ended_within(&process, Duration::from_secs(5))) };
    std::thread::sleep(Duration::from_millis(100));
    process.terminate();
    assert!(waiting.join().unwrap(), "SpawnExited woke the waiter");
    process.terminate();
    process.wait();
    assert_eq!(fake.signals(), vec![(fake.spawned()[0].pid, libc::SIGKILL as u32, true)], "one SIGKILL, to the process group");
}

#[test]
fn losing_the_bus_ends_every_process_at_once() {
    let mut bus = PrivateBus::start();
    let _fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect(&bus.bus()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (first, _a, _b) = spawn(&portal, root.path(), "exec sleep 30", false, &[], &[]);
    let (second, _c, _d) = spawn(&portal, root.path(), "exec sleep 30", false, &[], &[]);
    let waiting = { let first = first.clone(); std::thread::spawn(move || ended_within(&first, Duration::from_secs(3))) };
    std::thread::sleep(Duration::from_millis(100));
    bus.end();
    assert!(waiting.join().unwrap(), "the waiter woke when the bus went, well before its own bound");
    assert!(!second.alive());
    assert!(portal.lost());
}

#[test]
fn a_portal_older_than_version_3_or_none_at_all_is_refused() {
    let bus = PrivateBus::start();
    assert!(Portal::connect(&bus.bus()).is_err(), "nobody owns the portal's name");
    let _fake = FakePortal::serve(&bus, 2);
    let refused = Portal::connect(&bus.bus()).err().unwrap_or_default();
    assert!(refused.contains("version 2"), "{refused}");
}

#[test]
fn an_exit_read_before_its_spawn_answer_is_kept_and_the_early_ones_are_bounded() {
    let ledger = Ledger::default();
    ledger.exited(7, 0);
    ledger.state().started(7, false);
    assert!(!ledger.running(7), "the exit that came first is not lost");
    ledger.state().started(8, false);
    assert!(ledger.running(8));
    for pid in 100..100 + EARLY_EXITS as u32 + 5 { ledger.exited(pid, 0); }
    assert_eq!(ledger.state().early.len(), EARLY_EXITS);
    assert!(ledger.release(8), "a process whose handle goes while it runs stays, held by nothing");
    assert!(ledger.running(8));
    ledger.exited(8, 0);
    assert!(!ledger.state().tracked.contains_key(&8), "its exit took it off");
    ledger.lose();
    ledger.state().started(9, false);
    assert!(!ledger.running(9), "after the bus is lost nothing runs");
}

/// Short waits, so a test that waits them out stays quick.
fn quick() -> Timeouts {
    Timeouts { spawn: Duration::from_secs(2), signal: Duration::from_secs(1), exit: Duration::from_secs(3) }
}

/// True once `condition` holds, checked until `bound` passes.
fn eventually(bound: Duration, condition: impl Fn() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < bound {
        if condition() { return true; }
        std::thread::sleep(Duration::from_millis(20));
    }
    condition()
}

#[test]
fn a_signal_the_portal_refused_is_sent_again_until_it_takes() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect_with(&bus.bus(), quick()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (process, _input, _output) = spawn(&portal, root.path(), "exec sleep 30", false, &[], &[]);
    fake.refuse_signals(2);
    process.terminate();
    process.wait();
    assert!(!process.alive(), "the signal was sent again while it was waited for");
    let pid = fake.spawned()[0].pid;
    assert_eq!(fake.signals(), vec![(pid, libc::SIGKILL as u32, true); 3], "two refused, then one taken");
}

#[test]
fn a_spawn_answered_after_its_caller_gave_up_is_ended_when_the_answer_comes() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect_with(&bus.bus(), Timeouts { spawn: Duration::from_millis(300), ..quick() }).unwrap();
    fake.delay_answers(Duration::from_millis(1500));
    let root = tempfile::tempdir().unwrap();
    let (child_input, _input) = std::io::pipe().unwrap();
    let (_output, child_output) = std::io::pipe().unwrap();
    let errors = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
    let request = Spawn {
        cwd: root.path(),
        argv: [RUNNER, "--", "/bin/sh", "-c", "exec sleep 30"].map(OsStr::new).to_vec(),
        env: Vec::new(),
        stdio: [child_input.as_fd(), child_output.as_fd(), errors.as_fd()],
        descriptors: Vec::new(),
        network: false,
        writable: Vec::new(),
        readable: Vec::new(),
    };
    assert!(portal.spawn(&request).is_err(), "its answer came after the caller stopped waiting");
    assert_eq!(fake.spawned().len(), 1, "the portal started it all the same");
    let pid = fake.spawned()[0].pid;
    assert!(eventually(Duration::from_secs(5), || fake.signals().contains(&(pid, libc::SIGKILL as u32, true))
        && !fake.running().contains(&pid)), "the late answer named it, and it was ended: {:?}", fake.signals());
    assert!(eventually(Duration::from_secs(2), || portal.tracked().is_empty()), "its exit took it off the ledger");
}

#[test]
fn a_handle_dropped_while_its_process_runs_keeps_its_pid_and_ends_it() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect_with(&bus.bus(), Timeouts { exit: Duration::from_millis(800), ..quick() }).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (process, _input, _output) = spawn(&portal, root.path(), "exec sleep 30", false, &[], &[]);
    let pid = fake.spawned()[0].pid;
    fake.refuse_signals(u32::MAX);
    process.terminate();
    process.wait();
    assert!(process.alive(), "every signal so far was refused");
    fake.refuse_signals(0);
    drop(process);
    assert!(eventually(Duration::from_secs(5), || !fake.running().contains(&pid)), "what nothing holds was ended");
    assert!(eventually(Duration::from_secs(2), || portal.tracked().is_empty()), "its exit took it off the ledger");
}

#[test]
fn a_portal_that_restarts_while_the_bus_stays_is_followed_to_its_new_connection() {
    let bus = PrivateBus::start();
    let first = FakePortal::serve(&bus, 8);
    let portal = Portal::connect_with(&bus.bus(), quick()).unwrap();
    let root = tempfile::tempdir().unwrap();
    let (before, _a, _b) = spawn(&portal, root.path(), "exit 0", false, &[], &[]);
    assert!(ended_within(&before, Duration::from_secs(3)));
    // The portal exits and the bus starts it again: a new connection owns
    // its name.
    first.vanish();
    let second = FakePortal::serve(&bus, 8);
    let start = Instant::now();
    let (after, mut input, _c) = spawn(&portal, root.path(), "read line; exit 0", false, &[], &[]);
    assert!(start.elapsed() < Duration::from_secs(1), "the new connection's answer was read, not waited out");
    assert_eq!(second.spawned().len(), 1);
    assert!(after.alive());
    writeln!(input, "go").unwrap();
    assert!(ended_within(&after, Duration::from_secs(3)), "its exit, from the new connection, was read");
    assert!(!portal.lost(), "the bus never went");
}

#[test]
fn a_spawn_the_portal_leaves_unanswered_fails_at_once() {
    let bus = PrivateBus::start();
    let fake = FakePortal::serve(&bus, 8);
    let portal = Portal::connect_with(&bus.bus(), Timeouts { spawn: Duration::from_secs(10), ..quick() }).unwrap();
    fake.delay_answers(Duration::from_secs(8));
    let root = tempfile::tempdir().unwrap();
    let leaving = { let fake = std::sync::Arc::new(fake); let held = fake.clone();
        (std::thread::spawn(move || { std::thread::sleep(Duration::from_millis(300)); held.vanish(); }), fake) };
    let (child_input, _input) = std::io::pipe().unwrap();
    let (_output, child_output) = std::io::pipe().unwrap();
    let errors = std::fs::OpenOptions::new().write(true).open("/dev/null").unwrap();
    let request = Spawn {
        cwd: root.path(),
        argv: [RUNNER, "--", "/bin/sh", "-c", "exec sleep 30"].map(OsStr::new).to_vec(),
        env: Vec::new(),
        stdio: [child_input.as_fd(), child_output.as_fd(), errors.as_fd()],
        descriptors: Vec::new(),
        network: false,
        writable: Vec::new(),
        readable: Vec::new(),
    };
    let start = Instant::now();
    assert!(portal.spawn(&request).is_err());
    assert!(start.elapsed() < Duration::from_secs(3), "the bus's answer for the portal that left was read: {:?}", start.elapsed());
    leaving.0.join().unwrap();
}

/// A `Spawn` call as Chilpa sends it, and the portal's answer to it.
fn spawn_call() -> Message {
    Message::method_call(PATH, "Spawn").unwrap().destination(NAME).unwrap().interface(INTERFACE).unwrap().build(&()).unwrap()
}

fn spawn_answer(call: &Message, pid: u32) -> Message {
    Message::method_return(&call.header()).unwrap().build(&pid).unwrap()
}

#[test]
fn a_late_spawn_answer_whose_call_was_let_go_is_still_ended() {
    let ledger = Ledger::default();
    // Given up on, then let go to keep the ledger bounded: nothing is kept
    // under its serial when its answer comes.
    let call = spawn_call();
    let serial = call.primary_header().serial_num().get();
    assert_eq!(ledger.answered(serial, &spawn_answer(&call, 41)), Some(41), "the process it names is ended");
    // A pid a live handle holds is another process by now, and is left alone.
    ledger.state().started(77, false);
    let call = spawn_call();
    assert_eq!(ledger.answered(call.primary_header().serial_num().get(), &spawn_answer(&call, 77)), None);
    assert!(ledger.running(77));
}

#[test]
fn a_late_spawn_answer_is_ended_even_with_the_ledger_full() {
    let ledger = Ledger::default();
    for pid in 1000..1000 + ABANDONED as u32 { ledger.state().started(pid, true); }
    let call = spawn_call();
    let serial = call.primary_header().serial_num().get();
    ledger.expect(serial, Kind::Spawn).unwrap();
    assert!(ledger.answer(serial, Duration::ZERO).is_err(), "its caller gave up");
    assert_eq!(ledger.answered(serial, &spawn_answer(&call, 2000)), Some(2000), "a full ledger still ends what it names");
}
