//! One overlay with everything behind it. Every open game has its own, and one more serves the desktop.
use crate::{
    frames::{self, Frame},
    graph_win::{Device, GraphWindow},
    overlay_win::{self, Area, OverlayWindow},
    util::*,
};
use minitoring_core::{
    canvas::Canvas,
    config::{Config, Metrics, Place},
    motion::{self, Morph, Slide},
    overlay::*,
    stats::FrameStats,
};
use windows::core::Result;
use windows::Win32::Foundation::{HWND, POINT, RECT};

/// The frames of one program.
#[derive(Default)]
pub struct Frames {
    stats: FrameStats,
    last: f64,
    /// When the current run of frames without a pause began.
    run_start: f64,
    source: u64,
}
impl Frames {
    /// Picks the frames of `pid` out of everything that came in, and hands each one to `each`.
    pub fn take(&mut self, queue: &[Frame], pid: u32, mut each: impl FnMut(f64, Option<f32>)) {
        let own = || queue.iter().filter(|f| f.pid == pid || f.pid == frames::ANY);
        // a game can own several swap chains: follow the busiest one, and the kernel's count only without any
        let mut counts: Vec<(u64, usize)> = Vec::new();
        for f in own() {
            match counts.iter_mut().find(|c| c.0 == f.source) {
                Some(c) => c.1 += 1,
                None => counts.push((f.source, 1)),
            }
        }
        let kernel = counts.iter().find(|c| c.0 == frames::KERNEL);
        let chain = counts.iter().filter(|c| c.0 != frames::KERNEL).max_by_key(|c| (c.1, c.0 == self.source));
        // a few frames beside many are not the game but, say, a menu that a Vulkan game draws another way
        if let Some(best) = chain.filter(|c| c.1 * 4 >= kernel.map_or(0, |k| k.1)).or(kernel) {
            let current = counts.iter().find(|c| c.0 == self.source).map_or(0, |c| c.1);
            let upgrade = self.source == frames::KERNEL && best.0 != frames::KERNEL;
            let idle = now() - self.last > 1.0;
            if best.0 != self.source
                && (upgrade || (current == 0 && idle) || (current > 0 && best.1 > current * 2 && best.0 != frames::KERNEL))
            {
                self.source = best.0;
                self.stats.reset();
            }
        }
        for f in own().filter(|f| f.source == self.source) {
            let ms = self.stats.push(f.t);
            if f.t - self.last > 0.5 {
                self.run_start = f.t;
            }
            self.last = f.t;
            each(f.t, ms);
        }
    }
    /// Adds what is known about the frames, unless they have stopped.
    fn fill(&mut self, r: &mut Readings, m: &Metrics) {
        if now() - self.last < 2.5 {
            // events come in batches, so "now" for the statistics is the newest frame
            r.fps = self.stats.fps(self.last);
            r.frame_time = r.fps.map(|f| 1000.0 / f as f32);
            r.low01 = m.low01.then(|| self.stats.low(0.001)).flatten();
            r.low1 = m.low1.then(|| self.stats.low(0.01)).flatten();
        }
    }
    /// Has it been drawing without a pause for a few seconds, as a game does?
    pub fn steady(&self) -> bool {
        now() - self.last < 1.5 && self.last - self.run_start > 4.0 && self.stats.fps(self.last).is_some_and(|f| f >= 20)
    }
}

/// The graph has not been put anywhere yet.
const NOWHERE: (i32, f32) = (i32::MIN, 0.0);

