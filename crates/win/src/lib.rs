//! Telling games from other programs. Shared by the overlay and the settings window.
pub mod system;

pub use minitoring_core::games::Kind;
use minitoring_core::games::{self, Rule};
use std::path::Path;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Full path of a running program. Works for protected games too: it needs no access to their memory.
pub fn process_path(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok {
            String::from_utf16_lossy(&buf[..n as usize])
        } else {
            String::new()
        }
    }
}

/// The person's own choice, then what is known by name and folder, then what Windows itself has
/// recognised, then the traces of game engines.
pub fn classify(path: &str, rules: &[Rule]) -> Kind {
    match games::by_path(path, rules) {
        Kind::Unknown if in_windows_game_list(path) || has_engine_files(path) => Kind::Game,
        k => k,
    }
}

fn has_engine_files(path: &str) -> bool {
    Path::new(path).parent().is_some_and(|d| {
        ["UnityPlayer.dll", "steam_api64.dll", "steam_api.dll", "EOSSDK-Win64-Shipping.dll"].iter().any(|f| d.join(f).exists())
    })
}

/// Windows keeps a list of the games it has seen, for Game Mode. Entries without a title id are
/// guesses (it holds stray programs from Downloads), so they don't count.
fn in_windows_game_list(path: &str) -> bool {
    unsafe {
        let mut root = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, w!("System\\GameConfigStore\\Children"), None, KEY_READ, &mut root).is_err() {
            return false;
        }
        let text = |sub: PCWSTR, name: PCWSTR| {
            let mut buf = [0u16; 1024];
            let mut n = size_of_val(&buf) as u32;
            RegGetValueW(root, sub, name, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr() as *mut _), Some(&mut n))
                .is_ok()
                .then(|| String::from_utf16_lossy(&buf[..(n as usize / 2).saturating_sub(1)]))
        };
        let mut found = false;
        for i in 0.. {
            let mut sub = [0u16; 128];
            let mut n = sub.len() as u32;
            if RegEnumKeyExW(root, i, Some(PWSTR(sub.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                break;
            }
            let sub = PCWSTR(sub.as_ptr());
            if text(sub, w!("MatchedExeFullPath")).is_some_and(|p| games::same_path(&p, path)) {
                found |= text(sub, w!("TitleId")).is_some_and(|t| !t.is_empty());
            }
        }
        let _ = RegCloseKey(root);
        found
    }
}

/// Does the window cover its whole monitor, as a full-screen or borderless game does?
pub fn is_fullscreen(h: HWND) -> bool {
    unsafe {
        let mut r = RECT::default();
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        if GetWindowRect(h, &mut r).is_err() || !GetMonitorInfoW(m, &mut i).as_bool() {
            return false;
        }
        let s = i.rcMonitor;
        r.left <= s.left && r.top <= s.top && r.right >= s.right && r.bottom >= s.bottom
    }
}

/// Hidden by Windows itself: on another virtual desktop, or a store app that sleeps.
pub fn is_cloaked(h: HWND) -> bool {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as *mut _, 4) };
    cloaked != 0
}

/// Windows a person would call open, minimized ones too, from the top one down.
pub fn open_windows() -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut Vec<HWND>);
        let tool = GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
        if IsWindowVisible(h).as_bool() && !tool && !is_cloaked(h) && GetWindowTextLengthW(h) > 0 {
            out.push(h);
        }
        true.into()
    }
    let mut out: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize)) };
    out
}

/// Programs that have a window open now, by full path.
pub fn open_programs() -> Vec<String> {
    let mut pids: Vec<u32> = Vec::new();
    for h in open_windows() {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        if !pids.contains(&pid) {
            pids.push(pid);
        }
    }
    let mut paths: Vec<String> = pids.into_iter().map(process_path).filter(|p| !p.is_empty() && !games::is_system(p)).collect();
    paths.sort_by_key(|p| games::file_name(p).to_lowercase());
    paths.dedup_by(|a, b| games::same_path(a, b));
    paths
}
