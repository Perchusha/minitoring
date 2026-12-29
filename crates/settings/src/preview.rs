//! The overlay as it will look in a game: drawn by the same code, with made-up numbers, on a made-up screen.
use crate::widgets::*;
use eframe::egui::*;
use minitoring_core::{
    canvas::over,
    config::{Config, Metrics, Place},
    graph::Graph,
    overlay::{Picture, Readings, Room, Scene, Unit, MINT as GRAPH},
    words::{fill, Words},
};

/// The gap between the overlay and the edges of the made-up screen.
const EDGE_GAP: f32 = 10.0;

#[derive(Default)]
pub struct Preview {
    scene: Option<Scene>,
    picture: Option<TextureHandle>,
    backdrop: Option<TextureHandle>,
}

fn sample() -> Readings {
    Readings {
        cpu: Unit { temp: Some(56.0), load: Some(33.0), power: Some(67.0) },
        gpu: Unit { temp: Some(63.0), load: Some(98.0), power: Some(324.0) },
        fps: Some(196),
        low01: Some(121),
        low1: Some(150),
        core: Some(97.0),
        clock: Some(2850.0),
        vram: Some(9.2),
        ram: Some(18.4),
        frame_time: Some(5.1),
        time: Some((21, 5)),
    }
}

/// A calm line with two slow frames, as wide as the graph.
fn draw_graph(p: &mut Picture, scale: f32) {
    let Some(at) = p.graph else { return };
    let speed = 40.0 * scale as f64;
    let mut graph = Graph::new(speed, at.h as usize, 1.4 * scale, 60.0);
    let end = at.w as f64 / speed + 1.0;
    let (mut t, mut seed) = (0.0f64, 7u32);
    while t < end {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let slow = [(0.38, 8.6), (0.74, 11.5)].iter().find(|s| (s.0 * end..s.0 * end + 0.006).contains(&t)).map(|s| s.1);
        let ms = slow.unwrap_or(4.7 + (seed >> 24) as f64 / 255.0 + (t * 3.0).sin() * 0.25);
        t += ms / 1000.0;
        graph.push(t, Some(ms as f32));
    }
    let mut line = Vec::new();
    graph.draw((0.5 * speed) as i64, at.w as usize, &mut line);
    for (i, s) in line.iter().enumerate().filter(|(_, s)| **s != 0) {
        let (x, y) = (at.x as usize + i % at.w as usize, at.y as usize + i / at.w as usize);
        if let Some(px) = p.canvas.px.get_mut(y * p.canvas.w + x) {
            over(px, GRAPH, (s >> 24) as f32 / 255.0);
        }
    }
}

/// The picture of the overlay for these settings, at `scale` pixels for each of its own.
pub fn picture(cfg: &Config, scale: f32) -> (Scene, ColorImage) {
    let (r, mut room) = (sample(), Room::default());
    room.update(&r, 0.0);
    let scene = Scene::new(cfg, &r, &room, scale);
    let mut p = scene.draw();
    draw_graph(&mut p, scale * cfg.font_px as f32 / 13.0);
    // blue, green, red and how solid, already multiplied by it
    let px = p.canvas.px.iter().map(|v| v.to_le_bytes()).map(|[b, g, r, a]| Color32::from_rgba_premultiplied(r, g, b, a)).collect();
    (scene, ColorImage::new([p.canvas.w, p.canvas.h], px))
}

/// An evening sky over hills, something a game could show.
fn backdrop(w: usize, h: usize) -> ColorImage {
    let mix = |a: [f32; 3], b: [f32; 3], k: f32| [0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * k.clamp(0.0, 1.0));
    let hills = [(0.72, 0.16, 5.5, 0.6, [48.0, 68.0, 82.0]), (0.86, 0.09, 8.0, 2.1, [33.0, 51.0, 62.0])];
    let pixel = |i: usize| {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let mut c = mix([20.0, 32.0, 42.0], [78.0, 105.0, 118.0], y);
        for (base, height, freq, shift, color) in hills {
            let top = base - height * ((x * freq + shift).sin() * 0.6 + (x * freq * 2.3 + shift).sin() * 0.4);
            c = mix(c, color, (y - top) * h as f32 + 0.5);
        }
        Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8)
    };
    ColorImage::new([w, h], (0..w * h).map(pixel).collect())
}

impl Preview {
    /// How wide the overlay is with the settings shown last, in pixels of the screen.
    pub fn width_px(&self) -> u32 {
        self.picture.as_ref().map_or(0, |t| t.resolution()[0] as u32)
    }

