//! The notification-area icon: the same menu, tooltip and clicks as the
//! panel icon on Linux and the menu-bar item on a Mac.
//!
//! Ported from QBZ's `crates/qbz-qt/cxx/win_tray.cpp`, which follows Qt's own
//! `qwindowssystemtrayicon.cpp`. What carries over, each with the failure it
//! prevents there:
//!
//! - `NOTIFYICON_VERSION_4`, checked: a callback decoded as version 4 from an
//!   icon that is not would leave a live icon whose clicks do nothing.
//! - `NIF_SHOWTIP` on every add and modify: version 4 hides the tooltip
//!   without it.
//! - A hidden `WS_EX_TOOLWINDOW` window, not `HWND_MESSAGE`: a message-only
//!   window never hears `TaskbarCreated`, so the icon would not come back
//!   after Explorer restarts.
//! - The `TrackPopupMenu` ritual: `SetForegroundWindow` before, `WM_NULL`
//!   after, `NIM_SETFOCUS` once it closes.
//!
//! Different from QBZ: the icon lives on a thread of its own with its own
//! message loop, as the Linux one does, so nothing here waits for the
//! window's thread, and what it is asked goes back through `tell`.

use std::cell::RefCell;
use std::sync::{Arc, Mutex};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETFOCUS,
    NIM_SETVERSION, NIN_SELECT, NINF_KEY, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, ChangeWindowMessageFilterEx, CreateIconIndirect, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GetMessageW, GetSystemMetrics,
    PostMessageW, PostQuitMessage, RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, TrackPopupMenu,
    TranslateMessage, HICON, ICONINFO, MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, SM_CXSMICON, TPM_NONOTIFY,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_CONTEXTMENU, WM_MBUTTONUP, WM_NULL, WM_SETTINGCHANGE, WNDCLASSEXW,
    WS_EX_TOOLWINDOW, WS_OVERLAPPED,
};

/// What the icon asks of Chilpa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Play or pause: the menu, or the middle button.
    PlayPause,
    Next,
    Previous,
    /// Show the window if it is hidden, hide it if it is in sight.
    ToggleWindow,
    /// Leave the mini player for the whole window.
    FullPlayer,
    /// Quit, asking first when that is wanted.
    QuitAsked,
}

/// The menu's rows, in the language of the moment.
#[derive(Clone, Debug, Default)]
pub struct Labels {
    pub play_pause: String,
    pub next: String,
    pub previous: String,
    pub show_hide: String,
    /// The way back to the whole window, only while the mini player is up.
    pub full_player: Option<String>,
    pub quit: String,
}

const CALLBACK: u32 = WM_APP + 101;
/// Something in `State` changed: apply it on the icon's thread.
const REFRESH: u32 = WM_APP + 102;
/// Take the icon down and end the thread.
const LEAVE: u32 = WM_APP + 103;
const ICON_ID: u32 = 1;
/// `NIN_KEYSELECT`, which the bindings leave out: a select by keyboard.
const NIN_KEYSELECT: u32 = NIN_SELECT | NINF_KEY;

const MENU_PLAY_PAUSE: u32 = 1001;
const MENU_NEXT: u32 = 1002;
const MENU_PREVIOUS: u32 = 1003;
const MENU_SHOW_HIDE: u32 = 1004;
const MENU_QUIT: u32 = 1005;
const MENU_FULL_PLAYER: u32 = 1006;

static LIGHT: &[u8] = include_bytes!("../../chilpa-mpris/icons/tray-light-64.png");
static DARK: &[u8] = include_bytes!("../../chilpa-mpris/icons/tray-dark-64.png");
static COLOR: &[u8] = include_bytes!("../../chilpa-mpris/icons/tray-color-64.png");

struct State {
    glyph: String,
    tooltip: String,
    labels: Labels,
}

struct Shared {
    state: Mutex<State>,
    tell: Box<dyn Fn(Event) + Send + Sync>,
}

thread_local! {
    static ON_THREAD: RefCell<Option<OnThread>> = const { RefCell::new(None) };
}

/// What only the icon's thread touches.
struct OnThread {
    shared: Arc<Shared>,
    hwnd: HWND,
    icon: HICON,
    /// `RegisterWindowMessageW("TaskbarCreated")`: Explorer came back.
    taskbar_created: u32,
}

