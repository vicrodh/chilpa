// No console beside the window on Windows; the log goes to its file.
#![cfg_attr(windows, windows_subsystem = "windows")]
//! The desktop shell.
//!
//! Rust owns state and layered QML draws it (ADR-001). This crate and
//! `chilpa-qt-sources` are the only ones that may hold Qt types.

use chilpa_qt_kit::{app, format, page_query, worker};
// Linked for their QML modules, which `modules.cpp` registers: a crate
// nothing here names is left out of the binary, and its module with it.
use chilpa_qt_ambient as _;
use chilpa_qt_mini as _;
use chilpa_qt_dsp as _;
use chilpa_qt_immersive as _;
use chilpa_qt_waveform as _;
use chilpa_qt_drag as _;
use chilpa_qt_player as _;
use chilpa_qt_themes as _;
use chilpa_qt_artwork as _;
use chilpa_qt_about as _;
use chilpa_qt_stats as _;
use chilpa_qt_tags as _;
use chilpa_qt_blacklist as _;
use chilpa_qt_queues as _;
use chilpa_qt_smart_lists as _;
use chilpa_qt_sonic as _;
use chilpa_qt_mixtapes as _;
use chilpa_qt_slop_lists as _;
use chilpa_qt_link as _;
use chilpa_qt_repertoire as _;
use chilpa_qt_details as _;
use chilpa_qt_backdrops as _;
use chilpa_qt_cover_maker as _;
use chilpa_qt_motion_covers as _;
use chilpa_qt_query as _;
use chilpa_qt_devices as _;
use chilpa_qt_offline as _;
use chilpa_qt_server_playback as _;
use chilpa_qt_servers as _;
use chilpa_qt_playlists as _;
use chilpa_qt_wizard as _;
use chilpa_qt_controls as _;
use chilpa_qt_gallery as _;
use chilpa_qt_lyrics as _;
use chilpa_qt_sources as _;
use chilpa_qt_pages as _;
use chilpa_qt_discovery as _;
mod bridge;
mod browse;
mod registry;
use cxx_qt_lib::{QGuiApplication, QQmlApplicationEngine, QUrl};
// On Linux the desktop entry associates the window with its launcher.
#[cfg(target_os = "linux")]
use cxx_qt_lib::QString;
unsafe extern "C" {
    /// Hands the engine the covers' image provider. See `chilpa-qt-artwork/src/covers.cpp`.
    fn chilpa_install_covers(engine: *mut std::ffi::c_void);
    /// Registers the shell modules and sets the window icon. See `modules.cpp`.
    fn chilpa_install_shell();
}

/// The desktop entry the window is named after, where there is one.
#[cfg(target_os = "linux")]
const DESKTOP_ENTRY: &std::ffi::CStr = c"app.chilpa.Chilpa";

/// Where Inter lives in the resources.
const INTER: &std::ffi::CStr = c":/qt/qml/app/chilpa/kit/assets/fonts/Inter.ttf";

/// The face Japanese falls back to, whatever font is chosen.
const LINE_SEED_JP: &std::ffi::CStr = c":/qt/qml/app/chilpa/kit/assets/fonts/LINESeedJP-Regular.ttf";

