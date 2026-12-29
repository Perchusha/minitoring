//! Puts the parts together: once a second the sensors and the text, in between the frames and the graph.
use crate::{
    frames::Frames,
    games,
    gamescope::Gamescope,
    sensors::Sensors,
    system,
    tray::{Command, Tray},
    x11::{Action, Error, Frame, Keys, Message, X},
};
use minitoring_core::{
    canvas::{over, Canvas},
    config::{Config, Place},
    games::{file_name, set_rule, Kind},
    graph::Graph,
    motion::{rise, Morph, Slide},
    overlay::*,
    status::{Status, Why},
    update,
    words::fill,
};
use std::{collections::HashMap, fs, path::Path, path::PathBuf, process::ExitCode, time::SystemTime};

/// How often it looks at what has changed around it: the games, the settings, a new version. The numbers
/// are read as often as the settings say.
const TICK_S: f64 = 1.0;
/// How often the graph moves.
const GRAPH_S: f64 = 1.0 / 30.0;
/// How often the overlay is drawn while it is on its way: into sight, into a new picture or a new shape.
const MOVE_S: f64 = 1.0 / 60.0;
/// How often the frames that X has counted are picked up. They carry their own time, so this can be slow.
const FRAMES_S: f64 = 0.1;
/// The graph runs this far behind, so that every frame is known before its place slides into view.
const DELAY: f64 = 0.3;
const GRAPH_SPEED: f64 = 40.0; // px per second at 100% scaling
/// The settings window died while a hotkey was being picked: take the hotkeys back.
const KEYS_BACK_S: f64 = 20.0;
/// How often to see whether it is time to look for a new version.
const UPDATE_S: f64 = 120.0;
/// Steam's own number, for its library and menus.
const STEAM: u32 = 769;

const HELP: &str = "\
Minitoring: FPS and hardware monitoring for games

  minitoring-linux            start the overlay
  minitoring-linux toggle     show or hide it
  minitoring-linux view       next view: Minimal, Detailed, Graph
  minitoring-linux place      next position: left, center, right
  minitoring-linux --verbose  start, and print every reading

The settings are in ~/.config/minitoring/config.toml. Changes there work at once.";

fn now() -> f64 {
    let mut t = libc::timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut t) };
    t.tv_sec as f64 + t.tv_nsec as f64 / 1e9
}
fn time_of_day() -> (u8, u8) {
    unsafe {
        let t = libc::time(std::ptr::null_mut());
        let mut tm = std::mem::zeroed();
        libc::localtime_r(&t, &mut tm);
        (tm.tm_hour as u8, tm.tm_min as u8)
    }
}
/// Sleeps until one of `fds` has something or the time is up.
fn wait(fds: &[i32], seconds: f64) {
    let mut p: Vec<_> = fds.iter().map(|fd| libc::pollfd { fd: *fd, events: libc::POLLIN, revents: 0 }).collect();
    unsafe { libc::poll(p.as_mut_ptr(), p.len() as _, (seconds.max(0.0) * 1000.0).ceil() as i32) };
}
fn act(cfg: &mut Config, a: Action) {
    match a {
        Action::Toggle => cfg.visible = !cfg.visible,
        Action::NextView => cfg.view = cfg.view.next(),
        Action::NextPlace => cfg.place = cfg.place.next(),
    }
}

/// The game out of what gamescope shows and what is in use, or 0. Steam's library is no game, and neither
/// is a game that waits behind one of Steam's menus.
fn game_of((shown, used): (u32, u32)) -> u32 {
    if shown == STEAM || used == STEAM {
        0
    } else {
        shown
    }
}

/// Where the overlay belongs now.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Target {
    area: Rect,
    scale: f32,
    /// The window of the game, or its number in gamescope; 0 on the desktop.
    game: u32,
}
impl Target {
    fn origin(&self, place: Place, w: i32) -> (i32, i32) {
        let (mx, my) = ((18.0 * self.scale) as i32, (16.0 * self.scale) as i32);
        let a = self.area;
        let x = match place {
            Place::Left => a.x + mx,
            Place::Center => a.x + (a.w - w) / 2,
            Place::Right => a.x + a.w - mx - w,
        };
        (x, a.y + my)
    }
}