/// The icon while it is in the notification area. Dropping it takes it down.
pub struct Handle {
    shared: Arc<Shared>,
    /// The hidden window, as a number: a window handle is not `Send`.
    hwnd: isize,
}

impl Handle {
    /// Tells the tooltip what plays: its title and the lines under it.
    pub fn say(&self, title: &str, lines: &str) {
        let joined = if lines.is_empty() { title.to_owned() } else { format!("{title}\n{lines}") };
        self.change(|state| state.tooltip = joined);
    }

    /// Changes the glyph: "auto", "mono-light", "mono-dark" or "color".
    pub fn recolor(&self, glyph: &str) {
        self.change(|state| state.glyph = glyph.to_owned());
    }

    /// Relabels the menu, after a change of language.
    pub fn relabel(&self, labels: Labels) {
        self.change(|state| state.labels = labels);
    }

    fn change(&self, edit: impl FnOnce(&mut State)) {
        if let Ok(mut state) = self.shared.state.lock() {
            edit(&mut state);
        }
        // SAFETY: posting to a window of this process; a window that is
        // already gone makes the call fail, which is harmless.
        unsafe { PostMessageW(self.hwnd as HWND, REFRESH, 0, 0) };
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // Not joined: an open menu runs its own loop, and the thread ends
        // as soon as that returns.
        // SAFETY: as in `change`.
        unsafe { PostMessageW(self.hwnd as HWND, LEAVE, 0, 0) };
    }
}

/// Puts the icon in the notification area. `None` when Windows would not
/// take it: then there is no tray to close the window to.
pub fn spawn(glyph: &str, labels: Labels, title: &str, lines: &str, tell: impl Fn(Event) + Send + Sync + 'static) -> Option<Handle> {
    let tooltip = if lines.is_empty() { title.to_owned() } else { format!("{title}\n{lines}") };
    let shared = Arc::new(Shared {
        state: Mutex::new(State { glyph: glyph.to_owned(), tooltip, labels }),
        tell: Box::new(tell),
    });
    let (ready, made) = std::sync::mpsc::channel();
    let on_thread = shared.clone();
    std::thread::Builder::new()
        .name("chilpa-tray".into())
        .spawn(move || run(on_thread, ready))
        .ok()?;
    let hwnd = made.recv().ok()??;
    Some(Handle { shared, hwnd })
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Fills a fixed UTF-16 field, cut at a whole character and terminated.
fn fill(field: &mut [u16], text: &str) {
    let room = field.len().saturating_sub(1);
    let mut at = 0;
    for ch in text.chars() {
        let mut units = [0u16; 2];
        let encoded = ch.encode_utf16(&mut units);
        if at + encoded.len() > room {
            break;
        }
        field[at..at + encoded.len()].copy_from_slice(encoded);
        at += encoded.len();
    }
    field[at] = 0;
}

/// The glyph a preference asks for, "auto" by the colour of the taskbar.
fn picture(glyph: &str) -> &'static [u8] {
    match glyph {
        "mono-light" => LIGHT,
        "mono-dark" => DARK,
        "color" => COLOR,
        _ if light_taskbar() => DARK,
        _ => LIGHT,
    }
}

/// Whether the taskbar is light. Windows 11 starts dark, so a missing value
/// counts as dark.
fn light_taskbar() -> bool {
    let key = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let name = wide("SystemUsesLightTheme");
    let mut value: u32 = 0;
    let mut size = std::mem::size_of::<u32>() as u32;
    // SAFETY: both names are terminated and live across the call; the value
    // goes into a `u32` whose size is passed.
    let status = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&mut value as *mut u32).cast(), &mut size)
    };
    status == 0 && value != 0
}

