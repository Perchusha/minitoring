//! Turns readings into the overlay picture: a one-line pill or a small card.
use crate::canvas::{Canvas, Rgb, Text};
use crate::config::{Config, Metrics, Place, View};
use ab_glyph::FontRef;

const CPU: Rgb = [0x7B, 0xA0, 0xF8];
const GPU: Rgb = [0x62, 0xAF, 0xCB];
pub const MINT: Rgb = [0x8F, 0xF0, 0xD4];
const WHITE: Rgb = [0xFF; 3];
const GREY: Rgb = [0x8E, 0x9A, 0xA3];

static FONT: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");

/// `None` means there is no such reading on this computer, or not yet.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Unit {
    pub temp: Option<f32>,
    pub load: Option<f32>,
    pub power: Option<f32>,
}
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub struct Readings {
    pub cpu: Unit,
    pub gpu: Unit,
    pub fps: Option<u32>,
    pub low01: Option<u32>,
    pub low1: Option<u32>,
}

#[derive(Clone, PartialEq, Debug)]
struct Cell {
    text: String,
    rgb: Rgb,
    /// The widest usual value: its place is always kept, so nothing moves when a digit comes or goes.
    room: &'static str,
}
#[derive(Clone, PartialEq, Debug)]
struct Row {
    label: &'static str,
    rgb: Rgb,
    cells: Vec<Cell>,
}

/// Everything the picture depends on: equal scenes give equal pictures, so nothing is redrawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Scene {
    rows: Vec<Row>,
    card: bool,
    graph: bool,
    px: f32,
    opacity: u32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

pub struct Picture {
    pub canvas: Canvas,
    /// Where the moving graph goes, if the view has one.
    pub graph: Option<Rect>,
}

fn cell(text: String, rgb: Rgb, room: &'static str) -> Cell {
    Cell { text, rgb, room }
}

fn rows(m: &Metrics, r: &Readings, card: bool) -> Vec<Row> {
    let mut out = Vec::new();
    let shown = |on: bool, f: fn(&Unit) -> Option<f32>| on && (f(&r.cpu).is_some() || f(&r.gpu).is_some());
    let (temp, load, power) = (shown(m.temp, |u| u.temp), shown(m.load, |u| u.load), shown(m.power, |u| u.power));
    let val = |v: Option<f32>, unit: &str| v.map_or("–".to_string(), |v| format!("{}{unit}", v.round() as i32));
    for (label, rgb, u) in [("CPU", CPU, &r.cpu), ("GPU", GPU, &r.gpu)] {
        if *u == Unit::default() {
            continue; // no sensors for it at all
        }
        let mut cells = Vec::new();
        if temp {
            cells.push(cell(val(u.temp, "°"), WHITE, "88°"));
        }
        if load {
            cells.push(cell(val(u.load, "%"), GREY, "100%"));
        }
        if power {
            cells.push(cell(val(u.power, " W"), GREY, "888 W"));
        }
        if !cells.is_empty() {
            out.push(Row { label, rgb, cells });
        }
    }
    let num = |v: Option<u32>| v.map_or("–".to_string(), |v| v.to_string());
    let lows: Vec<_> = [(m.low01, "0.1%", r.low01), (m.low1, "1%", r.low1)].into_iter().filter(|l| l.0).collect();
    if m.fps || !lows.is_empty() {
        let mut first = Vec::new();
        if m.fps {
            first.push(cell(num(r.fps), WHITE, "888"));
        } else if card {
            first.push(cell(String::new(), WHITE, ""));
        }
        let mut extra = Vec::new();
        for (i, (_, name, v)) in lows.into_iter().enumerate() {
            let pair = [cell(name.into(), MINT, ""), cell(num(v), WHITE, "888")];
            if card && i > 0 {
                let mut cells = vec![cell(String::new(), WHITE, "")];
                cells.extend(pair);
                extra.push(Row { label: "", rgb: MINT, cells });
            } else {
                first.extend(pair);
            }
        }
        out.push(Row { label: "FPS", rgb: MINT, cells: first });
        out.extend(extra);
    }
    out
}

impl Scene {
    pub fn new(cfg: &Config, r: &Readings, dpi_scale: f32) -> Self {
        let m = cfg.metrics();
        let card = cfg.view != View::Minimal && cfg.place != Place::Center;
        Self { rows: rows(m, r, card), card, graph: m.graph, px: cfg.font_px as f32 * dpi_scale, opacity: cfg.opacity }
    }

