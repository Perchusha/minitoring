//! The moving graph. We draw each piece of the line once, ten times a second, onto a long strip.
//! The Windows compositor slides the strip on every screen refresh, so the motion is as smooth as
//! the monitor allows while this program sleeps.
use crate::{
    overlay_win,
    util::{now, qpc_freq},
};
use minitoring_core::{graph::Graph, motion::FADE, overlay::Rect};
use windows::core::{Interface, Result};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*, DirectComposition::*, Dxgi::Common::*, Dxgi::IDXGIDevice};
use windows::Win32::UI::WindowsAndMessaging::*;

/// The picture runs this far behind, so every frame is known before its place slides into view.
pub const DELAY: f64 = 0.3;
const SPEED: f64 = 40.0; // px per second at 100% scaling

/// Made once and kept: Windows never gives back all the memory of a drawing device, so making a new
/// one each time the graph is shown would add 1.5 MB every time.
#[derive(Clone)]
pub struct Device {
    dc: ID3D11DeviceContext,
    comp: IDCompositionDesktopDevice,
}
impl Device {
    pub fn new() -> Result<Self> {
        unsafe {
            // the software device is enough for a few pixels and doesn't load the graphics driver
            let (mut dev, mut dc) = (None, None);
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_WARP,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED,
                None,
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut dc),
            )?;
            let dxgi: IDXGIDevice = dev.unwrap().cast()?;
            Ok(Self { dc: dc.unwrap(), comp: DCompositionCreateDevice2(&dxgi)? })
        }
    }
}

pub struct GraphWindow {
    pub hwnd: HWND,
    dc: ID3D11DeviceContext,
    comp: IDCompositionDesktopDevice,
    strip: IDCompositionSurface,
    visual: IDCompositionVisual2,
    target: IDCompositionTarget,
    _root: IDCompositionVisual2,
    /// How solid the whole graph is.
    look: IDCompositionEffectGroup,
    opacity: f32,
    pub graph: Graph,
    w: i64,
    strip_w: i64,
    base: i64,
    drawn: i64,
    buf: Vec<u32>,
}