struct App {
    x: X,
    keys: Vec<Keys>,
    gamescope: Option<Gamescope>,
    cfg: Config,
    file: PathBuf,
    file_time: Option<SystemTime>,
    sensors: Sensors,
    /// By the window of the game, or its number in gamescope.
    frames: HashMap<u32, Frames>,
    kinds: HashMap<u32, (String, Kind)>,
    /// What this computer can't tell and which programs turned out to be games, as the settings window was told.
    status: Status,
    /// The last active program and whether it counts as a game.
    last_app: Option<(String, bool)>,
    /// Only on the desktop.
    tray: Option<Tray>,
    /// When to take the hotkeys back.
    keys_back: Option<f64>,
    next_update: f64,
    /// What gamescope shows, and what is in use.
    apps: (u32, u32),
    target: Option<Target>,
    scene: Option<Scene>,
    picture: Option<Picture>,
    /// How the picture before is changing into `picture`.
    change: Option<Morph>,
    /// How much of the overlay is in sight, 0 to 1, and its way in or out while that lasts.
    there: f32,
    slide: Option<Slide>,
    /// Where `picture` begins on the screen, what it hangs in and at which side, and how large things are there.
    at: (i32, i32),
    home: Option<(Rect, Place)>,
    scale: f32,
    /// When the next step of the way is due.
    next_move: f64,
    graph: Option<Graph>,
    room: Room,
    verbose: bool,
}

impl App {
    fn new(verbose: bool) -> Result<Self, Error> {
        // a gamescope in a window on the desktop is not where this overlay is
        let gamescope = if Keys::in_gamescope()? { Gamescope::connect().transpose()? } else { None };
        let x = X::connect(gamescope.is_some())?;
        let sensors = Sensors::new(Path::new("/"), now());
        let place = if gamescope.is_some() { "gamescope" } else { "desktop" };
        eprintln!("minitoring: {place}; {}", sensors.describe());
        if gamescope.as_ref().is_some_and(|g| !g.counts_frames()) {
            eprintln!("minitoring: this gamescope is too old to tell frame times, so there is no FPS");
        }
        let file = system::config_path();
        if !file.exists() {
            Config::default().save(&file)?;
        }
        let mut status = sensors.status();
        status.frames = gamescope.as_ref().is_some_and(|g| !g.counts_frames()).then_some(Why::Hardware);
        if status != Status::load(&system::data_dir()) {
            if let Err(e) = status.save(&system::data_dir()) {
                eprintln!("minitoring: status: {e}");
            }
        }
        let mut app = Self {
            x,
            keys: Keys::connect(gamescope.is_some())?,
            gamescope,
            cfg: Config::load(&file),
            file_time: None,
            file,
            sensors,
            frames: HashMap::new(),
            kinds: HashMap::new(),
            status,
            last_app: None,
            tray: None,
            keys_back: None,
            next_update: now() + UPDATE_S,
            apps: (0, 0),
            target: None,
            scene: None,
            picture: None,
            change: None,
            there: 0.0,
            slide: None,
            at: (0, 0),
            home: None,
            scale: 1.0,
            next_move: 0.0,
            graph: None,
            room: Room::default(),
            verbose,
        };
        app.file_time = app.modified();
        app.take_keys()?;
        if app.gamescope.is_none() {
            match Tray::new(&app.cfg) {
                Ok(t) => app.tray = Some(t),
                Err(e) => eprintln!("minitoring: no icon next to the clock: {e}"),
            }
        }
        Ok(app)
    }
    fn modified(&self) -> Option<SystemTime> {
        fs::metadata(&self.file).and_then(|m| m.modified()).ok()
    }
    fn take_keys(&mut self) -> Result<(), Error> {
        for k in &mut self.keys {
            for key in k.set(&self.cfg.hotkeys)? {
                eprintln!("minitoring: hotkey {key} is taken by another program");
            }
        }
        Ok(())
    }
    fn reload(&mut self) -> Result<(), Error> {
        let time = self.modified();
        if time != self.file_time {
            self.file_time = time;
            let old = std::mem::replace(&mut self.cfg, Config::load(&self.file));
            if old.hotkeys != self.cfg.hotkeys {
                self.take_keys()?;
            }
            if old.apps != self.cfg.apps {
                self.kinds.clear();
            }
            if old.autostart != self.cfg.autostart {
                system::set_autostart(self.cfg.autostart);
            }
        }
        Ok(())
    }

