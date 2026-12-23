//! What a stream's windows leave behind in the process once they are freed.
//! A process of its own: the settings are the whole allocator's.
#![cfg(all(target_os = "linux", target_env = "gnu"))]

const MIB: usize = 1024 * 1024;

fn resident() -> usize {
    let text = std::fs::read_to_string("/proc/self/statm").unwrap();
    // SAFETY: a plain question to the system.
    let page = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as usize;
    text.split_whitespace().nth(1).unwrap().parse::<usize>().unwrap() * page / MIB
}

fn touched(size: usize) -> Vec<u8> { vec![7; size] }

#[test]
fn freed_stream_windows_go_back_to_the_system() {
    chilpa_api::heap_arenas::cap();
    // The block whose release taught glibc to keep blocks of its size.
    drop(std::hint::black_box(touched(24 * MIB)));
    let before = resident();
    let mut small = Vec::new();
    for _ in 0..4 {
        let windows: Vec<_> = (0..5).map(|_| std::hint::black_box(touched(8 * MIB))).collect();
        // Something small that outlives them, above them in the heap.
        small.push(std::hint::black_box(touched(64 * 1024)));
        drop(windows);
    }
    let kept = resident().saturating_sub(before);
    assert!(kept < 8, "{kept} MiB stay after every window is freed");
    drop(small);
}
