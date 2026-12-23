//! glibc's heaps, bounded once at the start of the window's `main`, before Qt
//! or any thread of the app exists.

/// A block this large is given back to the system the moment it is freed.
/// Left alone, glibc raises the limit to the largest block it saw freed, up
/// to 32 MiB: the windows of a stream then come out of the common heap, and
/// one small block above them keeps all their room.
const LARGE_BLOCK: libc::c_int = 1024 * 1024;
/// What the top of a heap keeps free for the next request.
const KEPT_AT_THE_TOP: libc::c_int = 2 * LARGE_BLOCK;

/// Whether the environment already decides a setting, by its variable or its
/// tunable.
fn decided(variable: &str, tunable: &str) -> bool {
    std::env::var_os(variable).is_some() || std::env::var_os("GLIBC_TUNABLES").is_some_and(|value| {
        value.to_string_lossy().split(':').any(|entry| entry.split_once('=').is_some_and(|(key, _)| key == tunable))
    })
}

/// Two arenas, and large blocks apart from them, unless the environment
/// already says otherwise.
pub fn cap() {
    for (variable, tunable, setting, value) in [
        ("MALLOC_ARENA_MAX", "glibc.malloc.arena_max", libc::M_ARENA_MAX, 2),
        ("MALLOC_MMAP_THRESHOLD_", "glibc.malloc.mmap_threshold", libc::M_MMAP_THRESHOLD, LARGE_BLOCK),
        ("MALLOC_TRIM_THRESHOLD_", "glibc.malloc.trim_threshold", libc::M_TRIM_THRESHOLD, KEPT_AT_THE_TOP),
    ] {
        if decided(variable, tunable) { continue; }
        // SAFETY: the caller is the beginning of main, before Qt and the workers.
        if unsafe { libc::mallopt(setting, value) } != 1 {
            eprintln!("memory: glibc did not take {variable}");
        }
    }
}