    fn find_target(&mut self) -> Result<Option<Target>, Error> {
        if !self.cfg.visible {
            return Ok(None);
        }
        if self.gamescope.is_some() {
            let apps = self.x.gamescope_apps()?;
            if apps != self.apps {
                self.apps = apps;
                eprintln!("minitoring: shown: app {}, in use: app {}", apps.0, apps.1);
            }
            let app = game_of(apps);
            let area = self.x.screen()?;
            let scale = (area.h as f32 / 1080.0).clamp(1.0, 4.0);
            return Ok((app != 0).then_some(Target { area, scale, game: app }));
        }
        let scale = self.x.desktop_scale();
        if let Some(w) = self.x.active()? {
            if let Some(area) = self.game_area(w, scale)? {
                return Ok(Some(Target { area, scale, game: w }));
            }
        }
        let screen = if self.cfg.on_desktop { self.x.monitors()?.first().copied() } else { None };
        Ok(screen.map(|area| Target { area, scale, game: 0 }))
    }
    /// The area of window `w`, if it is a game.
    fn game_area(&mut self, w: u32, scale: f32) -> Result<Option<Rect>, Error> {
        let Some(area) = self.x.window_area(w).filter(|a| a.w as f32 >= 480.0 * scale && a.h as f32 >= 200.0 * scale) else {
            return Ok(None);
        };
        if !self.kinds.contains_key(&w) {
            let Some(pid) = self.x.pid(w) else { return Ok(None) };
            let k = games::of_process(pid, &self.cfg.apps);
            if self.verbose {
                eprintln!("window {w:#x}, pid {pid}: {k:?}");
            }
            self.kinds.insert(w, k);
        }
        let (path, kind) = self.kinds[&w].clone();
        self.last_app = (!path.is_empty()).then(|| (path.clone(), kind == Kind::Game));
        if kind == Kind::App {
            return Ok(None);
        }
        if self.cfg.metrics().needs_frames() || kind == Kind::Unknown {
            self.x.count_frames(w)?;
        }
        let full = || self.x.monitors().is_ok_and(|m| m.contains(&area));
        let game = kind == Kind::Game || (full() && self.frames.get(&w).is_some_and(|f| f.steady(now())));
        if let Some(a) = &mut self.last_app {
            a.1 = game;
        }
        // the settings window can't see how a program behaves, so it is told
        if game && kind == Kind::Unknown && !path.is_empty() && !self.status.learned.contains(&path) {
            self.status.learned.push(path);
            if let Err(e) = self.status.save(&system::data_dir()) {
                eprintln!("minitoring: status: {e}");
            }
        }
        Ok(game.then_some(area))
    }

    /// Finds out where to be, and starts or stops the counting there.
    fn retarget(&mut self) -> Result<(), Error> {
        let new = self.find_target()?;
        let game = |t: Option<Target>| t.map(|t| t.game);
        if game(new) != game(self.target) {
            if let Some(g) = &mut self.graph {
                g.clear();
            }
            if let Some(f) = new.and_then(|t| self.frames.get_mut(&t.game)) {
                f.pause();
            }
        }
        self.target = new;
        if let Some(g) = &mut self.gamescope {
            g.follow(if self.cfg.metrics().needs_frames() { game(new).unwrap_or(0) } else { 0 });
        }
        if !self.cfg.visible && self.x.is_counting() {
            self.x.stop_counting()?;
        }
        if new.is_none() {
            self.leave()?;
        }
        Ok(())
    }
    /// Nothing to show: the overlay slides out of sight, and then its window goes.
    fn leave(&mut self) -> Result<(), Error> {
        if self.there > 0.0 && self.picture.is_some() {
            self.slide_to(false);
            return Ok(());
        }
        (self.scene, self.picture, self.change, self.slide) = (None, None, None, None);
        self.x.hide()
    }
    /// Sets out into sight or out of it, unless it is there or on that way already.
    fn slide_to(&mut self, show: bool) {
        let on_the_way = self.slide.as_ref().map(|s| s.shows());
        let arrived = on_the_way.is_none() && self.there == if show { 1.0 } else { 0.0 };
        if on_the_way != Some(show) && !arrived {
            (self.slide, self.next_move) = (Some(Slide::new(self.there, show, now())), now());
        }
    }
    /// Is it on its way somewhere: into sight or out of it, into a new picture or a new shape?
    fn moving(&self) -> bool {
        self.slide.is_some() || self.change.is_some()
    }

