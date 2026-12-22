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
    /// The widest value to keep a place for, so nothing moves when a digit comes or goes.
    room: String,
}
#[derive(Clone, PartialEq, Debug)]
struct Row {
    label: &'static str,
    rgb: Rgb,
    cells: Vec<Cell>,
}

/// How many digits each value gets a place for in the one-line views. A place grows at once and shrinks
/// only after the value has stayed shorter for a while: the gaps stay equal, and a load that flickers
/// between 99% and 100% doesn't push everything after it back and forth.
#[derive(Clone, Debug)]
pub struct Room([Slot; 9]);
#[derive(Clone, Copy, Debug)]
struct Slot {
    digits: usize,
    /// When all the digits were last needed.
    used: f64,
    /// The most digits needed since then.
    since: usize,
}
impl Default for Room {
    fn default() -> Self {
        Self([Slot { digits: Self::MIN, used: 0.0, since: 0 }; 9])
    }
}
impl Room {
    const MIN: usize = 2;
    const HOLD_S: f64 = 30.0;
    /// Call it with every new set of readings; `now` in seconds.
    pub fn update(&mut self, r: &Readings, now: f64) {
        let whole = |v: Option<f32>| v.map(|v| v.round() as u32);
        let units = [&r.cpu, &r.gpu].map(|u| [whole(u.temp), whole(u.load), whole(u.power)]);
        let values = units.into_iter().flatten().chain([r.fps, r.low01, r.low1]);
        for (s, v) in self.0.iter_mut().zip(values) {
            let digits = v.map_or(0, |v| v.to_string().len()).max(Self::MIN);
            if digits >= s.digits {
                *s = Slot { digits, used: now, since: 0 };
                continue;
            }
            s.since = s.since.max(digits);
            if now - s.used > Self::HOLD_S {
                *s = Slot { digits: s.since, used: now, since: 0 };
            }
        }
    }
    fn of(&self, i: usize, unit: &str) -> String {
        "8".repeat(self.0[i].digits) + unit
    }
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

fn cell(text: String, rgb: Rgb, room: impl Into<String>) -> Cell {
    Cell { text, rgb, room: room.into() }
}

fn rows(m: &Metrics, r: &Readings, card: bool, room: &Room) -> Vec<Row> {
    let mut out = Vec::new();
    // the columns of the card always have a place for the longest value
    let place = |i: usize, unit: &str, longest: &str| if card { longest.to_string() } else { room.of(i, unit) };
    let shown = |on: bool, f: fn(&Unit) -> Option<f32>| on && (f(&r.cpu).is_some() || f(&r.gpu).is_some());
    let (temp, load, power) = (shown(m.temp, |u| u.temp), shown(m.load, |u| u.load), shown(m.power, |u| u.power));
    let val = |v: Option<f32>, unit: &str| v.map_or("–".to_string(), |v| format!("{}{unit}", v.round() as i32));
    for (label, rgb, u, at) in [("CPU", CPU, &r.cpu, 0), ("GPU", GPU, &r.gpu, 3)] {
        if *u == Unit::default() {
            continue; // no sensors for it at all
        }
        let mut cells = Vec::new();
        if temp {
            cells.push(cell(val(u.temp, "°"), WHITE, place(at, "°", "88°")));
        }
        if load {
            cells.push(cell(val(u.load, "%"), GREY, place(at + 1, "%", "100%")));
        }
        if power {
            cells.push(cell(val(u.power, " W"), GREY, place(at + 2, " W", "888 W")));
        }
        if !cells.is_empty() {
            out.push(Row { label, rgb, cells });
        }
    }
    let num = |v: Option<u32>| v.map_or("–".to_string(), |v| v.to_string());
    let lows: Vec<_> = [(m.low01, "0.1%", r.low01, 7), (m.low1, "1%", r.low1, 8)].into_iter().filter(|l| l.0).collect();
    if m.fps || !lows.is_empty() {
        let mut first = Vec::new();
        if m.fps {
            first.push(cell(num(r.fps), WHITE, place(6, "", "888")));
        } else if card {
            first.push(cell(String::new(), WHITE, ""));
        }
        let mut extra = Vec::new();
        for (i, (_, name, v, at)) in lows.into_iter().enumerate() {
            let pair = [cell(name.into(), MINT, ""), cell(num(v), WHITE, place(at, "", "888"))];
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
    pub fn new(cfg: &Config, r: &Readings, room: &Room, dpi_scale: f32) -> Self {
        let m = cfg.metrics();
        let card = cfg.view != View::Minimal && cfg.place != Place::Center;
        Self { rows: rows(m, r, card, room), card, graph: m.graph, px: cfg.font_px as f32 * dpi_scale, opacity: cfg.opacity }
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
        t.width(&c.text).max(t.width(&c.room))
    }
    fn baseline(&self, t: &Text, top: f32, line_h: f32) -> f32 {
        (top + (line_h - t.ascent - t.descent) / 2.0 + t.ascent).round()
    }
    fn background(&self, w: f32, h: f32, radius: f32) -> Canvas {
        let mut cv = Canvas::new(w.ceil().max(1.0) as usize, h.round().max(1.0) as usize);
        cv.rounded_box(radius, [0; 3], self.opacity as f32 / 100.0);
        cv
    }

    /// One rule for every view: the same gap between the groups (CPU, GPU, FPS, graph) and the same
    /// gap between everything inside a group. Returns each text with its left edge, and where the
    /// line ends, without the padding on the right.
    fn line_up<'s>(&'s self, t: &Text) -> (Vec<(f32, &'s str, Rgb)>, f32) {
        let em = self.px;
        let (between, inside) = (Self::BETWEEN * em, Self::INSIDE * em);
        let mut out = Vec::new();
        let mut x = Self::PAD * em;
        for (n, r) in self.rows.iter().enumerate() {
            x += if n > 0 { between } else { 0.0 };
            out.push((x, r.label, r.rgb));
            x += t.width(r.label);
            for c in &r.cells {
                x += inside + Self::cell_width(t, c);
                out.push((x - t.width(&c.text), &c.text, c.rgb));
            }
        }
        (out, x)
    }
    const PAD: f32 = 1.0;
    const BETWEEN: f32 = 1.25;
    const INSIDE: f32 = 0.5;

    fn draw_line(&self, t: &Text) -> Picture {
        let em = self.px;
        let (texts, end) = self.line_up(t);
        let graph_x = if self.rows.is_empty() { end } else { end + Self::BETWEEN * em };
        let graph_w = 8.4 * em;
        let line_h = 1.35 * em;
        let h = line_h + 0.76 * em;
        let mut cv = self.background(if self.graph { graph_x + graph_w } else { end } + Self::PAD * em, h, h);
        let base = self.baseline(t, 0.38 * em, line_h);
        for (x, s, rgb) in texts {
            t.draw(&mut cv, x, base, s, rgb);
        }
        let gh = (1.4 * em).round();
        let graph = self.graph.then(|| Rect {
            x: graph_x.round() as i32,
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
        assert_eq!(texts(&rows(&v.minimal, &full(), false, &Room::default())), ["CPU 56° 33%", "GPU 48° 65%", "FPS 196"]);
        assert_eq!(
            texts(&rows(&v.detailed, &full(), false, &Room::default())),
            ["CPU 56° 33% 67 W", "GPU 48° 65% 73 W", "FPS 196 0.1% 121"]
        );
    }
    #[test]
    fn missing_sensors() {
        let mut r = full();
        r.cpu.temp = None;
        r.fps = None;
        let m = Metrics::default();
        assert_eq!(texts(&rows(&m, &r, false, &Room::default())), ["CPU – 33%", "GPU 48° 65%", "FPS –"]);
        r.gpu = Unit::default();
        assert_eq!(texts(&rows(&m, &r, false, &Room::default())), ["CPU 33%", "FPS –"]);
    }
    fn room(r: &Readings) -> Room {
        let mut room = Room::default();
        room.update(r, 0.0);
        room
    }
    #[test]
    fn sizes_stay_compact() {
        let mut cfg = Config::default();
        let size = |cfg: &Config| {
            let p = Scene::new(cfg, &full(), &room(&full()), 1.0).draw();
            (p.canvas.w as i32, p.canvas.h as i32, p.graph)
        };
        let near = |a: (i32, i32, Option<Rect>), w: i32, h: i32| assert!((a.0 - w).abs() <= 3 && (a.1 - h).abs() <= 1, "{a:?} vs {w}x{h}");
        near(size(&cfg), 279, 27);
        cfg.view = View::Detailed;
        near(size(&cfg), 177, 78);
        cfg.view = View::Graph;
        near(size(&cfg), 177, 117);
        cfg.place = Place::Center;
        near(size(&cfg), 547, 27);
    }
    #[test]
    fn gaps_are_equal_in_every_line() {
        let font = FontRef::try_from_slice(FONT).unwrap();
        let r = Readings { gpu: Unit { temp: Some(63.0), load: Some(98.0), power: Some(324.0) }, ..full() };
        for view in View::ALL {
            let mut cfg = Config { view, place: Place::Center, ..Config::default() };
            for all in [false, true] {
                if all {
                    *cfg.metrics_mut(view) =
                        Metrics { temp: true, load: true, power: true, fps: true, low01: true, low1: true, graph: true };
                }
                let s = Scene::new(&cfg, &r, &room(&r), 1.0);
                let t = Text::new(&font, s.px);
                let (texts, _) = s.line_up(&t);
                for w in texts.windows(2) {
                    let gap = w[1].0 - w[0].0 - t.width(w[0].1);
                    let want = if matches!(w[1].1, "GPU" | "FPS") { Scene::BETWEEN } else { Scene::INSIDE } * s.px;
                    assert!((gap - want).abs() < 0.01, "{view:?}: {} to {}: {gap} instead of {want}", w[0].1, w[1].1);
                }
            }
        }
    }
    #[test]
    fn flickering_digits_do_not_move_anything() {
        let cfg = Config { view: View::Detailed, place: Place::Center, ..Config::default() };
        let at = |load| Readings { gpu: Unit { temp: Some(63.0), load: Some(load), power: Some(324.0) }, ..full() };
        let mut room = Room::default();
        let mut width = |load, now| {
            room.update(&at(load), now);
            Scene::new(&cfg, &at(load), &room, 1.0).draw().canvas.w
        };
        let short = width(99.0, 0.0);
        let long = width(100.0, 1.0);
        assert!(long > short);
        for i in 2..100 {
            assert_eq!(width(if i % 20 == 0 { 100.0 } else { 98.0 }, i as f64), long, "second {i}");
        }
        assert_eq!(width(98.0, 105.0), long, "not yet");
        assert_eq!(width(98.0, 140.0), short, "half a minute without the third digit");
    }
    #[test]
    fn card_never_changes_its_size() {
        let unit = |t, l, p| Unit { temp: Some(t), load: Some(l), power: Some(p) };
        let small = Readings { cpu: unit(35.0, 0.0, 9.0), gpu: unit(40.0, 3.0, 18.0), fps: Some(9), low01: Some(7), low1: None };
        let big =
            Readings { cpu: unit(95.0, 100.0, 162.0), gpu: unit(88.0, 100.0, 360.0), fps: Some(999), low01: Some(870), low1: Some(900) };
        for view in [View::Detailed, View::Graph] {
            let mut cfg = Config { view, place: Place::Right, ..Config::default() };
            cfg.metrics_mut(view).low1 = true;
            let size = |r| {
                let p = Scene::new(&cfg, r, &room(r), 1.0).draw();
                (p.canvas.w, p.canvas.h, p.graph)
            };
            assert_eq!(size(&small), size(&big), "{view:?}");
        }
    }
    #[test]
    fn nothing_selected_does_not_crash() {
        let mut cfg = Config { view: View::Graph, ..Config::default() };
        cfg.views.graph = Metrics { temp: false, load: false, power: false, fps: false, low01: false, low1: false, graph: false };
        Scene::new(&cfg, &full(), &Room::default(), 1.0).draw();
        cfg.views.graph.graph = true;
        assert!(Scene::new(&cfg, &full(), &Room::default(), 1.0).draw().graph.is_some());
    }
}
