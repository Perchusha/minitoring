//! The few places where the settings window talks to Windows and to the running overlay.
use minitoring_core::{hotkey::*, ipc};
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::{SetDefaultDllDirectories, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn safe_dll_search() {
    let _ = unsafe { SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32) };
}
pub fn config_path() -> PathBuf {
    let base = std::env::var_os("MINITORING_DIR").map(PathBuf::from);
    base.unwrap_or_else(|| PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(ipc::APP_DIR)).join(ipc::CONFIG_FILE)
}
fn post(name: &str, wp: usize) {
    unsafe {
        if let Ok(h) = FindWindowW(PCWSTR(wide(ipc::MAIN_CLASS).as_ptr()), None) {
            let _ = PostMessageW(Some(h), RegisterWindowMessageW(PCWSTR(wide(name).as_ptr())), WPARAM(wp), LPARAM(0));
        }
    }
}
pub fn tell_reload() {
    post(ipc::MSG_RELOAD, 0);
}
pub fn pause_keys(on: bool) {
    post(ipc::MSG_PAUSE_KEYS, on as usize);
}
/// If the window is already open, brings it to the front.
pub fn focus_existing() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(None, PCWSTR(wide(ipc::SETTINGS_TITLE).as_ptr())) else { return false };
        let _ = ShowWindow(h, SW_RESTORE);
        let _ = SetForegroundWindow(h);
        true
    }
}
/// Height that is free of the taskbar, in the units the window library uses.
pub fn work_height() -> f32 {
    unsafe {
        let mut r = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as *mut _), Default::default());
        (r.bottom - r.top) as f32 / (windows_dpi() as f32 / 96.0)
    }
}
fn windows_dpi() -> i32 {
    // the caption is 23 px tall at 96 DPI in every Windows we support; the ratio gives the scaling
    unsafe { (GetSystemMetrics(SM_CYCAPTION) * 96 / 23).max(96) }
}

pub enum Pressed {
    Nothing,
    Cancel,
    Key(Hotkey),
    Unknown,
}
fn down(vk: i32) -> bool {
    unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
}
/// What is held down right now. Asked directly, because a key that is already someone's hotkey
/// never arrives as an ordinary key press.
pub fn pressed() -> Pressed {
    if down(0x1B) {
        return Pressed::Cancel;
    }
    let mut mods = 0;
    for (vk, bit) in [(0x10, SHIFT), (0x11, CTRL), (0x12, ALT), (0x5B, WIN), (0x5C, WIN)] {
        if down(vk) {
            mods |= bit;
        }
    }
    let modifier = |vk: i32| matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5);
    match (0x08..=0xFE).filter(|&vk| !modifier(vk)).find(|&vk| down(vk)) {
        None => Pressed::Nothing,
        Some(vk) if key_name(vk as u16).is_some() => Pressed::Key(Hotkey::new(mods, vk as u16)),
        Some(_) => Pressed::Unknown,
    }
}
/// Tries the combination for a moment: Windows refuses one that another program holds.
pub fn is_free(h: Hotkey) -> bool {
    unsafe {
        let ok = RegisterHotKey(None, 77, HOT_KEY_MODIFIERS(h.mods as u32) | MOD_NOREPEAT, h.vk as u32).is_ok();
        let _ = UnregisterHotKey(None, 77);
        ok
    }
}
