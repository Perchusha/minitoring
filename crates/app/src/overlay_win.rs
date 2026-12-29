//! The overlay window: a picture on top of everything that clicks go through.
use minitoring_core::{canvas::Canvas, config::Place};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const CLASS: PCWSTR = w!("MinitoringOverlay");

pub fn register_class() {
    unsafe extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        DefWindowProcW(h, m, w, l)
    }
    unsafe {
        let c = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&c);
    }
}

pub fn create(extra: WINDOW_EX_STYLE) -> Result<HWND> {
    let ex = WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | extra;
    unsafe { CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None) }
}

pub fn is_topmost(h: HWND) -> bool {
    unsafe { GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0 }
}
/// Without touching the order of the windows, which `ShowWindow` may do.
pub fn set_visible(h: HWND, on: bool) {
    let what = if on { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW };
    unsafe {
        let _ = SetWindowPos(h, None, 0, 0, 0, 0, what | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

/// The area whose edge the overlay keeps to: the inside of a game's window, or the whole screen.
pub struct Area {
    pub rect: RECT,
    pub scale: f32,
}
unsafe fn monitor(m: HMONITOR) -> Area {
    let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(m, &mut i);
    let (mut x, mut y) = (96, 96);
    let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y);
    Area { rect: i.rcMonitor, scale: x as f32 / 96.0 }
}
pub fn primary_screen() -> Area {
    unsafe { monitor(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY)) }
}
/// The whole screen that the window is on.
pub fn screen_of(h: HWND) -> Area {
    unsafe { monitor(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)) }
}
/// Is it neither minimized nor hidden, nor on another virtual desktop?
pub fn is_open(h: HWND) -> bool {
    unsafe { !IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() && !minitoring_win::is_cloaked(h) }
}
/// Nothing for a window that is not open or too small to hold the overlay.
pub fn inside_window(h: HWND) -> Option<Area> {
    if !is_open(h) {
        return None;
    }
    unsafe {
        let (mut c, mut at) = (RECT::default(), POINT::default());
        GetClientRect(h, &mut c).ok()?;
        ClientToScreen(h, &mut at).ok().ok()?;
        let scale = monitor(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST)).scale;
        let big_enough = c.right as f32 >= 480.0 * scale && c.bottom as f32 >= 200.0 * scale;
        big_enough.then_some(Area { rect: RECT { left: at.x, top: at.y, right: at.x + c.right, bottom: at.y + c.bottom }, scale })
    }
}
impl Area {
    pub fn origin(&self, place: Place, w: i32) -> POINT {
        let (mx, my) = ((18.0 * self.scale) as i32, (16.0 * self.scale) as i32);
        let x = match place {
            Place::Left => self.rect.left + mx,
            Place::Center => (self.rect.left + self.rect.right - w) / 2,
            Place::Right => self.rect.right - mx - w,
        };
        POINT { x, y: self.rect.top + my }
    }
}

/// The windows right above `h`, the nearest first.
fn above(h: HWND) -> impl Iterator<Item = HWND> {
    let up = |w: HWND| unsafe { GetWindow(w, GW_HWNDPREV).ok() };
    std::iter::successors(up(h), move |w| up(*w)).take(1000) // the order can change on the way
}
/// Moves windows that belong together, the lowest first, right below the window `after`. They have no
/// owner that would keep them in order: Windows refuses to move such a pair once it has come apart.
fn insert(windows: &[HWND], after: HWND) {
    for h in windows {
        unsafe {
            let _ = SetWindowPos(*h, Some(after), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
/// Puts the windows on top of everything without touching the focus. Unless `anyway`, only if something
/// is wrong: games can put themselves above.
pub fn put_on_top(windows: &[HWND], game: HWND, anyway: bool) {
    let mut over = above(game); // the search goes on from the last one found, so their order counts too
    if anyway || !windows.iter().all(|h| is_topmost(*h) && (game.is_invalid() || over.any(|w| w == *h))) {
        insert(windows, HWND_TOPMOST);
    }
}
/// Puts the windows right above the game, below everything that covers it.
pub fn put_above(windows: &[HWND], game: HWND) {
    let top = is_topmost(game);
    // Right above a game Windows keeps a hidden window of the same game, for text input. With the overlay
    // between the two, the game can no longer put itself on top of the others.
    let hidden = |w: &HWND| unsafe { !IsWindowVisible(*w).as_bool() && GetWindow(*w, GW_OWNER).is_ok_and(|o| o == game) };
    if windows.iter().all(|h| is_topmost(*h) == top) && above(game).skip_while(hidden).take(windows.len()).eq(windows.iter().copied()) {
        return;
    }
    match above(game).find(|w| !hidden(w) && !windows.contains(w)) {
        Some(w) if is_topmost(w) == top => insert(windows, w),
        _ => {
            // nothing of its kind is above it
            insert(windows, HWND_TOPMOST);
            if !top {
                insert(windows, HWND_NOTOPMOST);
            }
        }
    }
}

pub struct OverlayWindow {
    pub hwnd: HWND,
    /// Where its picture belongs. On the way in and out, and while it changes its shape, the window is
    /// somewhere near.
    pub at: POINT,
}
impl OverlayWindow {
    pub fn new() -> Result<Self> {
        Ok(Self { hwnd: create(WINDOW_EX_STYLE(0))?, at: POINT::default() })
    }
    /// Puts the picture on screen at `at`, `alpha` of 255 as solid.
    pub fn show_picture(&self, cv: &Canvas, at: POINT, alpha: u8) -> Result<()> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let head = BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: cv.w as i32,
                biHeight: -(cv.h as i32),
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            };
            let info = BITMAPINFO { bmiHeader: head, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).inspect_err(|_| {
                let _ = DeleteDC(dc);
            })?;
            std::ptr::copy_nonoverlapping(cv.px.as_ptr(), bits as *mut u32, cv.px.len());
            let old = SelectObject(dc, bmp.into());
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
                ..Default::default()
            };
            let size = SIZE { cx: cv.w as i32, cy: cv.h as i32 };
            let r = UpdateLayeredWindow(
                self.hwnd,
                None,
                Some(&at),
                Some(&size),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            r
        }
    }
    pub fn move_to(&mut self, at: POINT) {
        self.at = at;
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, at.x, at.y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
    pub fn set_visible(&self, on: bool) {
        set_visible(self.hwnd, on);
    }
    /// Is `h` what the person sees around the middle of the overlay? Overlays don't count: clicks go through them.
    pub fn is_over(&self, h: HWND, size: (i32, i32)) -> bool {
        unsafe { GetAncestor(WindowFromPoint(POINT { x: self.at.x + size.0 / 2, y: self.at.y + size.1 / 2 }), GA_ROOT) == h }
    }
}
impl Drop for OverlayWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
