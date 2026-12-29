//! The icon next to the clock and its menu.
use crate::util::wide;
use minitoring_core::{
    config::{Config, Place, View},
    words::{fill, Words},
};
use windows::core::{s, w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CALLBACK: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Toggle,
    View(View),
    Place(Place),
    /// Mark the program that was active last as a game, or take the mark off.
    ToggleGame,
    Settings,
    Quit,
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}
fn copy(dst: &mut [u16], s: &str) {
    for (d, c) in dst.iter_mut().zip(s.encode_utf16().take(120).chain([0])) {
        *d = c;
    }
}

/// Adds the icon, or updates it. `on`: is the overlay shown.
/// False if it could not be done.
pub fn update(hwnd: HWND, on: bool, key: &str, w: &Words) -> bool {
    unsafe {
        let mut d = data(hwnd);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = CALLBACK;
        let id = PCWSTR(if on { 1 } else { 2 } as *const u16);
        let (cx, cy) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(h) = GetModuleHandleW(None).and_then(|m| LoadImageW(Some(m.into()), id, IMAGE_ICON, cx, cy, LR_SHARED)) {
            d.hIcon = HICON(h.0);
        }
        let hint = if key.is_empty() { String::new() } else { format!("\n{}", fill(if on { w.tip_hide } else { w.tip_show }, &[&key])) };
        copy(&mut d.szTip, &format!("Minitoring{hint}"));
        Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() || Shell_NotifyIconW(NIM_ADD, &d).as_bool()
    }
}
pub fn remove(hwnd: HWND) {
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &data(hwnd)) };
}
pub fn balloon(hwnd: HWND, warning: bool, title: &str, text: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = if warning { NIIF_WARNING } else { NIIF_INFO };
    copy(&mut d.szInfoTitle[..63], title);
    for (d, c) in d.szInfo[..255].iter_mut().zip(text.encode_utf16().take(250).chain([0])) {
        *d = c;
    }
    let _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

/// Lets the menu follow the dark theme of Windows. These two functions have no names, only numbers.
pub fn allow_dark_menu() {
    unsafe {
        let Ok(m) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        let ordinal = |n: usize| GetProcAddress(m, windows::core::PCSTR(n as *const u8));
        if GetProcAddress(m, s!("OpenThemeData")).is_none() {
            return;
        }
        if let (Some(set), Some(flush)) = (ordinal(135), ordinal(136)) {
            let set: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(set);
            let flush: unsafe extern "system" fn() = std::mem::transmute(flush);
            set(1);
            flush();
        }
    }
}

/// Shows the menu and waits for a choice. `app`: the last active program and whether it counts as a game.
pub fn menu(hwnd: HWND, cfg: &Config, app: Option<(String, bool)>, w: &Words) -> Option<Command> {
    let mut commands = Vec::new();
    unsafe {
        let m = CreatePopupMenu().ok()?;
        let mut add = |text: String, checked: bool, radio: bool, c: Command| {
            commands.push(c);
            let t = wide(&text);
            let item = MENUITEMINFOW {
                cbSize: size_of::<MENUITEMINFOW>() as u32,
                fMask: MIIM_ID | MIIM_STRING | MIIM_STATE | MIIM_FTYPE,
                fType: if radio { MFT_RADIOCHECK } else { MFT_STRING },
                fState: if checked { MFS_CHECKED } else { MFS_UNCHECKED },
                wID: commands.len() as u32,
                dwTypeData: windows::core::PWSTR(t.as_ptr() as *mut _),
                ..Default::default()
            };
            let _ = InsertMenuItemW(m, u32::MAX, true, &item);
        };
        let line = || AppendMenuW(m, MF_SEPARATOR, 0, None);
        let head = |t: &str, key: String| {
            let t = wide(&if key.is_empty() { t.to_string() } else { format!("{t}\t{key}") });
            AppendMenuW(m, MF_STRING | MF_GRAYED, 0, PCWSTR(t.as_ptr()))
        };
        let k = &cfg.hotkeys;
        add(format!("{}\t{}", w.show_overlay, k.toggle), cfg.visible, false, Command::Toggle);
        let _ = line();
        let _ = head(w.view, k.next_view.to_string());
        for v in View::ALL {
            add(w.view(v).into(), cfg.view == v, true, Command::View(v));
        }
        let _ = line();
        let _ = head(w.position, k.next_place.to_string());
        for p in Place::ALL {
            add(w.place(p).into(), cfg.place == p, true, Command::Place(p));
        }
        let _ = line();
        if let Some((name, game)) = app {
            add(fill(w.is_a_game, &[&name.replace('&', "&&")]), game, false, Command::ToggleGame);
            let _ = line();
        }
        add(w.settings_menu.into(), false, false, Command::Settings);
        add(w.quit.into(), false, false, Command::Quit);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(hwnd); // without this the menu doesn't close on a click elsewhere
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
        let _ = DestroyMenu(m);
        commands.get((r.0 as usize).checked_sub(1)?).copied()
    }
}