    fn collect(&mut self, queue: Vec<Frame>) -> Result<(), Error> {
        let mut new: Vec<(u32, u32, f64, Option<f32>)> = queue.into_iter().map(|f| (f.game, f.source, f.t, None)).collect();
        if let Some(g) = &mut self.gamescope {
            // always read what came, or the program would be woken up for it again and again
            let (seen, now) = (g.frames()?, now());
            new.extend(self.target.iter().flat_map(|t| seen.iter().map(|ms| (t.game, 0, now, Some(*ms)))));
        }
        for (game, source, t, ms) in new {
            let frame = self.frames.entry(game).or_default().push(source, t, ms);
            if let (Some((t, ms)), Some(g)) = (frame.filter(|_| self.target.is_some_and(|t| t.game == game)), &mut self.graph) {
                g.push(t, ms);
            }
        }
        Ok(())
    }

    /// Once a second.
    fn tick(&mut self) -> Result<(), Error> {
        for f in self.frames.values_mut() {
            f.choose();
        }
        if self.gamescope.is_none() {
            let open = self.x.games();
            self.frames.retain(|w, _| open.contains(w));
        }
        self.reload()?;
        self.retarget()?;
        if self.keys_back.is_some_and(|t| now() > t) {
            self.pause_keys(false)?;
        }
        if now() > self.next_update {
            self.next_update = now() + UPDATE_S;
            self.keep_updated();
        }
        self.update()
    }

    fn update(&mut self) -> Result<(), Error> {
        let Some(t) = self.target else { return Ok(()) };
        let m = *self.cfg.metrics();
        let mut r = self.sensors.read(&m, now());
        if let Some(f) = self.frames.get_mut(&t.game) {
            f.fill(&mut r, &m, now());
        }
        r.time = m.time.then(time_of_day);
        if self.verbose {
            eprintln!("{t:?} {r:?}");
        }
        self.room.update(&r, now());
        self.show(t, Scene::new(&self.cfg, &r, &self.room, t.scale))
    }
    fn show(&mut self, t: Target, scene: Scene) -> Result<(), Error> {
        let home = Some((t.area, self.cfg.place));
        let same = self.scene.as_ref() == Some(&scene);
        if !same {
            let p = scene.draw();
            let left = t.origin(self.cfg.place, p.canvas.w as i32).0;
            // the last picture can be seen changing only where it is: in sight, and hanging in the same place
            let in_place = self.there > 0.0 && home == self.home;
            let before = self.change.take();
            if let (Some(old), Some(was)) = (self.picture.take().filter(|_| in_place), &self.scene) {
                self.change = Morph::next(before, (&old.canvas, was, self.at.0), (&p.canvas, &scene, left), now());
            }
            (self.picture, self.scene) = (Some(p), Some(scene));
        }
        let Some(p) = &self.picture else { return Ok(()) };
        let at = t.origin(self.cfg.place, p.canvas.w as i32);
        let moved = at != self.at || home != self.home;
        (self.at, self.home, self.scale) = (at, home, t.scale);
        match (p.graph, &self.graph) {
            (Some(r), Some(g)) if g.h == r.h as usize => {}
            (Some(r), _) => {
                let scale = t.scale * self.cfg.font_px as f32 / 13.0;
                self.graph = Some(Graph::new(GRAPH_SPEED * scale as f64, r.h as usize, 1.4 * scale, 20.0));
            }
            (None, _) => self.graph = None,
        }
        self.slide_to(true);
        if !same || moved {
            self.paint()?;
        }
        Ok(())
    }
    /// Puts the overlay on screen as it is at this moment: the picture, or what is on the way to it, as
    /// far in sight as it has come.
    fn paint(&mut self) -> Result<(), Error> {
        let t = now();
        self.next_move = t + MOVE_S;
        if let Some(s) = &self.slide {
            let (there, over) = s.at(t);
            self.there = there;
            if over {
                self.slide = None;
            }
        }
        let Some(p) = self.picture.as_ref().filter(|_| self.there > 0.0 || self.slide.is_some()) else {
            // out of sight: the window can go
            (self.scene, self.picture, self.change, self.slide) = (None, None, None, None);
            return self.x.hide();
        };
        // asked first: a box that has arrived by now is drawn once more, as the new picture itself
        let step = self.change.as_ref().and_then(|m| Some((m.at(t)?, m.left(self.at.0))));
        if step.is_none() {
            self.change = None;
        }
        let (cv, left) = step.as_ref().map_or((&p.canvas, self.at.0), |(cv, left)| (cv, *left));
        let all = Rect { x: 0, y: 0, w: cv.w as i32, h: cv.h as i32 };
        // it slides out from under the top edge, and back under it
        self.x.place(Rect { x: left, y: self.at.1 - rise(self.there, self.scale), ..all })?;
        self.x.show()?;
        // the graph waits out of sight while the box changes its shape
        let mut px = if step.is_some() { cv.px.clone() } else { self.with_graph(all) };
        if self.there < 1.0 {
            px = Canvas { w: cv.w, h: cv.h, px }.dimmed(self.there).px;
        }
        self.x.draw_all(&px)
    }
    /// The part `r` of the picture, with the graph as it is now.
    fn with_graph(&self, r: Rect) -> Vec<u32> {
        let Some(cv) = self.picture.as_ref().map(|p| &p.canvas) else { return Vec::new() };
        let row = |y: i32| (y as usize * cv.w + r.x as usize)..(y as usize * cv.w + (r.x + r.w) as usize);
        let mut out: Vec<u32> = (r.y..r.y + r.h).flat_map(|y| &cv.px[row(y)]).copied().collect();
        if let (Some(g), Some(at)) = (&self.graph, self.picture.as_ref().and_then(|p| p.graph)) {
            let mut line = Vec::new();
            g.draw(g.column_at(now() - DELAY) - at.w as i64, at.w as usize, &mut line);
            for (i, s) in line.iter().enumerate().filter(|(_, s)| **s != 0) {
                let (x, y) = (at.x + i as i32 % at.w - r.x, at.y + i as i32 / at.w - r.y);
                over(&mut out[(y * r.w + x) as usize], MINT, (s >> 24) as f32 / 255.0);
            }
        }
        out
    }
    fn move_graph(&self) -> Result<(), Error> {
        // on its way into sight or into a new shape the whole overlay is drawn at every step
        if self.slide.is_some() || self.there < 1.0 || self.change.is_some() {
            return Ok(());
        }
        match (self.target, self.picture.as_ref().and_then(|p| p.graph)) {
            (Some(t), Some(at)) if t.game != 0 => self.x.draw(at, &self.with_graph(at)),
            _ => Ok(()),
        }
    }