    pub fn draw(&self) -> Picture {
        let font = FontRef::try_from_slice(FONT).expect("bundled font");
        let t = Text::new(&font, self.px);
        if self.card {
            self.draw_card(&t)
        } else {
            self.draw_line(&t)
        }
    }

    fn cell_width(t: &Text, c: &Cell) -> f32 {
        t.width(&c.text).max(t.width(c.room))
    }
    /// The load leans right and whatever comes last leans left, so the numbers of one group stay
    /// close together and the spare room falls between the groups.
    fn leans_left(row: &Row, i: usize) -> bool {
        i + 1 == row.cells.len() || row.label == "FPS"
    }
    fn baseline(&self, t: &Text, top: f32, line_h: f32) -> f32 {
        (top + (line_h - t.ascent - t.descent) / 2.0 + t.ascent).round()
    }
    fn background(&self, w: f32, h: f32, radius: f32) -> Canvas {
        let mut cv = Canvas::new(w.ceil().max(1.0) as usize, h.round().max(1.0) as usize);
        cv.rounded_box(radius, [0; 3], self.opacity as f32 / 100.0);
        cv
    }

    fn draw_line(&self, t: &Text) -> Picture {
        let em = self.px;
        let (pad_x, gap, inner) = (1.0 * em, 1.05 * em, 0.5 * em);
        let cell_w = |c: &Cell| Self::cell_width(t, c);
        let row_w = |r: &Row| t.width(r.label) + r.cells.iter().map(|c| inner + cell_w(c)).sum::<f32>();
        let graph_w = if self.graph { 8.4 * em } else { 0.0 };
        let parts = self.rows.len() + self.graph as usize;
        let w = 2.0 * pad_x + self.rows.iter().map(row_w).sum::<f32>() + graph_w + gap * parts.saturating_sub(1) as f32;
        let line_h = 1.35 * em;
        let h = line_h + 0.76 * em;
        let mut cv = self.background(w, h, h);
        let base = self.baseline(t, 0.38 * em, line_h);
        let mut x = pad_x;
        for r in &self.rows {
            t.draw(&mut cv, x, base, r.label, r.rgb);
            x += t.width(r.label);
            for (i, c) in r.cells.iter().enumerate() {
                x += inner;
                let spare = if Self::leans_left(r, i) { 0.0 } else { cell_w(c) - t.width(&c.text) };
                t.draw(&mut cv, x + spare, base, &c.text, c.rgb);
                x += cell_w(c);
            }
            x += gap;
        }
        let gh = (1.4 * em).round();
        let graph = self.graph.then(|| Rect {
            x: x.round() as i32,
            y: ((cv.h as f32 - gh) / 2.0).round() as i32,
            w: graph_w.round() as i32,
            h: gh as i32,
        });
        Picture { canvas: cv, graph }
    }