fn main() {
    use chilpa_api::graphics_boot;
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    chilpa_api::heap_arenas::cap();
    // The interface size, before any Qt object; the startup children
    // inherit it. QBZ's order from here to the window.
    graphics_boot::apply_interface_size();
    // A startup child proves a backend and does nothing else: it never
    // reaches the single instance, the facade, audio or plugins.
    if let Some(code) = chilpa_qt_graphics::run_child_if_asked() {
        std::process::exit(code);
    }
    // Before anything is opened: a second launch shows the first and ends.
    if !chilpa_api::Chilpa::only_instance() { return; }
    let log_capture = chilpa_qt_about::start_logging();
    // The saved GPU, the renderer preference and managed Auto, before the
    // application object builds its backend.
    graphics_boot::gpu::preflight_saved_gpu_at_boot();
    graphics_boot::apply_renderer_preference();
    #[cfg(target_os = "linux")]
    if let Err(reason) = graphics_boot::preflight::auto_at_boot() {
        eprintln!("renderer: the start stopped before the window: {reason}");
        drop(log_capture);
        std::process::exit(78);
    }
    // Before anything is restored: a start that dies restoring degrades the
    // next one instead of trapping it.
    chilpa_api::startup_chain::arm();
    // An image installs its entry before Qt looks for one below.
    chilpa_api::appimage_desktop::integrate();
    chilpa_qt_kit::prepare_platform();
    let mut app = QGuiApplication::new();
    // Named after its desktop entry only when one is installed: a build run
    // from the tree has none, and the portal refused it on every start.
    #[cfg(target_os = "linux")]
    if chilpa_qt_kit::has_desktop_entry(DESKTOP_ENTRY) {
        QGuiApplication::set_desktop_file_name(&QString::from(DESKTOP_ENTRY.to_str().unwrap_or_default()));
    }

    // Qt's Vulkan devices can be listed now, and no window exists yet.
    chilpa_qt_graphics::apply_gpu_preference();

    // SAFETY: I register static plugins once, before loading their resources or QML.
    unsafe { chilpa_install_shell() };

    // Japanese falls back to LINE Seed JP under any font. The window draws
    // with Inter, LINE Seed JP or the system's font: the design needs real
    // weights, and plenty of desktops set a font with one face that Qt does
    // not embolden.
    if !chilpa_qt_kit::use_japanese_fallback(LINE_SEED_JP) {
        eprintln!("chilpa: the bundled Japanese font could not be loaded; Japanese falls back to the system's");
    }
    let font = app::with(|api| api.preference("appearance.font"));
    let face = if font.as_deref() == Some("line-seed-jp") { LINE_SEED_JP } else { INTER };
    if font.as_deref() != Some("system") && !chilpa_qt_kit::use_font(face) {
        eprintln!("chilpa: the bundled font could not be loaded; using the system's");
    }

    // What reads the library starts now, or once an older library is
    // upgraded under the startup cover; nothing here waits for either.
    app::with(|api| api.start_services());

    // CHILPA_GALLERY opens the component gallery.
    let root = if std::env::var_os("CHILPA_GALLERY").is_some() { "gallery/qml/Gallery/Gallery.qml" } else { "qml/Main.qml" };
    let mut engine = QQmlApplicationEngine::new();
    if let Some(mut engine) = engine.as_mut() {
        // SAFETY: the engine is alive and a QQmlEngine; the provider it is
        // given is its own from then on.
        unsafe { chilpa_install_covers(engine.as_mut().get_unchecked_mut() as *mut QQmlApplicationEngine as *mut std::ffi::c_void) };
        let url = std::env::var_os("CHILPA_QML_SMOKE")
            .map(|path| QUrl::from_local_file(&cxx_qt_lib::QString::from(std::path::PathBuf::from(path).to_string_lossy().as_ref())))
            .unwrap_or_else(|| QUrl::from(&format!("qrc:/qt/qml/app/chilpa/{root}")));
        engine.load(&url);
    }
    if let Some(app) = app.as_mut() {
        app.exec();
    }
    // Before the clock below starts: a disk that is busy gets longer than it.
    chilpa_api::settle_preferences(std::time::Duration::from_secs(15));

    // The window is gone, so the process ends now, whatever is still
    // running: a process that outlives its window is one nobody can see or
    // close. What is left gets a moment to finish in order; past that, what
    // was being waited for is said and the process leaves without it.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(3));
        eprintln!("chilpa: closing took more than 3 s (the player, the card or a request still pending); leaving without waiting");
        leave_now();
    });
    drop(engine);
    // What the engine left goes while Qt's theme stands, then the
    // application object; the facade still answers their destructors.
    chilpa_qt_kit::close_application(app);
    app::shutdown();
    chilpa_api::settle_preferences(std::time::Duration::from_secs(2));
    drop(log_capture);
    std::process::exit(0);
}

/// Ends the process from another thread than the one that is closing. Leaving
/// in order would destroy what that thread is still using.
fn leave_now() -> ! {
    #[cfg(unix)]
    // SAFETY: it takes a number and does not come back.
    unsafe { libc::_exit(0) }
    #[cfg(not(unix))]
    std::process::exit(0)
}