pub struct Monitor {
    /// The game it belongs to; 0 for the one on the desktop.
    pub pid: u32,
    pub path: String,
    pub window: HWND,
    /// Whether it should be in sight. `there` tells how much of it is: it slides in and out.
    pub shown: bool,
    there: f32,
    slide: Option<Slide>,
    frames: Frames,
    graph: Option<(GraphWindow, Rect)>,
    /// How far above its place the graph was put last, and how solid.
    graph_look: (i32, f32),
    overlay: OverlayWindow,
    scene: Option<Scene>,
    /// The next `update` draws the picture again even if the scene is the same.
    stale: bool,
    /// The picture of `scene`, and how the one before it is changing into it.
    picture: Option<Canvas>,
    change: Option<Morph>,
    /// What the picture hangs in and at which side. Only there can the last one be seen changing.
    home: Option<(RECT, Place)>,
    scale: f32,
    room: Room,
    size: (i32, i32),
    /// After a failure the graph is made again, but not before this time.
    graph_wait: f64,
}
impl Monitor {
    pub fn new(pid: u32, window: HWND, path: &str, frames: Frames) -> Result<Self> {
        Ok(Self {
            pid,
            path: path.to_string(),
            window,
            shown: false,
            there: 0.0,
            slide: None,
            frames,
            graph: None,
            graph_look: NOWHERE,
            overlay: OverlayWindow::new()?,
            scene: None,
            stale: false,
            picture: None,
            change: None,
            home: None,
            scale: 1.0,
            room: Room::default(),
            size: (0, 0),
            graph_wait: 0.0,
        })
    }
    pub fn has_graph(&self) -> bool {
        self.graph.is_some()
    }
    /// The next `update` draws everything again.
    pub fn redraw(&mut self) {
        self.stale = true;
    }
    pub fn drop_graph(&mut self) {
        self.graph = None;
        self.stale = true;
    }
    /// Moves new frames into the statistics and the graph.
    pub fn collect(&mut self, queue: &[Frame], device: &mut Option<Device>) {
        let Self { frames, graph, pid, .. } = self;
        let mut rescaled = false;
        frames.take(queue, *pid, |t, ms| {
            if let Some((g, _)) = graph {
                rescaled |= g.graph.push(t, ms);
            }
        });
        if self.shown {
            self.advance(rescaled, device);
        }
    }
    fn advance(&mut self, rescaled: bool, device: &mut Option<Device>) {
        if let Some((g, _)) = &mut self.graph {
            if let Err(e) = g.advance(rescaled) {
                log(&format!("graph: {e}"));
                *device = None;
                self.drop_graph();
            }
        }
    }
    /// Shows these readings, together with the game's own frames, at the edge of `area`.
    pub fn update(&mut self, cfg: &Config, sensors: &Readings, area: &Area, device: &mut Option<Device>) {
        let mut r = *sensors;
        self.frames.fill(&mut r, cfg.metrics());
        self.room.update(&r, now());
        let scene = Scene::new(cfg, &r, &self.room, area.scale);
        if !self.stale && self.scene.as_ref() == Some(&scene) {
            return self.follow(cfg, area);
        }
        let p = scene.draw();
        let size = (p.canvas.w as i32, p.canvas.h as i32);
        let at = area.origin(cfg.place, size.0);
        let home = Some((area.rect, cfg.place));
        // the last picture can be seen changing only where it is: in sight, and hanging in the same place
        let in_place = self.there > 0.0 && home == self.home;
        let before = self.change.take();
        if let (Some(old), Some(was)) = (self.picture.take().filter(|_| in_place), &self.scene) {
            self.change = Morph::next(before, (&old, was, self.overlay.at.x), (&p.canvas, &scene, at.x), now());
        }
        if at != self.overlay.at {
            self.graph_look = NOWHERE; // the graph comes along to a new place, also when it is as large as it was
        }
        (self.size, self.overlay.at, self.picture) = (size, at, Some(p.canvas));
        (self.home, self.scale, self.scene, self.stale) = (home, area.scale, Some(scene), false);
        match (p.graph, &mut self.graph) {
            (Some(r), Some((_, old))) if (r.w, r.h) == (old.w, old.h) => {
                if *old != r {
                    (*old, self.graph_look) = (r, NOWHERE);
                }
            }
            (Some(r), _) => {
                (self.graph, self.graph_look) = (None, NOWHERE);
                if now() >= self.graph_wait {
                    let scale = area.scale * cfg.font_px as f32 / 13.0;
                    let made = device.take().map_or_else(Device::new, Ok);
                    *device = made.as_ref().ok().cloned();
                    match made.and_then(|d| GraphWindow::new(d, at, r, scale)) {
                        Ok(g) => {
                            g.set_visible(self.shown || self.there > 0.0);
                            self.graph = Some((g, r));
                        }
                        Err(e) => {
                            *device = None;
                            self.graph_wait = now() + 30.0;
                            log(&format!("graph window: {e}"));
                        }
                    }
                }
            }
            (None, _) => self.graph = None,
        }
        self.paint();
    }
    /// Is it on its way somewhere: into sight or out of it, into a new picture or a new shape?
    pub fn moving(&self) -> bool {
        self.slide.is_some() || self.change.is_some()
    }
    /// Puts the overlay on screen as it is at this moment. Returns whether it is still on its way.
    pub fn paint(&mut self) -> bool {
        let t = now();
        if let Some(s) = &self.slide {
            let (there, over) = s.at(t);
            self.there = there;
            if over {
                self.slide = None;
            }
        }
        let Some(to) = &self.picture else {
            self.slide = None;
            return false;
        };
        let home = self.overlay.at;
        let step = self.change.as_ref().and_then(|m| Some((m.at(t)?, m.left(home.x))));
        if step.is_none() {
            self.change = None;
        }
        let in_shape = step.is_none();
        // it slides out from under the top edge, and back under it
        let up = motion::rise(self.there, self.scale);
        let (cv, left) = step.as_ref().map_or((to, home.x), |(cv, left)| (cv, *left));
        if let Err(e) = self.overlay.show_picture(cv, POINT { x: left, y: home.y - up }, (self.there * 255.0).round() as u8) {
            log(&format!("draw: {e}"));
        }
        // the graph comes along, but waits out of sight while the box changes its shape
        let look = (up, if in_shape { self.there } else { 0.0 });
        if let Some((g, r)) = self.graph.as_mut().filter(|_| look != self.graph_look) {
            g.place(POINT { x: home.x, y: home.y - up }, *r);
            // back after a new shape it comes up softly, by itself
            let back = self.graph_look.1 == 0.0 && self.there == 1.0 && self.graph_look != NOWHERE;
            if let Err(e) = g.set_opacity(look.1, back) {
                log(&format!("graph: {e}"));
            }
        }
        self.graph_look = look;
        if !self.shown && self.there == 0.0 {
            // out of sight: the windows can go
            self.overlay.set_visible(false);
            if let Some((g, _)) = &self.graph {
                g.set_visible(false);
            }
        }
        self.moving()
    }
    /// Moves the overlay to where it belongs now, without drawing it again.
    pub fn follow(&mut self, cfg: &Config, area: &Area) {
        let at = area.origin(cfg.place, self.size.0);
        (self.home, self.scale) = (Some((area.rect, cfg.place)), area.scale);
        if at == self.overlay.at {
            return;
        }
        if self.moving() {
            // the next step takes everything there
            (self.overlay.at, self.graph_look) = (at, NOWHERE);
            return;
        }
        self.overlay.move_to(at);
        if let Some((g, r)) = &self.graph {
            g.place(at, *r);
        }
    }
    pub fn show(&mut self, on: bool, device: &mut Option<Device>) {
        if self.shown == on {
            return;
        }
        self.shown = on;
        if on {
            self.frames.stats.pause(); // nobody counted while it was hidden
            self.advance(false, device); // and the graph stood still
        }
        self.slide = Some(Slide::new(self.there, on, now()));
        self.paint(); // as it is at the start of the way, before the windows can be seen
        if on {
            self.overlay.set_visible(true);
            if let Some((g, _)) = &self.graph {
                g.set_visible(true);
            }
        }
    }
    /// On top of everything while the game is active, otherwise right above the game: what covers the
    /// game then covers its overlay too.
    pub fn stack(&self, active: bool, raise: bool) {
        let mut windows = vec![self.overlay.hwnd];
        windows.extend(self.graph.as_ref().map(|(g, _)| g.hwnd));
        if active {
            overlay_win::put_on_top(&windows, self.window, raise);
        } else {
            overlay_win::put_above(&windows, self.window);
        }
    }
    /// Can the person see the part of the game where the overlay is?
    pub fn in_sight(&self) -> bool {
        self.shown && self.overlay.is_over(self.window, self.size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn run(pid: u32, source: u64, end: f64, fps: f64, seconds: f64) -> impl Iterator<Item = Frame> {
        let n = (fps * seconds) as i32;
        (0..n).map(move |i| Frame { pid, source, t: end - (n - 1 - i) as f64 / fps })
    }
    fn read(f: &mut Frames) -> (Option<u32>, Option<u32>) {
        let mut r = Readings::default();
        f.fill(&mut r, &Metrics { low01: true, ..Metrics::default() });
        (r.fps, r.low01)
    }
    /// The graph is a window of its own, and has to come along when the overlay changes its place in the
    /// same step as its numbers. Nothing is shown here: the windows are made and moved out of sight.
    #[test]
    fn the_graph_comes_along_to_a_new_place() {
        use minitoring_core::config::View;
        use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
        overlay_win::register_class();
        let area = Area { rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 }, scale: 1.0 };
        let mut cfg = Config { view: View::Graph, place: Place::Right, ..Config::default() };
        let mut r = Readings { fps: Some(141), ..Default::default() };
        let mut device = None;
        let mut m = Monitor::new(0, HWND::default(), "", Frames::default()).unwrap();
        m.update(&cfg, &r, &area, &mut device);
        if !m.has_graph() {
            return; // a machine without the graphics a graph needs
        }
        let left_top = |h: HWND| {
            let mut r = RECT::default();
            let _ = unsafe { GetWindowRect(h, &mut r) };
            (r.left, r.top)
        };
        let places = |m: &Monitor| (left_top(m.overlay.hwnd), left_top(m.graph.as_ref().unwrap().0.hwnd));
        let (text, graph) = places(&m);
        let inside = (graph.0 - text.0, graph.1 - text.1);
        assert!(text.0 > 1000 && inside.0 > 0 && inside.1 > 0, "{text:?} {graph:?}");
        for (place, fps) in [(Place::Left, 138), (Place::Right, 138), (Place::Left, 138), (Place::Center, 152), (Place::Right, 147)] {
            let before = places(&m).0;
            (cfg.place, r.fps) = (place, Some(fps));
            m.update(&cfg, &r, &area, &mut device);
            let (text, graph) = places(&m);
            assert_ne!(text, before, "{place:?}: the overlay has not moved");
            if place != Place::Center {
                assert_eq!((graph.0 - text.0, graph.1 - text.1), inside, "{place:?}: the graph is not where the overlay is");
            }
        }
    }
    #[test]
    fn two_games_are_counted_apart() {
        let end = now();
        let mut queue: Vec<Frame> = run(10, 7, end, 60.0, 5.0).chain(run(20, 7, end, 144.0, 5.0)).collect();
        queue.sort_by(|a, b| a.t.total_cmp(&b.t));
        let (mut a, mut b, mut c) = (Frames::default(), Frames::default(), Frames::default());
        a.take(&queue, 10, |_, _| {});
        b.take(&queue, 20, |_, _| {});
        c.take(&queue, 30, |_, _| panic!("not its frame"));
        assert_eq!(read(&mut a), (Some(60), Some(60)));
        assert_eq!(read(&mut b), (Some(144), Some(144)));
        assert_eq!(read(&mut c), (None, None));
        assert!(a.steady() && b.steady() && !c.steady());
    }
    #[test]
    fn a_swap_chain_beats_the_kernel_count() {
        let end = now();
        let queue: Vec<Frame> = run(10, frames::KERNEL, end, 200.0, 3.0).chain(run(10, 7, end, 100.0, 3.0)).collect();
        let mut f = Frames::default();
        f.take(&queue, 10, |_, _| {});
        assert_eq!(read(&mut f).0, Some(100));
    }
    #[test]
    fn a_menu_in_a_swap_chain_does_not_replace_a_vulkan_game() {
        let end = now();
        let mut f = Frames::default();
        f.take(&run(10, frames::KERNEL, end - 1.0, 100.0, 2.0).collect::<Vec<_>>(), 10, |_, _| {});
        let queue: Vec<Frame> = run(10, frames::KERNEL, end, 100.0, 1.0).chain(run(10, 7, end, 2.0, 1.0)).collect();
        f.take(&queue, 10, |_, _| {});
        assert_eq!(read(&mut f), (Some(100), Some(100)));
    }
}