/// The glyph at the size Windows draws a small icon at.
fn make_icon(png: &[u8]) -> HICON {
    // SAFETY: a plain query.
    let side = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
    let Ok(image) = image::load_from_memory(png) else { return std::ptr::null_mut() };
    let image = image.resize_exact(side, side, image::imageops::FilterType::Lanczos3).into_rgba8();
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader = BITMAPINFOHEADER {
        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: side as i32,
        // Negative: the rows go from the top, as the image holds them.
        biHeight: -(side as i32),
        biPlanes: 1,
        biBitCount: 32,
        biCompression: BI_RGB,
        ..unsafe { std::mem::zeroed() }
    };
    let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
    // SAFETY: `info` describes a 32-bit top-down bitmap and `bits` receives
    // its pixels, which this function fills before handing the bitmap on.
    unsafe {
        let color = CreateDIBSection(std::ptr::null_mut(), &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        if color.is_null() || bits.is_null() {
            return std::ptr::null_mut();
        }
        let out = std::slice::from_raw_parts_mut(bits.cast::<u8>(), (side * side * 4) as usize);
        for (to, from) in out.chunks_exact_mut(4).zip(image.pixels()) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        let mask = CreateBitmap(side as i32, side as i32, 1, 1, std::ptr::null());
        let made = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color };
        let icon = CreateIconIndirect(&made);
        DeleteObject(color);
        DeleteObject(mask);
        icon
    }
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    // SAFETY: a plain C struct; zero is its empty value.
    let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = ICON_ID;
    nid
}

fn add(on: &OnThread) -> bool {
    let mut nid = data(on.hwnd);
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = CALLBACK;
    nid.hIcon = on.icon;
    if let Ok(state) = on.shared.state.lock() {
        fill(&mut nid.szTip, &state.tooltip);
    }
    // SAFETY: `nid` is whole and names this thread's window.
    if unsafe { Shell_NotifyIconW(NIM_ADD, &nid) } == 0 {
        return false;
    }
    let mut version = data(on.hwnd);
    version.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: as above.
    if unsafe { Shell_NotifyIconW(NIM_SETVERSION, &version) } == 0 {
        unsafe { Shell_NotifyIconW(NIM_DELETE, &data(on.hwnd)) };
        return false;
    }
    true
}

/// Applies the glyph and the tooltip as they stand now.
fn refresh(on: &mut OnThread) {
    let Ok(state) = on.shared.state.lock() else { return };
    let icon = make_icon(picture(&state.glyph));
    let mut nid = data(on.hwnd);
    nid.uFlags = NIF_TIP | NIF_SHOWTIP;
    fill(&mut nid.szTip, &state.tooltip);
    drop(state);
    if !icon.is_null() {
        nid.uFlags |= NIF_ICON;
        nid.hIcon = icon;
    }
    // SAFETY: `nid` is whole and names this thread's window.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
    if !icon.is_null() {
        // SAFETY: the old icon is ours and the shell has the new one now.
        unsafe { DestroyIcon(on.icon) };
        on.icon = icon;
    }
}