    fn pause_keys(&mut self, on: bool) -> Result<(), Error> {
        self.keys_back = on.then(|| now() + KEYS_BACK_S);
        if on {
            self.keys.iter_mut().try_for_each(|k| k.release())
        } else {
            self.take_keys()
        }
    }
    /// Once a day lets the settings program look for a new version. If there is one, it installs it, which
    /// ends this program and starts the new one.
    fn keep_updated(&self) {
        let due = self.cfg.auto_update && system::is_installed() && update::State::load(&system::data_dir()).is_due(system::seconds());
        if due && !games::any_running(&self.cfg.apps) {
            system::start_settings(&[update::ARG]);
        }
    }
    /// After a start: says how the last update went, if there was one.
    fn report_update(&self) {
        let dir = system::data_dir();
        let mut state = update::State::load(&dir);
        let before = state.clone();
        let w = self.cfg.language.words(&system::language());
        match state.outcome(update::Version::current()) {
            update::Outcome::Updated => system::notify(false, w.updated_title, &fill(w.updated_text, &[&update::Version::current()])),
            update::Outcome::Failed(v) => system::notify(true, w.update_failed_title, &fill(w.update_failed_text, &[&v])),
            update::Outcome::Nothing => {}
        }
        if state != before {
            if let Err(e) = state.save(&dir) {
                eprintln!("minitoring: update: {e}");
            }
        }
    }

    /// Does what was chosen in the menu. Returns false to quit.
    fn obey(&mut self, c: Command) -> bool {
        match c {
            Command::Toggle => act(&mut self.cfg, Action::Toggle),
            Command::View(v) => self.cfg.view = v,
            Command::Place(p) => self.cfg.place = p,
            Command::ToggleGame => {
                if let Some((path, game)) = &mut self.last_app {
                    *game = !*game;
                    set_rule(&mut self.cfg.apps, path, *game);
                    self.kinds.clear();
                }
            }
            Command::Settings => system::start_settings(&[]),
            Command::Quit => return false,
        }
        true
    }