    fn draw_card(&self, t: &Text) -> Picture {
        let em = self.px;
        let (pad_x, pad_top, pad_bottom, gap) = (1.0 * em, 0.7 * em, 0.75 * em, 0.7 * em);
        let (line_h, row_gap) = (1.4 * em, 0.18 * em);
        let label_w = 2.3 * em;
        // every column is as wide as its widest cell, so the numbers line up
        let columns = self.rows.iter().map(|r| r.cells.len()).max().unwrap_or(0);
        let col_w: Vec<f32> = (0..columns)
            .map(|i| self.rows.iter().filter_map(|r| r.cells.get(i)).map(|c| Self::cell_width(t, c)).fold(0.0, f32::max))
            .collect();
        let text_w = label_w + col_w.iter().map(|w| w + gap).sum::<f32>();
        let inner_w = if self.graph { text_w.max(11.0 * em) } else { text_w };
        let n = self.rows.len() as f32;
        let rows_h = n * line_h + (n - 1.0).max(0.0) * row_gap;
        let graph_h = if self.graph { 2.5 * em } else { 0.0 };
        let graph_top = pad_top + rows_h + if self.graph && n > 0.0 { row_gap + 0.3 * em } else { 0.0 };
        let mut cv = self.background(inner_w + 2.0 * pad_x, graph_top + graph_h + pad_bottom, 0.95 * em);
        let mut y = pad_top;
        for r in &self.rows {
            let base = self.baseline(t, y, line_h);
            t.draw(&mut cv, pad_x, base, r.label, r.rgb);
            let mut x = pad_x + label_w;
            for (i, (c, w)) in r.cells.iter().zip(&col_w).enumerate() {
                x += gap;
                let spare = if i > 0 && i + 1 == columns { 0.0 } else { w - t.width(&c.text) };
                t.draw(&mut cv, x + spare, base, &c.text, c.rgb);
                x += w;
            }
            y += line_h + row_gap;
        }
        let graph = self.graph.then(|| Rect {
            x: pad_x.round() as i32,
            y: graph_top.round() as i32,
            w: inner_w.round() as i32,
            h: graph_h.round() as i32,
        });
        Picture { canvas: cv, graph }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn full() -> Readings {
        Readings {
            cpu: Unit { temp: Some(56.1), load: Some(33.4), power: Some(67.0) },
            gpu: Unit { temp: Some(48.0), load: Some(65.0), power: Some(73.4) },
            fps: Some(196),
            low01: Some(121),
            low1: Some(150),
        }
    }
    fn texts(rows: &[Row]) -> Vec<String> {
        rows.iter().map(|r| format!("{} {}", r.label, r.cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" "))).collect()
    }
    #[test]
    fn views_show_what_was_agreed() {
        let v = crate::config::Views::default();
        assert_eq!(texts(&rows(&v.minimal, &full(), false)), ["CPU 56° 33%", "GPU 48° 65%", "FPS 196"]);
        assert_eq!(texts(&rows(&v.detailed, &full(), false)), ["CPU 56° 33% 67 W", "GPU 48° 65% 73 W", "FPS 196 0.1% 121"]);
    }
    #[test]
    fn missing_sensors() {
        let mut r = full();
        r.cpu.temp = None;
        r.fps = None;
        let m = Metrics::default();
        assert_eq!(texts(&rows(&m, &r, false)), ["CPU – 33%", "GPU 48° 65%", "FPS –"]);
        r.gpu = Unit::default();
        assert_eq!(texts(&rows(&m, &r, false)), ["CPU 33%", "FPS –"]);
    }
    #[test]
    fn sizes_stay_compact() {
        let mut cfg = Config::default();
        let size = |cfg: &Config| {
            let p = Scene::new(cfg, &full(), 1.0).draw();
            (p.canvas.w as i32, p.canvas.h as i32, p.graph)
        };
        let near = |a: (i32, i32, Option<Rect>), w: i32, h: i32| assert!((a.0 - w).abs() <= 3 && (a.1 - h).abs() <= 1, "{a:?} vs {w}x{h}");
        near(size(&cfg), 290, 27);
        cfg.view = View::Detailed;
        near(size(&cfg), 177, 78);
        cfg.view = View::Graph;
        near(size(&cfg), 177, 117);
        cfg.place = Place::Center;
        near(size(&cfg), 566, 27);
    }
    #[test]
    fn size_never_depends_on_the_digits() {
        let unit = |t, l, p| Unit { temp: Some(t), load: Some(l), power: Some(p) };
        let small = Readings { cpu: unit(35.0, 0.0, 9.0), gpu: unit(40.0, 3.0, 18.0), fps: Some(9), low01: Some(7), low1: None };
        let big =
            Readings { cpu: unit(95.0, 100.0, 162.0), gpu: unit(88.0, 100.0, 360.0), fps: Some(999), low01: Some(870), low1: Some(900) };
        for view in View::ALL {
            for place in Place::ALL {
                let mut cfg = Config { view, place, ..Config::default() };
                cfg.metrics_mut(view).low1 = true;
                let size = |r| {
                    let p = Scene::new(&cfg, r, 1.0).draw();
                    (p.canvas.w, p.canvas.h, p.graph)
                };
                assert_eq!(size(&small), size(&big), "{view:?} {place:?}");
            }
        }
    }
    #[test]
    fn nothing_selected_does_not_crash() {
        let mut cfg = Config { view: View::Graph, ..Config::default() };
        cfg.views.graph = Metrics { temp: false, load: false, power: false, fps: false, low01: false, low1: false, graph: false };
        Scene::new(&cfg, &full(), 1.0).draw();
        cfg.views.graph.graph = true;
        assert!(Scene::new(&cfg, &full(), 1.0).draw().graph.is_some());
    }
}
