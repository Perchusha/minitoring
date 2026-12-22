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

/// `owner`: a window that must always stay right below this one.
pub fn create(extra: WINDOW_EX_STYLE, owner: Option<HWND>) -> Result<HWND> {
    let ex = WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | extra;
    unsafe { CreateWindowExW(ex, CLASS, w!(""), WS_POPUP, 0, 0, 1, 1, owner, None, Some(GetModuleHandleW(None)?.into()), None) }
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
/// Nothing for a window that is minimized or too small to hold the overlay.
pub fn inside_window(h: HWND) -> Option<Area> {
    unsafe {
        if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() {
            return None;
        }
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

pub struct OverlayWindow {
    pub hwnd: HWND,
    pub at: POINT,
}
impl OverlayWindow {
    pub fn new() -> Result<Self> {
        Ok(Self { hwnd: create(WINDOW_EX_STYLE(0), None)?, at: POINT::default() })
    }
    pub fn show_picture(&mut self, cv: &Canvas, at: POINT) -> Result<()> {
        self.at = at;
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
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            std::ptr::copy_nonoverlapping(cv.px.as_ptr(), bits as *mut u32, cv.px.len());
            let old = SelectObject(dc, bmp.into());
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                SourceConstantAlpha: 255,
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
        unsafe {
            let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
    /// Games can put themselves above; this brings the overlay back without touching the focus.
    pub fn raise(&self) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}
impl Drop for OverlayWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