    /// How long the numbers stay before they are read again, in seconds.
    fn every(&self) -> f64 {
        self.cfg.refresh_ms as f64 / 1000.0
    }
    fn run(&mut self) -> Result<(), Error> {
        let mut next_tick = now();
        let mut next_look = now();
        let mut next_step = now();
        // game mode has no place for windows and messages
        if self.tray.is_some() {
            self.report_update();
            if !self.cfg.welcomed {
                system::start_settings(&[]);
            }
        }
        loop {
            let mut queue = Vec::new();
            let moved = self.x.events(&mut queue, now())?;
            for m in std::mem::take(&mut self.x.messages) {
                match m {
                    Message::Reload => next_tick = now(),
                    Message::PauseKeys(on) => self.pause_keys(on)?,
                }
            }
            let mut actions = Vec::new();
            for k in &self.keys {
                actions.extend(k.pressed()?);
            }
            self.collect(queue)?;
            for a in &actions {
                act(&mut self.cfg, *a);
            }
            let commands = self.tray.as_mut().map(|t| t.chosen()).unwrap_or_default();
            for c in &commands {
                if !self.obey(*c) {
                    return Ok(());
                }
            }
            let changed = !actions.is_empty() || !commands.is_empty();
            if changed {
                self.cfg.save(&self.file)?;
                self.file_time = self.modified();
            }
            let t = now();
            if moved || changed || t >= next_tick {
                if t >= next_tick {
                    self.tick()?;
                    next_tick = (next_tick + TICK_S).max(now());
                    // a tick reads the numbers too: the looks between two ticks are counted from it
                    next_look = t + self.every();
                } else {
                    self.retarget()?;
                    self.update()?;
                }
                if let Some(t) = &mut self.tray {
                    let app = self.last_app.as_ref().map(|(path, game)| (file_name(path).to_string(), *game));
                    t.update(&self.cfg, app);
                }
            } else if self.target.is_some() && t >= next_look {
                self.update()?;
                next_look = (next_look + self.every()).max(now());
            }
            if self.moving() && now() >= self.next_move {
                self.paint()?;
            }
            let graph = self.target.is_some_and(|t| t.game != 0) && self.graph.is_some();
            if now() >= next_step {
                if graph {
                    self.move_graph()?;
                }
                next_step = now() + if graph { GRAPH_S } else { FRAMES_S };
            }
            // frames from X can wait for the next step, everything else wakes this up
            let counting = self.x.is_counting();
            let mut fds: Vec<i32> = self.gamescope.iter().map(|g| g.fd()).chain(self.keys.iter().map(|k| k.fd())).collect();
            fds.extend(self.tray.iter().map(|t| t.fd()));
            if !counting {
                fds.push(self.x.fd());
            }
            // the numbers may be wanted more often than once a second, but only while they are in sight
            let next_tick = if self.target.is_some() { next_tick.min(next_look) } else { next_tick };
            let next = if counting || graph { next_step.min(next_tick) } else { next_tick };
            wait(&fds, if self.moving() { next.min(self.next_move) } else { next } - now());
        }
    }
}

/// Only one overlay runs at a time. The lock is held for as long as the file stays open.
fn lock() -> Option<fs::File> {
    // a settings folder of its own means a separate copy, for trying things out
    let dir = ["MINITORING_DIR", "XDG_RUNTIME_DIR"].into_iter().find_map(std::env::var_os);
    let f = fs::File::create(dir.map_or_else(std::env::temp_dir, PathBuf::from).join("minitoring.lock")).ok()?;
    f.try_lock().ok()?;
    Some(f)
}

pub fn main() -> ExitCode {
    let arg = std::env::args().nth(1);
    let action = match arg.as_deref() {
        None | Some("--verbose") => None,
        Some("toggle") => Some(Action::Toggle),
        Some("view") => Some(Action::NextView),
        Some("place") => Some(Action::NextPlace),
        Some(a) => {
            println!("{HELP}");
            return if matches!(a, "--help" | "-h" | "help") { ExitCode::SUCCESS } else { ExitCode::FAILURE };
        }
    };
    let result = match action {
        // the running overlay sees the change in the file
        Some(a) => {
            let file = system::config_path();
            let mut cfg = Config::load(&file);
            act(&mut cfg, a);
            cfg.save(&file).map_err(Error::from)
        }
        None => {
            let Some(_lock) = lock() else {
                eprintln!("minitoring: already running");
                // started once more by hand: show that it is there, as on Windows. Game mode has no place for it
                if std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| d != "gamescope") {
                    system::start_settings(&[]);
                }
                return ExitCode::SUCCESS;
            };
            App::new(arg.is_some()).and_then(|mut a| a.run())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("minitoring: {e}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_games_in_game_mode() {
        assert_eq!(game_of((570, 570)), 570);
        assert_eq!(game_of((STEAM, STEAM)), 0, "the library");
        assert_eq!(game_of((570, STEAM)), 0, "a menu over the game");
        assert_eq!(game_of((0, 0)), 0, "Steam while it starts");
        assert_eq!(game_of((570, 0)), 570);
    }
}