impl GraphWindow {
    pub fn new(d: Device, origin: POINT, r: Rect, scale: f32) -> Result<Self> {
        let hwnd = overlay_win::create(WS_EX_NOREDIRECTIONBITMAP)?;
        Self::fill(hwnd, d, origin, r, scale).inspect_err(|_| {
            let _ = unsafe { DestroyWindow(hwnd) }; // the second time does nothing, if `Drop` was first
        })
    }
    fn fill(hwnd: HWND, d: Device, origin: POINT, r: Rect, scale: f32) -> Result<Self> {
        unsafe {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            SetWindowPos(hwnd, None, origin.x + r.x, origin.y + r.y, r.w, r.h, SWP_NOACTIVATE | SWP_NOZORDER)?;
            let Device { dc, comp } = d;
            let target = comp.CreateTargetForHwnd(hwnd, true)?;
            let (root, visual) = (comp.CreateVisual()?, comp.CreateVisual()?);
            let strip_w = r.w as i64 * 3;
            let strip = comp.CreateSurface(strip_w as u32, r.h as u32, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_ALPHA_MODE_PREMULTIPLIED)?;
            visual.SetContent(&strip)?;
            visual.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
            root.AddVisual(&visual, true, None)?;
            // nothing of it shows until it is told how solid to be: it may have to wait, or to come in softly
            let look = comp.CreateEffectGroup()?;
            look.SetOpacity2(0.0)?;
            root.SetEffect(&look)?;
            target.SetRoot(&root)?;
            let graph = Graph::new(SPEED * scale as f64, r.h as usize, 1.4 * scale, 20.0);
            let mut g = Self {
                hwnd,
                dc,
                comp,
                strip,
                visual,
                target,
                _root: root,
                look,
                opacity: 0.0,
                graph,
                w: r.w as i64,
                strip_w,
                base: 0,
                drawn: 0,
                buf: Vec::new(),
            };
            g.restart()?;
            Ok(g)
        }
    }
    pub fn place(&self, origin: POINT, r: Rect) {
        unsafe {
            let _ = SetWindowPos(self.hwnd, None, origin.x + r.x, origin.y + r.y, 0, 0, SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOSIZE);
        }
    }
    pub fn set_visible(&self, on: bool) {
        overlay_win::set_visible(self.hwnd, on);
    }
    /// How solid the graph is, 0 to 1. `softly`: Windows takes it there by itself, in `FADE` seconds.
    pub fn set_opacity(&mut self, to: f32, softly: bool) -> Result<()> {
        if to == self.opacity {
            return Ok(());
        }
        unsafe {
            if softly {
                let a = self.comp.CreateAnimation()?;
                a.AddCubic(0.0, self.opacity, (to - self.opacity) / FADE as f32, 0.0, 0.0)?;
                a.End(FADE, to)?;
                self.look.SetOpacity(&a)?;
            } else {
                self.look.SetOpacity2(to)?;
            }
            self.opacity = to;
            self.comp.Commit()
        }
    }
    fn upload(&mut self, from: i64, to: i64) -> Result<()> {
        let (n, h) = ((to - from) as usize, self.graph.h);
        self.graph.draw(self.base + from, n, &mut self.buf);
        unsafe {
            let r = RECT { left: from as i32, top: 0, right: to as i32, bottom: h as i32 };
            let mut at = POINT::default();
            let tex: ID3D11Texture2D = self.strip.BeginDraw(Some(&r), &mut at)?;
            let b = D3D11_BOX {
                left: at.x as u32,
                top: at.y as u32,
                front: 0,
                right: (at.x + n as i32) as u32,
                bottom: (at.y + h as i32) as u32,
                back: 1,
            };
            self.dc.UpdateSubresource(&tex, 0, Some(&b), self.buf.as_ptr() as *const _, n as u32 * 4, 0);
            self.strip.EndDraw()
        }
    }
    /// Starts the strip over from what is on screen right now. The motion is tied to the clock,
    /// not to the moment of this call, so nothing jumps.
    pub fn restart(&mut self) -> Result<()> {
        self.base = self.graph.column_at(now() - DELAY) - self.w;
        self.upload(0, self.strip_w)?;
        self.drawn = self.complete();
        let speed = self.graph.speed;
        // the moment when columns base .. base + w exactly fill the window
        let start = ((self.base + self.w) as f64 / speed + DELAY) * qpc_freq();
        let run = (self.strip_w - self.w) as f64 / speed;
        unsafe {
            let a = self.comp.CreateAnimation()?;
            a.SetAbsoluteBeginTime(start as i64)?;
            a.AddCubic(0.0, 0.0, -speed as f32, 0.0, 0.0)?;
            a.End(run, -((self.strip_w - self.w) as f32))?;
            self.visual.SetOffsetX(&a)?;
            self.comp.Commit()
        }
    }
    /// How much of the strip can no longer change: up to the last frame we know of.
    fn complete(&self) -> i64 {
        let last = self.graph.last_time().map_or(0, |t| self.graph.column_at(t) - self.base);
        last.clamp(0, self.strip_w)
    }
    /// Called ten times a second, after new frames were pushed into `graph`.
    pub fn advance(&mut self, rescaled: bool) -> Result<()> {
        let right_edge = self.graph.column_at(now() - DELAY) - self.base;
        if rescaled || right_edge > self.strip_w - self.w / 4 {
            return self.restart();
        }
        let done = self.complete();
        if done > self.drawn {
            // the last column was only half known, so it is drawn again
            self.upload((self.drawn - 1).max(0), done.min(self.strip_w))?;
            self.drawn = done;
            unsafe { self.comp.Commit()? };
        }
        Ok(())
    }
}
impl Drop for GraphWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = self.target.SetRoot(None);
            let _ = self.comp.Commit();
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
