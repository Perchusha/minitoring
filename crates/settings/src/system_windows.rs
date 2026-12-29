//! The few places where the settings window talks to Windows and to the running overlay.
use crate::Described;
use minitoring_core::{
    games::{Kind, Rule},
    hotkey::*,
    ipc,
    words::Words,
};
pub use minitoring_win::system::{data_dir, harden, program_dir, test_dir};
use std::{ffi::c_void, io::Write, path::PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::*;

/// The language of the system, as a code such as "ru".
pub fn language() -> String {
    minitoring_win::system::language().to_string()
}
pub fn autostart(w: &Words) -> &'static str {
    w.start_windows
}
pub fn about_games(w: &Words) -> &'static str {
    w.about_windows
}
/// What a reading needs when the overlay runs without the rights for it.
pub fn rights(w: &Words) -> &'static str {
    w.needs_admin
}
/// The name of the link to the folder with the settings: here the log is in it too.
pub fn folder(w: &Words) -> &'static str {
    w.open_log
}

/// Programs that have a window open now, and what they are. Windows has no better name for them than
/// the one `describe` finds.
pub fn programs(rules: &[Rule]) -> Vec<(String, Kind, Option<String>)> {
    // the tests draw the page the same way on every computer
    if cfg!(test) {
        return Vec::new();
    }
    minitoring_win::open_programs().into_iter().map(|p| (p.clone(), minitoring_win::classify(&p, rules), None)).collect()
}
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn config_path() -> PathBuf {
    data_dir().join(ipc::CONFIG_FILE)
}
/// Adds a line to the log of the overlay.
pub fn log(s: &str) {
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(data_dir().join("log.txt")) {
        let _ = writeln!(f, "{s}");
    }
}
fn post(name: &str, wp: usize) {
    unsafe {
        if let Ok(h) = FindWindowW(PCWSTR(wide(ipc::MAIN_CLASS).as_ptr()), None) {
            let _ = PostMessageW(Some(h), RegisterWindowMessageW(PCWSTR(wide(name).as_ptr())), WPARAM(wp), LPARAM(0));
        }
    }
}
/// Is a game or the settings window open? The overlay knows; without it nothing is in the way.
pub fn overlay_is_busy() -> bool {
    unsafe {
        let Ok(h) = FindWindowW(PCWSTR(wide(ipc::MAIN_CLASS).as_ptr()), None) else { return false };
        let (msg, mut busy) = (RegisterWindowMessageW(PCWSTR(wide(ipc::MSG_IS_BUSY).as_ptr())), 0);
        let answered = SendMessageTimeoutW(h, msg, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 5000, Some(&mut busy)).0 != 0;
        !answered || busy != 0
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
/// Is this the only settings window? Another one may be open or, after two quick clicks on the icon, still
/// on its way to the screen: that one is brought to the front, and this one has nothing to do.
/// `closing`: the other one is the old version, which an update is replacing right now.
pub fn is_only(closing: bool) -> bool {
    use std::hash::{Hash, Hasher};
    // a test copy has a name of its own, so that it can run beside the real one
    let name = test_dir().map_or("MinitoringSettings".to_string(), |d| {
        let mut h = std::hash::DefaultHasher::new();
        d.hash(&mut h);
        format!("MinitoringSettings-{:x}", h.finish())
    });
    let name = wide(&name);
    for _ in 0..50 {
        unsafe {
            let Ok(mine) = CreateMutexW(None, false, PCWSTR(name.as_ptr())) else { return true };
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true; // it is kept until this program ends
            }
            let _ = CloseHandle(mine);
        }
        if !closing && focus_existing() {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    closing // an old version that never left is replaced all the same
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
/// Width of the main screen in its own pixels: a line of the overlay can't be wider than that.
pub fn screen_width() -> u32 {
    if cfg!(test) {
        return 1280;
    }
    unsafe { GetSystemMetrics(SM_CXSCREEN).max(0) as u32 }
}

/// Opens a web page or a folder the way a click in Explorer would. This window usually has the rights
/// of an administrator; handed over to Explorer, the browser starts with the person's own.
pub fn open(target: &str) {
    if cfg!(test) {
        return;
    }
    let explorer = minitoring_win::system::windows_dir().join("explorer.exe");
    if let Err(e) = std::process::Command::new(explorer).arg(target).spawn() {
        log(&format!("open {target}: {e}"));
    }
}

/// What the program calls itself in its file, and its picture. Both are read as data: nothing of the
/// program is run. Only for a file on a disk of this computer, not for one on the network or a device.
pub fn describe(path: &str) -> Described {
    let on_a_disk = matches!(path.as_bytes(), [drive, b':', b'\\', ..] if drive.is_ascii_alphabetic());
    if cfg!(test) || !on_a_disk {
        return Described::default();
    }
    Described { name: own_name(path), icon: unsafe { picture(path) } }
}
/// The description the file carries, as Task Manager shows it, or else the name of the product.
fn own_name(path: &str) -> Option<String> {
    unsafe {
        let file = wide(path);
        let size = GetFileVersionInfoSizeW(PCWSTR(file.as_ptr()), None);
        let mut data = vec![0u8; size as usize];
        if size == 0 || GetFileVersionInfoW(PCWSTR(file.as_ptr()), None, size, data.as_mut_ptr() as *mut c_void).is_err() {
            return None;
        }
        let (mut at, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
        // the texts are kept by language and code page; the first pair there is will do
        if !VerQueryValueW(data.as_ptr() as *const c_void, w!("\\VarFileInfo\\Translation"), &mut at, &mut len).as_bool() || len < 4 {
            return None;
        }
        let language = std::slice::from_raw_parts(at as *const u16, 2).to_vec();
        ["FileDescription", "ProductName"].into_iter().find_map(|field| {
            let key = wide(&format!("\\StringFileInfo\\{:04x}{:04x}\\{field}", language[0], language[1]));
            if !VerQueryValueW(data.as_ptr() as *const c_void, PCWSTR(key.as_ptr()), &mut at, &mut len).as_bool() || at.is_null() {
                return None;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(at as *const u16, len as usize));
            Some(text.trim_matches(['\0', ' ']).to_string()).filter(|t| !t.is_empty())
        })
    }
}
/// The first icon of the file as width, height and RGBA.
unsafe fn picture(path: &str) -> Option<(usize, usize, Vec<u8>)> {
    let file = wide(path);
    let mut icon = HICON::default();
    if ExtractIconExW(PCWSTR(file.as_ptr()), 0, Some(&mut icon), None, 1) == 0 || icon.is_invalid() {
        return None;
    }
    let mut info = ICONINFO::default();
    let found = GetIconInfo(icon, &mut info).is_ok();
    let dc = GetDC(None);
    // every bitmap as four bytes a pixel, top row first
    let read = |bitmap: HBITMAP| {
        let mut b = BITMAP::default();
        if bitmap.is_invalid() || GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut b as *mut _ as *mut c_void)) == 0 {
            return None;
        }
        let (w, h) = (b.bmWidth, b.bmHeight);
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let mut how = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut px = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
        let rows = GetDIBits(dc, bitmap, 0, h as u32, Some(px.as_mut_ptr() as *mut c_void), &mut how, DIB_RGB_COLORS);
        (w > 0 && h > 0 && rows == h).then_some((w as usize, h as usize, px))
    };
    let (color, mask) = if found { (read(info.hbmColor), read(info.hbmMask)) } else { (None, None) };
    ReleaseDC(None, dc);
    for bitmap in [info.hbmColor, info.hbmMask] {
        if !bitmap.is_invalid() {
            let _ = DeleteObject(bitmap.into());
        }
    }
    let _ = DestroyIcon(icon);
    let (w, h, mut px) = color?;
    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.swap(0, 2)); // from blue, green, red
    if px.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        // an old icon: what is see-through is told by a second picture, white where nothing is drawn
        let solid = |i: usize| mask.as_ref().filter(|m| (m.0, m.1) == (w, h)).is_none_or(|m| m.2[i * 4] == 0);
        for (i, p) in px.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            p[3] = if solid(i) { 255 } else { 0 };
        }
    }
    Some((w, h, px))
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