fn show_menu(on: &OnThread, x: i32, y: i32) {
    let labels = match on.shared.state.lock() {
        Ok(state) => state.labels.clone(),
        Err(_) => return,
    };
    let mut rows = vec![
        (MENU_PLAY_PAUSE, wide(&labels.play_pause)),
        (MENU_PREVIOUS, wide(&labels.previous)),
        (MENU_NEXT, wide(&labels.next)),
        (0, Vec::new()),
        (MENU_SHOW_HIDE, wide(&labels.show_hide)),
    ];
    rows.extend(labels.full_player.iter().map(|label| (MENU_FULL_PLAYER, wide(label))));
    rows.extend([(0, Vec::new()), (MENU_QUIT, wide(&labels.quit))]);
    // SAFETY: the menu is created, shown and destroyed here; every label
    // outlives the calls that copy it.
    let chosen = unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        for (id, label) in &rows {
            if *id == 0 {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
            } else {
                AppendMenuW(menu, MF_STRING, *id as usize, label.as_ptr());
            }
        }
        SetForegroundWindow(on.hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY, x, y, 0, on.hwnd, std::ptr::null());
        PostMessageW(on.hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        Shell_NotifyIconW(NIM_SETFOCUS, &data(on.hwnd));
        chosen as u32
    };
    let event = match chosen {
        MENU_PLAY_PAUSE => Event::PlayPause,
        MENU_NEXT => Event::Next,
        MENU_PREVIOUS => Event::Previous,
        MENU_SHOW_HIDE => Event::ToggleWindow,
        MENU_FULL_PLAYER => Event::FullPlayer,
        MENU_QUIT => Event::QuitAsked,
        _ => return,
    };
    (on.shared.tell)(event);
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = ON_THREAD.with(|cell| {
        // `try_borrow_mut`: an open menu runs a loop that calls back in here,
        // and what arrives then waits for the next message.
        let Ok(mut slot) = cell.try_borrow_mut() else { return false };
        let Some(on) = slot.as_mut() else { return false };
        match msg {
            CALLBACK => {
                match (lparam & 0xFFFF) as u32 {
                    NIN_SELECT | NIN_KEYSELECT => (on.shared.tell)(Event::ToggleWindow),
                    WM_MBUTTONUP => (on.shared.tell)(Event::PlayPause),
                    WM_CONTEXTMENU => {
                        // Version 4 puts the point in `wparam`, signed per word.
                        let x = (wparam & 0xFFFF) as u16 as i16 as i32;
                        let y = ((wparam >> 16) & 0xFFFF) as u16 as i16 as i32;
                        show_menu(on, x, y);
                    }
                    _ => {}
                }
                true
            }
            REFRESH => {
                refresh(on);
                true
            }
            // The colours of the taskbar may have changed; "auto" follows.
            WM_SETTINGCHANGE => {
                refresh(on);
                false
            }
            LEAVE => {
                // SAFETY: the icon and the window are this thread's.
                unsafe {
                    Shell_NotifyIconW(NIM_DELETE, &data(on.hwnd));
                    DestroyIcon(on.icon);
                    DestroyWindow(on.hwnd);
                    PostQuitMessage(0);
                }
                *slot = None;
                true
            }
            _ if msg == on.taskbar_created && msg != 0 => {
                add(on);
                true
            }
            _ => false,
        }
    });
    if handled {
        0
    } else {
        // SAFETY: the default handling of a message this window received.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn run(shared: Arc<Shared>, ready: std::sync::mpsc::Sender<Option<isize>>) {
    let class = wide("ChilpaTrayWindow");
    // SAFETY: the class and window are registered and created on this
    // thread, which pumps their messages until `LEAVE`.
    unsafe {
        let instance = GetModuleHandleW(std::ptr::null());
        let mut wc: WNDCLASSEXW = std::mem::zeroed();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(window_proc);
        wc.hInstance = instance;
        wc.lpszClassName = class.as_ptr();
        // A second start registers it again and is told it exists: fine.
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
        if hwnd.is_null() {
            let _ = ready.send(None);
            return;
        }
        let taskbar_created = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
        if taskbar_created != 0 {
            // A broadcast is filtered out unless the window lets it in.
            ChangeWindowMessageFilterEx(hwnd, taskbar_created, MSGFLT_ALLOW, std::ptr::null_mut());
        }
        let glyph = shared.state.lock().map(|state| state.glyph.clone()).unwrap_or_default();
        let on = OnThread { icon: make_icon(picture(&glyph)), shared, hwnd, taskbar_created };
        if !add(&on) {
            DestroyIcon(on.icon);
            DestroyWindow(hwnd);
            let _ = ready.send(None);
            return;
        }
        ON_THREAD.with(|cell| *cell.borrow_mut() = Some(on));
        let _ = ready.send(Some(hwnd as isize));
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tooltip_is_cut_at_a_whole_character_and_terminated() {
        let mut field = [7u16; 4];
        fill(&mut field, "ab\u{1F3B5}c");
        // "ab" then the note would need two more units and only one is left.
        assert_eq!(&field[..3], &[b'a' as u16, b'b' as u16, 0]);
        let mut field = [7u16; 8];
        fill(&mut field, "ab\u{1F3B5}c");
        assert_eq!(String::from_utf16(&field[..5]).unwrap(), "ab\u{1F3B5}c");
        assert_eq!(field[5], 0);
    }

    #[test]
    fn each_glyph_preference_has_its_picture() {
        assert_eq!(picture("mono-light").as_ptr(), LIGHT.as_ptr());
        assert_eq!(picture("mono-dark").as_ptr(), DARK.as_ptr());
        assert_eq!(picture("color").as_ptr(), COLOR.as_ptr());
        assert!(!make_icon(COLOR).is_null(), "the glyph makes an icon");
    }
}
