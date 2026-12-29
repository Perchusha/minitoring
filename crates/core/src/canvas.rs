//! A small software canvas: rounded boxes and text, premultiplied BGRA.
use ab_glyph::{point, Font, FontRef, PxScale};

pub type Rgb = [u8; 3];

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// Mixes `rgb` at `cov` (0..1) over a premultiplied pixel.
pub fn over(dst: &mut u32, rgb: Rgb, cov: f32) {
    let d = dst.to_le_bytes(); // B G R A
    let mix = |s: u8, d: u8| (s as f32 * cov + d as f32 * (1.0 - cov) + 0.5) as u8;
    *dst = u32::from_le_bytes([mix(rgb[2], d[0]), mix(rgb[1], d[1]), mix(rgb[0], d[2]), mix(255, d[3])]);
}

/// How much of the pixel at `x`, `y` lies inside a box with rounded corners: it begins at `left` and at
/// the top, and is `w` wide and `h` high.
pub fn in_box(x: usize, y: usize, left: f32, w: f32, h: f32, radius: f32) -> f32 {
    let (hw, hh) = (w / 2.0, h / 2.0);
    let r = radius.min(hw).min(hh);
    let dx = ((x as f32 + 0.5 - left - hw).abs() - (hw - r)).max(0.0);
    let dy = ((y as f32 + 0.5 - hh).abs() - (hh - r)).max(0.0);
    (r - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0)
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![0; w * h] }
    }
    /// Fills the whole canvas as one box with rounded corners.
    pub fn rounded_box(&mut self, radius: f32, rgb: Rgb, alpha: f32) {
        for y in 0..self.h {
            for x in 0..self.w {
                let cov = in_box(x, y, 0.0, self.w as f32, self.h as f32, radius);
                over(&mut self.px[y * self.w + x], rgb, cov * alpha);
            }
        }
    }
    /// The same picture, only `k` (0 to 1) as solid.
    pub fn dimmed(&self, k: f32) -> Canvas {
        let k = (k.clamp(0.0, 1.0) * 256.0) as u32;
        // two channels at a time: each has 16 bits of room, and 255 * 256 fits into them
        let pair = |p: u32| (((p & 0x00FF_00FF) * k) >> 8) & 0x00FF_00FF;
        Canvas { w: self.w, h: self.h, px: self.px.iter().map(|p| pair(*p) | pair(p >> 8) << 8).collect() }
    }
}

/// A font at one size. `px` means the same as CSS `font-size`.
pub struct Text<'a> {
    font: &'a FontRef<'a>,
    scale: PxScale,
    k: f32,
    pub ascent: f32,
    pub descent: f32,
}

impl<'a> Text<'a> {
    pub fn new(font: &'a FontRef<'a>, px: f32) -> Self {
        let k = px / font.units_per_em().unwrap_or(1000.0);
        let scale = PxScale::from(font.height_unscaled() * k);
        Self { font, scale, k, ascent: font.ascent_unscaled() * k, descent: -font.descent_unscaled() * k }
    }
    pub fn width(&self, s: &str) -> f32 {
        s.chars().map(|c| self.font.h_advance_unscaled(self.font.glyph_id(c)) * self.k).sum()
    }
    pub fn draw(&self, cv: &mut Canvas, mut x: f32, baseline: f32, s: &str, rgb: Rgb) {
        for c in s.chars() {
            let id = self.font.glyph_id(c);
            if let Some(o) = self.font.outline_glyph(id.with_scale_and_position(self.scale, point(x, baseline))) {
                let b = o.px_bounds();
                let (bx, by) = (b.min.x as i32, b.min.y as i32);
                o.draw(|gx, gy, cov| {
                    let (px, py) = (bx + gx as i32, by + gy as i32);
                    if px >= 0 && py >= 0 && (px as usize) < cv.w && (py as usize) < cv.h {
                        // light text on dark looks thin with plain coverage; lift the edges a little
                        over(&mut cv.px[py as usize * cv.w + px as usize], rgb, cov.clamp(0.0, 1.0).powf(0.8));
                    }
                });
            }
            x += self.font.h_advance_unscaled(id) * self.k;
        }
    }
}