    /// Draws the strip. Returns the place the person clicked: a third of the strip stands for each.
    pub fn show(&mut self, ui: &mut Ui, cfg: &Config, w: &Words, height: f32) -> Option<Place> {
        let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::CLICK);
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp).round() as usize, (rect.height() * ppp).round() as usize];
        if self.backdrop.as_ref().is_none_or(|t| t.resolution() != size) && size[0] * size[1] > 0 {
            self.backdrop = Some(ui.ctx().load_texture("backdrop", backdrop(size[0], size[1]), TextureOptions::LINEAR));
        }
        if let Some(t) = &self.backdrop {
            Image::from_texture(load::SizedTexture::from_handle(t)).corner_radius(12).paint_at(ui, rect);
        }
        ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(1.0, LINE), StrokeKind::Inside);
        let (scene, image) = picture(cfg, ppp);
        if self.scene.as_ref() != Some(&scene) || self.picture.is_none() {
            match &mut self.picture {
                Some(t) => t.set(image, TextureOptions::LINEAR),
                None => self.picture = Some(ui.ctx().load_texture("overlay", image, TextureOptions::LINEAR)),
            }
            self.scene = Some(scene);
        }
        // the words stand on a dark chip, so they can be read on the sky and on the hills alike
        let note = |text: String, align: Align2| {
            let g = ui.painter().layout_no_wrap(text, font(11.0), Color32::WHITE);
            let size = g.size() + vec2(16.0, 4.0);
            let left = if align == Align2::LEFT_BOTTOM { rect.left() + 10.0 } else { rect.right() - 10.0 - size.x };
            let chip = Rect::from_min_size(pos2(left, rect.bottom() - 8.0 - size.y), size);
            ui.painter().rect_filled(chip, CornerRadius::same(10), Color32::from_black_alpha(140));
            ui.painter().galley(chip.min + vec2(8.0, 2.0), g, Color32::WHITE);
        };
        // the words go to the corner the overlay is not in
        let corner = if cfg.place == Place::Left { Align2::RIGHT_BOTTOM } else { Align2::LEFT_BOTTOM };
        match &self.picture {
            _ if *cfg.metrics() == Metrics::NOTHING => {
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, w.preview_empty, font(13.0), Color32::from_white_alpha(220));
            }
            Some(t) => {
                let full = vec2(t.resolution()[0] as f32, t.resolution()[1] as f32) / ppp;
                let room = rect.shrink(EDGE_GAP).size();
                // one that doesn't fit is shown smaller, and the strip says so
                let k = (room.x / full.x).min(room.y / full.y).min(1.0);
                let shown = full * k;
                let x = match cfg.place {
                    Place::Left => rect.left() + EDGE_GAP,
                    Place::Center => rect.center().x - shown.x / 2.0,
                    Place::Right => rect.right() - EDGE_GAP - shown.x,
                };
                // on whole pixels, so that the text stays as sharp as in a game
                let min = pos2((x * ppp).round() / ppp, ((rect.top() + EDGE_GAP) * ppp).round() / ppp);
                let tint = if cfg.visible { Color32::WHITE } else { Color32::from_white_alpha(90) };
                ui.painter().image(t.id(), Rect::from_min_size(min, shown), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), tint);
                note(if k < 1.0 { fill(w.preview_scaled, &[&((k * 100.0).round() as u32)]) } else { w.preview.to_string() }, corner);
            }
            None => {}
        }
        let clicked = r.clicked().then(|| r.interact_pointer_pos()).flatten();
        r.on_hover_cursor(CursorIcon::PointingHand).on_hover_text(w.preview_move);
        clicked.map(|p| Place::ALL[(((p.x - rect.left()) / rect.width() * 3.0) as usize).min(2)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use minitoring_core::config::View;

    #[test]
    fn the_same_picture_as_in_a_game() {
        let mut cfg = Config::default();
        let (_, line) = picture(&cfg, 1.0);
        assert!((line.width() as i32 - 287).abs() <= 3 && line.height() == 27, "{:?}", line.resolution());
        cfg.view = View::Graph;
        let (scene, card) = picture(&cfg, 1.0);
        assert!((card.width() as i32 - 177).abs() <= 3 && (card.height() as i32 - 117).abs() <= 1, "{:?}", card.resolution());
        // the graph is there: mint pixels in the lower third
        let mint = |c: &Color32| c.g() > 200 && c.r() < 200 && c.b() > 150;
        assert!(card.pixels()[card.width() * card.height() * 2 / 3..].iter().any(mint));
        assert_eq!(picture(&cfg, 1.0).0, scene, "nothing to redraw while nothing changes");
        cfg.opacity = 20;
        assert_ne!(picture(&cfg, 1.0).0, scene);
        let (_, big) = picture(&cfg, 2.0);
        assert!((big.width() as i32 - 2 * card.width() as i32).abs() <= 4, "{:?}", big.resolution());
    }
    #[test]
    fn backdrop_fills_the_strip() {
        let b = backdrop(64, 20);
        assert_eq!(b.resolution(), [64, 20]);
        assert!(b.pixels()[0] != b.pixels()[64 * 19], "sky at the top, a hill at the bottom");
    }
}
