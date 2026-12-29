//! Turns readings into the overlay picture: a one-line pill or a small card.
use crate::canvas::{Canvas, Rgb, Text};
use crate::config::{Config, Metrics, Place, View};
use ab_glyph::FontRef;

const CPU: Rgb = [0x7B, 0xA0, 0xF8];
const GPU: Rgb = [0x62, 0xAF, 0xCB];
pub const MINT: Rgb = [0x8F, 0xF0, 0xD4];
const WHITE: Rgb = [0xFF; 3];
const VIOLET: Rgb = [0xC8, 0xA6, 0xF2];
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
    /// Load of the busiest processor core, percent.
    pub core: Option<f32>,
    /// Clock of the graphics card, MHz.
    pub clock: Option<f32>,
    /// Memory in use, GB.
    pub vram: Option<f32>,
    pub ram: Option<f32>,
    /// Average frame time, ms.
    pub frame_time: Option<f32>,
    /// Hours and minutes.
    pub time: Option<(u8, u8)>,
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
    label: String,
    rgb: Rgb,
    cells: Vec<Cell>,
    /// In the card: a name on the left and one value at the right edge, outside the columns.
    wide: bool,
}

/// How many digits each value gets a place for in the one-line views. A place grows at once and shrinks
/// only after the value has stayed shorter for a while: power that flickers between 99 and 100 W doesn't
/// push everything after it back and forth. Loads need none of this, see `Scene::BORROW`.
#[derive(Clone, Debug)]
pub struct Room([Slot; 11]);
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
        Self(Self::MIN.map(|digits| Slot { digits, used: 0.0, since: 0 }))
    }
}
impl Room {
    /// Temperature and power of the CPU, then of the GPU; FPS and the two lows; then the places named below.
    const MIN: [usize; 11] = [2, 2, 2, 2, 2, 2, 2, 3, 1, 1, 1];
    const FPS: usize = 4;
    const LOW01: usize = 5;
    const LOW1: usize = 6;
    const CLOCK: usize = 7;
    const VRAM: usize = 8;
    const RAM: usize = 9;
    const FRAME_TIME: usize = 10;
    const HOLD_S: f64 = 30.0;
    /// Call it with every new set of readings; `now` in seconds.
    pub fn update(&mut self, r: &Readings, now: f64) {
        let whole = |v: Option<f32>| v.map(|v| v.round() as u32);
        let units = [&r.cpu, &r.gpu].map(|u| [whole(u.temp), whole(u.power)]);
        // these are shown with one decimal: 9.96 becomes 10.0 and takes two digits
        let tenths = |v: Option<f32>| v.map(|v| ((v * 10.0).round() / 10.0) as u32);
        let more = [whole(r.clock), tenths(r.vram), tenths(r.ram), tenths(r.frame_time)];
        let values = units.into_iter().flatten().chain([r.fps, r.low01, r.low1]).chain(more);
        for ((s, v), min) in self.0.iter_mut().zip(values).zip(Self::MIN) {
            let digits = v.map_or(0, |v| v.to_string().len()).max(min);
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

/// A scene taken apart, for the box to flow from one shape into another.
pub struct Shape {
    /// The text on nothing, as large as the picture.
    pub text: Canvas,
    /// Of the corners of the box.
    pub radius: f32,
    /// How solid the box is, 0 to 1.
    pub opacity: f32,
}

fn cell(text: String, rgb: Rgb, room: impl Into<String>) -> Cell {
    Cell { text, rgb, room: room.into() }
}

fn rows(m: &Metrics, r: &Readings, card: bool, room: &Room) -> Vec<Row> {
    let mut out: Vec<Row> = Vec::new();
    let row = |label: &str, rgb: Rgb, cells: Vec<Cell>| Row { label: label.into(), rgb, cells, wide: false };
    let wide = |label: &str, rgb: Rgb, c: Cell| Row { label: label.into(), rgb, cells: vec![c], wide: true };
    // the columns of the card always have a place for the longest value
    let place = |i: usize, unit: &str, longest: &str| if card { longest.to_string() } else { room.of(i, unit) };
    let shown = |on: bool, f: fn(&Unit) -> Option<f32>| on && (f(&r.cpu).is_some() || f(&r.gpu).is_some());
    let (temp, load, power) = (shown(m.temp, |u| u.temp), shown(m.load, |u| u.load), shown(m.power, |u| u.power));
    let val = |v: Option<f32>, unit: &str| v.map_or("–".to_string(), |v| format!("{}{unit}", v.round() as i32));
    let one = |v: f32, unit: &str| format!("{v:.1}{unit}");

    for (label, rgb, u, at) in [("CPU", CPU, &r.cpu, 0), ("GPU", GPU, &r.gpu, 2)] {
        // what only this one has: a word before the value for the line, and a name for the card
        let mut own: Vec<(Option<&str>, &str, Cell)> = Vec::new();
        if at == 0 {
            if let Some(v) = r.core.filter(|_| m.core) {
                own.push((Some("core"), "Core", cell(val(Some(v), "%"), GREY, "100%")));
            }
        } else {
            if let Some(v) = r.clock.filter(|_| m.clock) {
                own.push((None, "Clock", cell(val(Some(v), " MHz"), GREY, room.of(Room::CLOCK, " MHz"))));
            }
            if let Some(v) = r.vram.filter(|_| m.vram) {
                own.push((None, "VRAM", cell(one(v, " GB"), GREY, room.of(Room::VRAM, ".8 GB"))));
            }
        }
        let mut cells = Vec::new();
        if *u != Unit::default() {
            if temp {
                cells.push(cell(val(u.temp, "°"), WHITE, place(at, "°", "88°")));
            }
            if load {
                cells.push(cell(val(u.load, "%"), GREY, if card { "100%" } else { "88%" }));
            }
            if power {
                cells.push(cell(val(u.power, " W"), GREY, place(at + 1, " W", "888 W")));
            }
        }
        if card {
            if !cells.is_empty() {
                out.push(row(label, rgb, cells));
            }
            out.extend(own.into_iter().map(|(_, name, c)| wide(name, rgb, c)));
        } else {
            for (word, _, c) in own {
                cells.extend(word.map(|w| cell(w.into(), rgb, "")));
                cells.push(c);
            }
            if !cells.is_empty() {
                out.push(row(label, rgb, cells));
            }
        }
    }
    if let Some(v) = r.ram.filter(|_| m.ram) {
        out.push(wide("RAM", VIOLET, cell(one(v, " GB"), GREY, room.of(Room::RAM, ".8 GB"))));
    }

    let num = |v: Option<u32>| v.map_or("–".to_string(), |v| v.to_string());
    let frame_time = m.frame_time.then(|| {
        let text = r.frame_time.map_or("–".to_string(), |v| one(v, " ms"));
        cell(text, GREY, room.of(Room::FRAME_TIME, ".8 ms"))
    });
    let lows: Vec<_> = [(m.low01, "0.1%", r.low01, Room::LOW01), (m.low1, "1%", r.low1, Room::LOW1)].into_iter().filter(|l| l.0).collect();
    let mut first = Vec::new();
    if m.fps {
        first.push(cell(num(r.fps), WHITE, place(Room::FPS, "", "888")));
    } else if card && !lows.is_empty() {
        first.push(cell(String::new(), WHITE, ""));
    }
    let mut extra = Vec::new();
    if card {
        extra.extend(frame_time.map(|c| wide("Frame", MINT, c)));
    } else {
        first.extend(frame_time);
    }
    for (i, (_, name, v, at)) in lows.into_iter().enumerate() {
        let pair = [cell(name.into(), MINT, ""), cell(num(v), WHITE, place(at, "", "888"))];
        if card && i > 0 {
            let mut cells = vec![cell(String::new(), WHITE, "")];
            cells.extend(pair);
            extra.insert(0, row("", MINT, cells));
        } else {
            first.extend(pair);
        }
    }
    if !first.is_empty() {
        out.push(row("FPS", MINT, first));
    }
    out.extend(extra);
    if let Some((h, min)) = r.time.filter(|_| m.time) {
        let time = format!("{h}:{min:02}");
        out.push(if card { wide("Time", GREY, cell(time, WHITE, "")) } else { row(&time, WHITE, Vec::new()) });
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
        self.draw_parts(true)
    }
    pub fn shape(&self) -> Shape {
        let text = self.draw_parts(false).canvas;
        let corner = if self.card { Self::CORNER * self.px } else { f32::MAX };
        let radius = corner.min(text.w as f32 / 2.0).min(text.h as f32 / 2.0);
        Shape { text, radius, opacity: self.opacity as f32 / 100.0 }
    }
    fn draw_parts(&self, with_box: bool) -> Picture {
        let font = FontRef::try_from_slice(FONT).expect("bundled font");
        let t = Text::new(&font, self.px);
        if self.card {
            self.draw_card(&t, with_box)
        } else {
            self.draw_line(&t, with_box)
        }
    }

    fn cell_width(t: &Text, c: &Cell) -> f32 {
        t.width(&c.text).max(t.width(&c.room))
    }
    fn baseline(&self, t: &Text, top: f32, line_h: f32) -> f32 {
        (top + (line_h - t.ascent - t.descent) / 2.0 + t.ascent).round()
    }
    fn background(&self, w: f32, h: f32, radius: f32, with_box: bool) -> Canvas {
        let mut cv = Canvas::new(w.ceil().max(1.0) as usize, h.round().max(1.0) as usize);
        if with_box {
            cv.rounded_box(radius, [0; 3], self.opacity as f32 / 100.0);
        }
        cv
    }
    /// The corners of the card, in em. The line is round all the way.
    const CORNER: f32 = 0.95;

    /// One rule for every view: the same gap between everything inside a group (CPU, GPU, FPS), whatever
    /// the numbers. Room that a shorter number leaves goes behind the group, so the next one stays in
    /// place. Returns each text with its left edge, and where the line ends, without the padding on the right.
    fn line_up<'s>(&'s self, t: &Text) -> (Vec<(f32, &'s str, Rgb)>, f32) {
        let em = self.px;
        let (between, inside) = (Self::BETWEEN * em, Self::INSIDE * em);
        let mut out = Vec::new();
        let mut x = Self::PAD * em;
        for (n, r) in self.rows.iter().enumerate() {
            x += if n > 0 { between } else { 0.0 };
            out.push((x, r.label.as_str(), r.rgb));
            x += t.width(&r.label);
            let mut end = x; // of the texts; `x` moves on by the room kept for them
            for c in &r.cells {
                out.push((end + inside, &c.text, c.rgb));
                end += inside + t.width(&c.text);
                x += inside + t.width(if c.room.is_empty() { &c.text } else { &c.room });
            }
            x = x.max(end - Self::BORROW * em);
        }
        (out, x)
    }
    const PAD: f32 = 1.0;
    const BETWEEN: f32 = 1.5;
    const INSIDE: f32 = 0.5;
    /// How far a group may reach into the space behind it: one digit. A load of 100% takes it for its
    /// third digit, so nothing moves when it comes or goes and no place has to be kept empty for it.
    const BORROW: f32 = 0.6;

    fn draw_line(&self, t: &Text, with_box: bool) -> Picture {
        let em = self.px;
        let (texts, end) = self.line_up(t);
        let graph_x = if self.rows.is_empty() { end } else { end + Self::BETWEEN * em };
        let graph_w = 8.4 * em;
        let line_h = 1.35 * em;
        let h = line_h + 0.76 * em;
        let mut cv = self.background(if self.graph { graph_x + graph_w } else { end } + Self::PAD * em, h, h, with_box);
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

    fn draw_card(&self, t: &Text, with_box: bool) -> Picture {
        let em = self.px;
        let (pad_x, pad_top, pad_bottom, gap) = (1.0 * em, 0.7 * em, 0.75 * em, 0.7 * em);
        let (line_h, row_gap) = (1.4 * em, 0.18 * em);
        let label_w = 2.3 * em;
        // every column is as wide as its widest cell, so the numbers line up
        let table = || self.rows.iter().filter(|r| !r.wide);
        let columns = table().map(|r| r.cells.len()).max().unwrap_or(0);
        let col_w: Vec<f32> =
            (0..columns).map(|i| table().filter_map(|r| r.cells.get(i)).map(|c| Self::cell_width(t, c)).fold(0.0, f32::max)).collect();
        let table_w = label_w + col_w.iter().map(|w| w + gap).sum::<f32>();
        let wide_w = |r: &Row| t.width(&r.label) + 2.0 * gap + Self::cell_width(t, &r.cells[0]);
        let text_w = self.rows.iter().filter(|r| r.wide).map(wide_w).fold(table_w, f32::max);
        let inner_w = if self.graph { text_w.max(11.0 * em) } else { text_w };
        let n = self.rows.len() as f32;
        let rows_h = n * line_h + (n - 1.0).max(0.0) * row_gap;
        let graph_h = if self.graph { 2.5 * em } else { 0.0 };
        let graph_top = pad_top + rows_h + if self.graph && n > 0.0 { row_gap + 0.3 * em } else { 0.0 };
        let mut cv = self.background(inner_w + 2.0 * pad_x, graph_top + graph_h + pad_bottom, Self::CORNER * em, with_box);
        let mut y = pad_top;
        for r in &self.rows {
            let base = self.baseline(t, y, line_h);
            t.draw(&mut cv, pad_x, base, &r.label, r.rgb);
            y += line_h + row_gap;
            if r.wide {
                let c = &r.cells[0];
                t.draw(&mut cv, pad_x + text_w - t.width(&c.text), base, &c.text, c.rgb);
                continue;
            }
            let mut x = pad_x + label_w;
            for (i, (c, w)) in r.cells.iter().zip(&col_w).enumerate() {
                x += gap;
                let spare = if i > 0 && i + 1 == columns { 0.0 } else { w - t.width(&c.text) };
                t.draw(&mut cv, x + spare, base, &c.text, c.rgb);
                x += w;
            }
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
            core: Some(97.0),
            clock: Some(2850.0),
            vram: Some(9.23),
            ram: Some(18.4),
            frame_time: Some(5.1),
            time: Some((21, 5)),
        }
    }
    const EVERYTHING: Metrics = Metrics {
        temp: true,
        load: true,
        power: true,
        core: true,
        clock: true,
        vram: true,
        ram: true,
        fps: true,
        low01: true,
        low1: true,
        graph: true,
        frame_time: true,
        time: true,
    };
    #[test]
    fn everything_at_once() {
        let line = rows(&EVERYTHING, &full(), false, &Room::default());
        assert_eq!(
            texts(&line),
            ["CPU 56° 33% 67 W core 97%", "GPU 48° 65% 73 W 2850 MHz 9.2 GB", "RAM 18.4 GB", "FPS 196 5.1 ms 0.1% 121 1% 150", "21:05 "]
        );
        let card = rows(&EVERYTHING, &full(), true, &Room::default());
        assert_eq!(
            texts(&card),
            [
                "CPU 56° 33% 67 W",
                "Core 97%",
                "GPU 48° 65% 73 W",
                "Clock 2850 MHz",
                "VRAM 9.2 GB",
                "RAM 18.4 GB",
                "FPS 196 0.1% 121",
                "  1% 150",
                "Frame 5.1 ms",
                "Time 21:05"
            ]
        );
        // a computer that can't tell any of it
        assert_eq!(texts(&rows(&EVERYTHING, &Readings::default(), false, &Room::default())), ["FPS – – 0.1% – 1% –"]);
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
        near(size(&cfg), 286, 27);
        cfg.view = View::Detailed;
        near(size(&cfg), 177, 78);
        cfg.view = View::Graph;
        near(size(&cfg), 177, 117);
        cfg.place = Place::Center;
        near(size(&cfg), 557, 27);
    }
    #[test]
    fn gaps_are_equal_in_every_line() {
        let font = FontRef::try_from_slice(FONT).unwrap();
        let r = Readings { gpu: Unit { temp: Some(63.0), load: Some(98.0), power: Some(324.0) }, core: Some(100.0), ..full() };
        for view in View::ALL {
            let mut cfg = Config { view, place: Place::Center, ..Config::default() };
            for all in [false, true] {
                if all {
                    *cfg.metrics_mut(view) = EVERYTHING;
                }
                let s = Scene::new(&cfg, &r, &room(&r), 1.0);
                let t = Text::new(&font, s.px);
                let (texts, _) = s.line_up(&t);
                for w in texts.windows(2) {
                    let gap = w[1].0 - w[0].0 - t.width(w[0].1);
                    let want = if matches!(w[1].1, "GPU" | "RAM" | "FPS" | "21:05") { Scene::BETWEEN } else { Scene::INSIDE } * s.px;
                    assert!((gap - want).abs() < 0.01, "{view:?}: {} to {}: {gap} instead of {want}", w[0].1, w[1].1);
                }
            }
        }
    }
    #[test]
    fn full_load_moves_nothing_and_leaves_no_hole() {
        let font = FontRef::try_from_slice(FONT).unwrap();
        for view in View::ALL {
            let cfg = Config { view, place: Place::Center, ..Config::default() };
            let mut room = Room::default();
            let mut first = None;
            for (now, load) in [98.0, 100.0, 98.0, 5.0, 100.0].into_iter().enumerate() {
                let unit = Unit { temp: Some(71.0), load: Some(load), power: Some(107.0) };
                let r = Readings { cpu: unit, gpu: unit, ..full() };
                room.update(&r, now as f64);
                let s = Scene::new(&cfg, &r, &room, 1.0);
                let t = Text::new(&font, s.px);
                let (texts, end) = s.line_up(&t);
                let groups: Vec<_> = texts.iter().filter(|x| matches!(x.1, "CPU" | "GPU" | "FPS")).map(|x| x.0).collect();
                assert_eq!(*first.get_or_insert((groups.clone(), end)), (groups, end), "{view:?} at {load}%");
                for w in texts.windows(2) {
                    let gap = w[1].0 - w[0].0 - t.width(w[0].1);
                    if matches!(w[1].1, "GPU" | "FPS") {
                        assert!(gap > 1.7 * Scene::INSIDE * s.px, "{view:?} at {load}%: groups run together");
                    } else {
                        assert!((gap - Scene::INSIDE * s.px).abs() < 0.01, "{view:?} at {load}%: {} to {}: {gap}", w[0].1, w[1].1);
                    }
                }
            }
        }
    }
    #[test]
    fn flickering_digits_do_not_move_anything() {
        let cfg = Config { view: View::Detailed, place: Place::Center, ..Config::default() };
        let at = |power| Readings { gpu: Unit { temp: Some(63.0), load: Some(50.0), power: Some(power) }, ..full() };
        let mut room = Room::default();
        let mut width = |power, now| {
            room.update(&at(power), now);
            Scene::new(&cfg, &at(power), &room, 1.0).draw().canvas.w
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
        let small = Readings { cpu: unit(35.0, 0.0, 9.0), gpu: unit(40.0, 3.0, 18.0), fps: Some(9), low01: Some(7), ..Default::default() };
        let big = Readings {
            cpu: unit(95.0, 100.0, 162.0),
            gpu: unit(88.0, 100.0, 360.0),
            fps: Some(999),
            low01: Some(870),
            low1: Some(900),
            ..Default::default()
        };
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
        cfg.views.graph = Metrics::NOTHING;
        Scene::new(&cfg, &full(), &Room::default(), 1.0).draw();
        cfg.views.graph.graph = true;
        assert!(Scene::new(&cfg, &full(), &Room::default(), 1.0).draw().graph.is_some());
    }
}
