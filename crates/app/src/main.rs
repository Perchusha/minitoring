#![windows_subsystem = "windows"]
//! Minitoring: a small FPS, temperature and load overlay that lives in the tray.
mod amd;
mod frames;
mod graph_win;
mod monitor;
mod overlay_win;
mod sensors;
mod task;
mod tray;
mod util;

use frames::Frame;
use minitoring_core::{
    config::*,
    games,
    hotkey::Hotkey,
    ipc,
    overlay::Readings,
    status::{Status, Why},
    update,
    words::{fill, Words},
};
use minitoring_win::Kind;
use monitor::{Frames, Monitor};
use std::{cell::RefCell, path::PathBuf, sync::OnceLock};
use util::*;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TICK: usize = 1; // as often as the settings say, once a second unless changed: sensors and text
const GRAPH: usize = 2; // ten times a second: hand new frames to the graphs
const FOLLOW: usize = 4; // only while a game window is being dragged
const TRAY: usize = 6; // until the icon could be added
const UPDATE: usize = 5; // now and then: is it time to look for a new version?
const KEYS_BACK: usize = 3; // take the hotkeys back if the settings window died while picking one
const MOTION: usize = 7; // only while an overlay is on its way: in or out, into a new picture or shape

const SETTINGS_EXE: &str = "minitoring-settings.exe";

struct Messages {
    reload: u32,
    quit: u32,
    pause_keys: u32,
    is_busy: u32,
    taskbar: u32,
}
fn messages() -> &'static Messages {
    static M: OnceLock<Messages> = OnceLock::new();
    M.get_or_init(|| {
        let reg = |s: &str| unsafe { RegisterWindowMessageW(PCWSTR(wide(s).as_ptr())) };
        Messages {
            reload: reg(ipc::MSG_RELOAD),
            quit: reg(ipc::MSG_QUIT),
            pause_keys: reg(ipc::MSG_PAUSE_KEYS),
            is_busy: reg(ipc::MSG_IS_BUSY),
            taskbar: reg("TaskbarCreated"),
        }
    })
}

struct App {
    main: HWND,
    cfg: Config,
    file: PathBuf,
    /// One for every open game, for as long as the game runs.
    games: Vec<Monitor>,
    /// Shown while no game can be seen.
    desktop: Monitor,
    device: Option<graph_win::Device>,
    readings: Readings,
    sensors: Option<sensors::Sensors>,
    /// What this computer can't tell, as the settings window was told last.
    status: Status,
    session: Option<frames::Session>,
    /// After a failure it is tried again, but not before this time.
    session_wait: f64,
    session_error: String,
    /// Hotkeys that belong to another program.
    busy_keys: Vec<String>,
    /// The game window that is being moved.
    dragged: HWND,
    /// The active program: the last one that isn't Minitoring itself.
    window: HWND,
    pid: u32,
    kind: Kind,
    path: String,
    /// Frames of the active program while it may still turn out to be a game.
    candidate: Option<Frames>,
    /// The last program the person used, apart from the desktop and Minitoring itself.
    last_app: String,
    /// Games recognised by how they behave, until Minitoring is closed.
    learned: Vec<games::Rule>,
    /// Have the open windows been searched for games since the rules changed?
    searched: bool,
    /// When Windows is asked again whether the active program is a game after all.
    ask_again: f64,
    queue: Vec<Frame>,
    graph_on: bool,
    /// When the graphs last got their frames; how often they came too late to be drawn in time, the worst
    /// delay, and when that is written down.
    fed: f64,
    late: (u32, f64, f64),
    /// The longest this program took over its own work since the log last told of a wait, in seconds: a
    /// whole tick, the sensors in it, and a step of the graph. A wait that is longer than these was not
    /// its own doing.
    own: [f64; 3],
    /// How often the numbers are read now, in ms; 0 while they are not read at all.
    tick_ms: u32,
    sim: Option<Sim>,
}
/// Made-up frames for trying the look without a game: `--sim 144`.
struct Sim {
    fps: f64,
    t: f64,
    seed: u32,
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });
fn with<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

fn take_app() -> Option<App> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.take()))
}

/// The process whose frames count for a window. Store apps draw in a child of a shared frame window.
fn process_of(h: HWND) -> u32 {
    unsafe extern "system" fn child(h: HWND, l: LPARAM) -> BOOL {
        let out = &mut *(l.0 as *mut (u32, u32));
        let mut p = 0;
        GetWindowThreadProcessId(h, Some(&mut p));
        if p != out.0 {
            out.1 = p;
        }
        (p == out.0).into()
    }
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        if String::from_utf16_lossy(&name[..n]) == "ApplicationFrameWindow" {
            let mut found = (pid, pid);
            let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut found as *mut _ as isize));
            pid = found.1;
        }
        pid
    }
}
/// The window of a process that the overlay can hold on to, now or once it is restored.
fn window_of(open: &[HWND], pid: u32) -> Option<HWND> {
    let own = || open.iter().copied().filter(|h| process_of(*h) == pid);
    own().find(|h| overlay_win::inside_window(*h).is_some()).or_else(|| own().find(|h| unsafe { IsIconic(*h).as_bool() }))
}
/// The active window and its process, unless it is one of our own.
fn active() -> Option<(HWND, u32)> {
    let window = unsafe { GetForegroundWindow() };
    let pid = process_of(window);
    (pid != 0 && pid != unsafe { GetCurrentProcessId() }).then_some((window, pid))
}
fn settings_window() -> Option<HWND> {
    unsafe { FindWindowW(None, PCWSTR(wide(ipc::SETTINGS_TITLE).as_ptr())).ok() }
}
fn exists(h: HWND) -> bool {
    unsafe { IsWindow(Some(h)).as_bool() }
}
/// Closed, or hidden for good: some games only hide the window of their launcher or opening screen.
fn is_gone(h: HWND) -> bool {
    unsafe { !exists(h) || (!IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool()) }
}
/// Where the overlay of a game goes. Nowhere while the game is minimized.
fn area_of(window: HWND, active: bool) -> Option<overlay_win::Area> {
    // a small window can't hold the overlay, so it goes to the screen while the game is active
    overlay_win::inside_window(window).or_else(|| (active && overlay_win::is_open(window)).then(|| overlay_win::screen_of(window)))
}

impl App {
    fn metrics(&self) -> Metrics {
        *self.cfg.metrics()
    }
    /// The texts of the menu and the messages, in the language of the settings.
    fn words(&self) -> &'static Words {
        self.cfg.language.words(minitoring_win::system::language())
    }
    /// Writes down what is missing on this computer and which programs turned out to be games, for the
    /// settings window to explain. Only when something has changed.
    fn share_status(&mut self) {
        let mut s = self.status.clone();
        s.frames = (!task::elevated()).then_some(Why::Rights);
        s.learned = self.learned.iter().map(|r| r.path.clone()).collect();
        if let Some(sensors) = &self.sensors {
            sensors.describe(&mut s);
        }
        if s != self.status {
            if let Err(e) = s.save(&data_dir()) {
                log(&format!("status: {e}"));
            }
            self.status = s;
        }
    }

    /// Brings everything in line with the settings: what runs, what is stopped, what is on screen.
    fn apply(&mut self) {
        let on = self.cfg.visible;
        self.update_tray();
        if !on {
            let _ = unsafe { KillTimer(Some(self.main), TICK) };
            self.tick_ms = 0;
            // they slide out of sight first; `settle` lets go of them after that
            for g in &mut self.games {
                g.show(false, &mut self.device);
            }
            self.desktop.show(false, &mut self.device);
            (self.pid, self.candidate, self.searched) = (0, None, false);
            self.path.clear();
            self.keep_moving();
            return self.listen();
        }
        if self.sensors.is_none() {
            self.sensors = Some(sensors::Sensors::open());
        }
        self.monitors().for_each(Monitor::redraw);
        if !std::mem::replace(&mut self.searched, true) {
            self.find_games();
        }
        self.retarget();
        self.tick();
    }
    fn update_tray(&self) {
        let done = tray::update(self.main, self.cfg.visible, &self.cfg.hotkeys.toggle.to_string(), self.words());
        unsafe {
            if done {
                let _ = KillTimer(Some(self.main), TRAY);
            } else {
                SetTimer(Some(self.main), TRAY, 5000, None); // Explorer is busy or not there yet
            }
        }
    }
    fn monitors(&mut self) -> impl Iterator<Item = &mut Monitor> {
        self.games.iter_mut().chain([&mut self.desktop])
    }
    /// Gives an overlay to every game that is open already and takes it from what is no longer a game.
    fn find_games(&mut self) {
        self.kind = self.kind_of(&self.path);
        let mut games = std::mem::take(&mut self.games);
        games.retain(|g| self.kind_of(&g.path) == Kind::Game);
        self.games = games;
        let open = minitoring_win::open_windows();
        let mut seen: Vec<u32> = self.games.iter().map(|g| g.pid).chain([unsafe { GetCurrentProcessId() }]).collect();
        for h in &open {
            let pid = process_of(*h);
            if seen.contains(&pid) {
                continue;
            }
            seen.push(pid);
            let path = minitoring_win::process_path(pid);
            if self.kind_of(&path) == Kind::Game {
                if let Some(w) = window_of(&open, pid) {
                    self.attach(pid, w, &path, Frames::default());
                }
            }
        }
    }
    fn attach(&mut self, pid: u32, window: HWND, path: &str, frames: Frames) {
        if let Some(g) = self.games.iter_mut().find(|g| g.pid == pid) {
            // not to a small dialog of the game while its main window is there
            if g.window != window && (overlay_win::inside_window(window).is_some() || is_gone(g.window)) {
                g.window = window;
            }
            return;
        }
        match Monitor::new(pid, window, path, frames) {
            Ok(m) => self.games.push(m),
            Err(e) => log(&format!("overlay window: {e}")),
        }
    }
    /// Lets go of games that were closed and finds the new window of one that replaced it.
    fn check_windows(&mut self) {
        if !self.games.iter().any(|g| is_gone(g.window)) {
            return;
        }
        let open = minitoring_win::open_windows();
        self.games.retain_mut(|g| {
            if is_gone(g.window) {
                match window_of(&open, g.pid) {
                    Some(w) => g.window = w,
                    None => return minitoring_win::process_path(g.pid) == g.path,
                }
            }
            true
        });
        if self.kind == Kind::Game && !self.games.iter().any(|g| g.pid == self.pid) {
            self.kind = Kind::App; // it was closed, and nothing else has become active yet
        }
    }

    /// Looks at which program is active now.
    fn retarget(&mut self) {
        if let Some((window, pid)) = active() {
            self.window = window;
            if pid != self.pid {
                self.pid = pid;
                self.path = minitoring_win::process_path(pid);
                self.kind = self.kind_of(&self.path);
                self.candidate = None;
                if !games::is_system(&self.path) && !self.path.is_empty() {
                    self.last_app = self.path.clone();
                }
            }
            if self.kind == Kind::Game {
                self.attach(pid, window, &self.path.clone(), Frames::default());
            }
            self.watch_unknown();
        }
        self.refresh(true);
    }
    fn kind_of(&self, path: &str) -> Kind {
        match minitoring_win::classify(path, &self.cfg.apps) {
            Kind::Unknown => games::by_path(path, &self.learned),
            k => k,
        }
    }
    /// For a program that neither its path nor Windows could place: full screen with a steady stream of
    /// frames for a few seconds is a game.
    fn watch_unknown(&mut self) {
        if self.kind != Kind::Unknown || !minitoring_win::is_fullscreen(self.window) {
            self.candidate = None;
        } else if self.candidate.get_or_insert_default().steady() {
            self.kind = Kind::Game;
            games::set_rule(&mut self.learned, &self.path, true);
            let frames = self.candidate.take().unwrap_or_default();
            self.attach(self.pid, self.window, &self.path.clone(), frames);
        }
    }

    /// Puts every overlay where it belongs, with the latest readings. `raise`: the active window has changed.
    fn refresh(&mut self, raise: bool) {
        if !self.cfg.visible {
            return; // the last ones may still be on their way out
        }
        let mut in_sight = false;
        for g in &mut self.games {
            let active = g.pid == self.pid;
            if let Some(area) = area_of(g.window, active) {
                g.update(&self.cfg, &self.readings, &area, &mut self.device);
                g.stack(active, raise);
                g.show(true, &mut self.device);
                in_sight |= g.in_sight();
            } else {
                g.show(false, &mut self.device);
            }
        }
        // one is enough: next to a game that can be seen the desktop doesn't need its own
        let desktop = self.cfg.on_desktop && self.kind != Kind::Game && !in_sight;
        if desktop {
            self.desktop.update(&self.cfg, &self.readings, &overlay_win::primary_screen(), &mut self.device);
            self.desktop.stack(true, raise);
        }
        self.desktop.show(desktop, &mut self.device);
        self.keep_moving();
        self.listen();
        self.pace();
    }
    /// The numbers are read as often as the settings say while an overlay shows them. Waiting for a game,
    /// a look around once a second is enough.
    fn pace(&mut self) {
        let ms = if self.monitors().any(|m| m.shown) { self.cfg.refresh_ms } else { 1000 };
        if std::mem::replace(&mut self.tick_ms, ms) != ms {
            unsafe { SetTimer(Some(self.main), TICK, ms, None) };
        }
    }
    /// Starts the steps of whatever is on its way now.
    fn keep_moving(&mut self) {
        if self.monitors().any(|m| m.moving()) {
            // as often as Windows wakes a program up: about 64 times a second
            unsafe { SetTimer(Some(self.main), MOTION, 10, None) };
        } else {
            self.settle();
        }
    }
    /// The next step of every overlay that is on its way.
    fn step(&mut self) {
        let going = self.monitors().filter(|m| m.moving()).fold(false, |going, m| m.paint() | going);
        if !going {
            self.settle();
        }
    }
    /// Everything has arrived.
    fn settle(&mut self) {
        let _ = unsafe { KillTimer(Some(self.main), MOTION) };
        if !self.cfg.visible {
            // hidden, and out of sight by now: nothing is kept
            self.games.clear();
            self.desktop.drop_graph();
        }
    }
    /// Starts or stops listening to frame events: only games on screen and programs that may be one are
    /// counted. Without any, nothing is listened to at all.
    fn listen(&mut self) {
        let mut pids: Vec<u32> = self.games.iter().filter(|g| g.shown).map(|g| g.pid).collect();
        pids.extend(self.candidate.is_some().then_some(self.pid));
        let on = self.cfg.visible && self.metrics().needs_frames() && !pids.is_empty();
        frames::set_targets(&pids);
        if !on {
            self.session = None;
            self.session_wait = 0.0;
        } else if self.session.is_none() && now() >= self.session_wait && self.sim.is_none() {
            match frames::Session::start() {
                Ok(s) => self.session = Some(s),
                Err(e) => {
                    self.session_wait = now() + 60.0;
                    let e = e.to_string();
                    if self.session_error != e {
                        log(&format!("frame events: {e}"));
                        self.session_error = e;
                    }
                }
            }
        }
        // on the desktop only made-up frames move the graph
        let graph = self.games.iter().chain(self.sim.is_some().then_some(&self.desktop)).any(|m| m.shown && m.has_graph());
        if self.graph_on != graph {
            self.graph_on = graph;
            unsafe {
                if graph {
                    SetTimer(Some(self.main), GRAPH, 100, None);
                } else {
                    let _ = KillTimer(Some(self.main), GRAPH);
                }
            }
        }
    }
    /// The game windows were moved.
    fn follow(&mut self) {
        if !exists(self.dragged) {
            let _ = unsafe { KillTimer(Some(self.main), FOLLOW) };
        }
        for g in self.games.iter_mut().filter(|g| g.shown) {
            if let Some(area) = area_of(g.window, g.pid == self.pid) {
                g.follow(&self.cfg, &area);
            }
        }
    }

    /// A step of the graphs, ten times a second.
    fn collect(&mut self) {
        self.watch_the_clock();
        self.feed();
        self.took(2, self.fed);
    }
    /// Moves new frames into the statistics and the graphs.
    fn feed(&mut self) {
        if let Some(s) = &mut self.sim {
            self.queue.clear();
            let end = now();
            if s.t < end - 1.0 {
                s.t = end - 1.0;
            }
            while s.t < end {
                s.seed = s.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let slow = if s.seed >> 22 == 7 { 2.4 } else { 1.0 };
                s.t += (0.9 + 0.2 * (s.seed >> 16 & 255) as f64 / 255.0) * slow / s.fps;
                self.queue.push(Frame { pid: frames::ANY, source: 2, t: s.t });
            }
            self.desktop.collect(&self.queue, &mut self.device);
        } else if let Some(s) = &self.session {
            if !s.flush() {
                // ended from outside, for example by the copy of another person on this computer
                (self.session, self.session_wait) = (None, now() + 10.0);
            }
            frames::drain(&mut self.queue);
        } else {
            return;
        }
        for g in &mut self.games {
            g.collect(&self.queue, &mut self.device);
        }
        if let Some(f) = &mut self.candidate {
            f.take(&self.queue, self.pid, |_, _| {});
        }
    }

    /// The graph draws each frame a little before its place comes into view. If this program is kept
    /// waiting for longer than that, the line shows up in pieces: worth a line in the log, now and then.
    fn watch_the_clock(&mut self) {
        let t = now();
        let waited = t - std::mem::replace(&mut self.fed, t);
        // a longer wait is a computer that slept
        if self.graph_on && (graph_win::DELAY..10.0).contains(&waited) {
            self.late = (self.late.0 + 1, self.late.1.max(waited), self.late.2);
        }
        if self.late.0 > 0 && t >= self.late.2 {
            let [tick, sensors, graph] = self.own.map(|s| (s * 1000.0).round());
            let own = format!("own work at most: a tick {tick} ms, the sensors in it {sensors} ms, a step of the graph {graph} ms");
            log(&format!("graph: kept waiting {} times, up to {:.0} ms; {own}", self.late.0, self.late.1 * 1000.0));
            (self.late, self.own) = ((0, 0.0, t + 60.0), [0.0; 3]);
        }
    }
    /// Notes how long a piece of this program's own work took, counted from `since`.
    fn took(&mut self, what: usize, since: f64) {
        self.own[what] = self.own[what].max(now() - since);
    }

    fn tick(&mut self) {
        let start = now();
        self.collect();
        self.check_windows();
        // Windows tells about every change, but a store app may get its real process only later
        if active().is_some_and(|a| a != (self.window, self.pid)) {
            self.retarget();
        } else if self.kind == Kind::Game && exists(self.window) {
            self.attach(self.pid, self.window, &self.path.clone(), Frames::default());
        }
        if self.kind == Kind::Unknown && now() >= self.ask_again {
            self.ask_again = now() + 10.0;
            self.kind = self.kind_of(&self.path); // Windows may have recognised it by now
            if self.kind == Kind::Game {
                let frames = self.candidate.take().unwrap_or_default();
                self.attach(self.pid, self.window, &self.path.clone(), frames);
            }
        }
        self.watch_unknown();
        if self.cfg.on_desktop || self.games.iter().any(|g| area_of(g.window, g.pid == self.pid).is_some()) {
            let (m, t) = (self.metrics(), now());
            self.readings = self.sensors.as_mut().map(|s| s.read(&m)).unwrap_or_default();
            self.took(1, t);
        }
        self.share_status();
        self.refresh(false);
        self.took(0, start);
    }

    fn save(&self) {
        if let Err(e) = self.cfg.save(&self.file) {
            log(&format!("save settings: {e}"));
        }
    }
    fn run(&mut self, c: tray::Command) {
        match c {
            tray::Command::Toggle => self.cfg.visible = !self.cfg.visible,
            tray::Command::View(v) => (self.cfg.view, self.cfg.visible) = (v, true),
            tray::Command::Place(p) => (self.cfg.place, self.cfg.visible) = (p, true),
            tray::Command::ToggleGame => {
                let game = self.kind_of(&self.last_app) == Kind::Game;
                games::set_rule(&mut self.cfg.apps, &self.last_app, !game);
                self.searched = false;
            }
            tray::Command::Settings => return self.open_settings(),
            tray::Command::Quit => {
                let _ = unsafe { DestroyWindow(self.main) };
                return;
            }
        }
        self.save();
        self.apply();
    }
    fn open_settings(&self) {
        if let Some(h) = settings_window() {
            unsafe {
                let _ = ShowWindowAsync(h, SW_RESTORE); // doesn't wait for a window that hangs
                let _ = SetForegroundWindow(h);
            }
            return;
        }
        if let Err(e) = std::process::Command::new(program_dir().join(SETTINGS_EXE)).spawn() {
            log(&format!("settings window: {e}"));
        }
    }
    fn reload(&mut self) {
        let old = std::mem::replace(&mut self.cfg, Config::load(&self.file));
        if old.autostart != self.cfg.autostart && task::elevated() && task::exists() {
            if let Err(e) = task::install(self.cfg.autostart) {
                log(&format!("autostart: {e}"));
            }
        }
        self.searched = false;
        self.apply();
    }
    fn register_keys(&mut self, on: bool) {
        let k = &self.cfg.hotkeys;
        let mut busy = Vec::new();
        for (id, hk) in [(1, k.toggle), (2, k.next_view), (3, k.next_place)] {
            unsafe {
                let _ = UnregisterHotKey(Some(self.main), id);
                if on && hk.is_set() && RegisterHotKey(Some(self.main), id, modifiers(hk), hk.vk as u32).is_err() {
                    busy.push(hk.to_string());
                }
            }
        }
        // said once, not again with every change of the settings
        if on && std::mem::replace(&mut self.busy_keys, busy.clone()) != busy && !busy.is_empty() {
            log(&format!("hotkeys taken: {}", busy.join(", ")));
            let w = self.words();
            tray::balloon(self.main, true, w.key_taken_title, &fill(w.key_taken_text, &[&busy.join(", ")]));
        }
    }
}

impl App {
    /// Once a day lets the settings program look for a new version. If there is one, its installer closes
    /// this program and starts the new one.
    fn keep_updated(&self) {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let due = self.cfg.auto_update && update::State::load(&data_dir()).is_due(now) && update::is_installed(&program_dir());
        if !due || self.is_busy() {
            return;
        }
        if let Err(e) = std::process::Command::new(program_dir().join(SETTINGS_EXE)).arg(update::ARG).spawn() {
            log(&format!("update: {e}"));
        }
    }
    /// An update by itself would be in the way now: a game or the settings window is open.
    fn is_busy(&self) -> bool {
        let is_game = |h: HWND| self.kind_of(&minitoring_win::process_path(process_of(h))) == Kind::Game;
        settings_window().is_some() || !self.games.is_empty() || minitoring_win::open_windows().into_iter().any(is_game)
    }
    /// After a start: says how the last update went, if there was one.
    fn report_update(&self) {
        let mut state = update::State::load(&data_dir());
        let before = state.clone();
        let w = self.words();
        match state.outcome(update::Version::current()) {
            update::Outcome::Updated => {
                tray::balloon(self.main, false, w.updated_title, &fill(w.updated_text, &[&update::Version::current()]))
            }
            update::Outcome::Failed(v) => {
                log(&format!("update to {v} failed, see update.log next to the program"));
                tray::balloon(self.main, true, w.update_failed_title, &fill(w.update_failed_text, &[&v]));
            }
            update::Outcome::Nothing => {}
        }
        if state != before {
            if let Err(e) = state.save(&data_dir()) {
                log(&format!("update: {e}"));
            }
        }
    }
}

fn modifiers(h: Hotkey) -> HOT_KEY_MODIFIERS {
    HOT_KEY_MODIFIERS(h.mods as u32) | MOD_NOREPEAT // our bits are the same as Windows'
}

unsafe extern "system" fn on_foreground(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    with(|a| {
        if a.cfg.visible {
            a.retarget()
        }
    });
}
unsafe extern "system" fn on_drag(_: HWINEVENTHOOK, event: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    with(|a| {
        if event == EVENT_SYSTEM_MOVESIZESTART && a.games.iter().any(|g| g.window == h && g.shown) {
            a.dragged = h;
            SetTimer(Some(a.main), FOLLOW, 10, None);
        } else {
            let _ = KillTimer(Some(a.main), FOLLOW);
            a.follow();
        }
    });
}

unsafe extern "system" fn on_minimize(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    with(|a| {
        if a.games.iter().any(|g| g.window == h) {
            a.refresh(false);
        }
    });
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let m = messages();
    match msg {
        WM_TIMER if wp.0 == TICK => drop(with(|a| a.tick())),
        WM_TIMER if wp.0 == GRAPH => drop(with(|a| a.collect())),
        WM_TIMER if wp.0 == FOLLOW => drop(with(|a| a.follow())),
        WM_TIMER if wp.0 == MOTION => drop(with(|a| a.step())),
        WM_TIMER if wp.0 == TRAY => drop(with(|a| a.update_tray())),
        WM_TIMER if wp.0 == UPDATE => {
            SetTimer(Some(h), UPDATE, 10 * 60_000, None); // the first time comes sooner
            let _ = std::fs::remove_file(program_dir().join(update::INSTALLER)); // left over from the last update
            with(|a| a.keep_updated());
        }
        WM_TIMER if wp.0 == KEYS_BACK => {
            let _ = KillTimer(Some(h), KEYS_BACK);
            with(|a| a.register_keys(true));
        }
        WM_HOTKEY => {
            with(|a| {
                let c = match wp.0 {
                    1 => tray::Command::Toggle,
                    2 => tray::Command::View(if a.cfg.visible { a.cfg.view.next() } else { a.cfg.view }),
                    _ => tray::Command::Place(if a.cfg.visible { a.cfg.place.next() } else { a.cfg.place }),
                };
                a.run(c)
            });
        }
        tray::CALLBACK => match lp.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => drop(with(|a| a.open_settings())),
            WM_RBUTTONUP => {
                // the menu runs its own message loop, so the settings are copied and the app is not held
                let app = |a: &App| {
                    (!a.last_app.is_empty()).then(|| (games::file_name(&a.last_app).to_string(), a.kind_of(&a.last_app) == Kind::Game))
                };
                if let Some((cfg, app, words)) = with(|a| (a.cfg.clone(), app(a), a.words())) {
                    if let Some(c) = tray::menu(h, &cfg, app, words) {
                        let _ = PostMessageW(Some(h), RUN, WPARAM(encode(c)), LPARAM(0));
                    }
                }
            }
            _ => {}
        },
        RUN => {
            if let Some(c) = decode(wp.0) {
                if c == tray::Command::Quit {
                    let _ = DestroyWindow(h);
                } else {
                    with(|a| a.run(c));
                }
            }
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED => drop(with(|a| a.monitors().for_each(Monitor::drop_graph))),
        WM_ENDSESSION if wp.0 != 0 => drop(take_app()),
        WM_DESTROY => {
            tray::remove(h);
            drop(take_app());
            PostQuitMessage(0);
        }
        _ if msg == m.reload => drop(with(|a| {
            a.reload();
            a.register_keys(true);
        })),
        _ if msg == m.pause_keys => {
            with(|a| a.register_keys(wp.0 == 0));
            if wp.0 != 0 {
                SetTimer(Some(h), KEYS_BACK, 20_000, None);
            } else {
                let _ = KillTimer(Some(h), KEYS_BACK);
            }
        }
        _ if msg == m.is_busy => return LRESULT(with(|a| a.is_busy()).unwrap_or(true) as isize),
        _ if msg == m.quit => drop(DestroyWindow(h)),
        _ if msg == m.taskbar => drop(with(|a| a.update_tray())),
        _ => return DefWindowProcW(h, msg, wp, lp),
    }
    LRESULT(0)
}

const RUN: u32 = WM_APP + 2;
fn encode(c: tray::Command) -> usize {
    match c {
        tray::Command::Toggle => 1,
        tray::Command::Settings => 2,
        tray::Command::Quit => 3,
        tray::Command::ToggleGame => 4,
        tray::Command::View(v) => 10 + v as usize,
        tray::Command::Place(p) => 20 + p as usize,
    }
}
fn decode(n: usize) -> Option<tray::Command> {
    Some(match n {
        1 => tray::Command::Toggle,
        2 => tray::Command::Settings,
        3 => tray::Command::Quit,
        4 => tray::Command::ToggleGame,
        10..=12 => tray::Command::View(View::ALL[n - 10]),
        20..=22 => tray::Command::Place(Place::ALL[n - 20]),
        _ => return None,
    })
}

/// Asks a running copy to close and waits until it has.
fn quit_running() {
    unsafe {
        let Ok(h) = FindWindowW(PCWSTR(wide(ipc::MAIN_CLASS).as_ptr()), None) else { return };
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let _ = PostMessageW(Some(h), messages().quit, WPARAM(0), LPARAM(0));
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, 5000);
            let _ = CloseHandle(p);
        }
    }
}

fn main() {
    minitoring_win::system::harden();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |a: &str| args.iter().any(|x| x == a);
    adopt_old_settings();
    if has("--install-task") {
        let r = task::install(Config::load(&config_path()).autostart);
        std::process::exit(r.is_err() as i32);
    }
    if has("--remove-task") {
        std::process::exit(!task::remove() as i32);
    }
    if has(sensors::RATED_ARG) {
        std::process::exit(sensors::rated_mw().unwrap_or(0));
    }
    if has("--quit") {
        return quit_running();
    }
    unsafe {
        // a second start just opens the settings of the first one
        let running = FindWindowW(PCWSTR(wide(ipc::MAIN_CLASS).as_ptr()), None);
        if let Ok(h) = running {
            let _ = PostMessageW(Some(h), RUN, WPARAM(encode(tray::Command::Settings)), LPARAM(0));
            return;
        }
        let elevated = task::elevated();
        if !elevated && !has("--no-elevate") && !has(task::FROM_TASK) {
            task::relaunch_elevated();
            return;
        }
        // Like Task Manager: a game that keeps every core busy must not keep the numbers and the graph
        // waiting. There is little to do each time, so nothing is taken from the game.
        let _ = SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS);
        log_start();
        if !elevated {
            log("no administrator rights: no FPS and no CPU temperature");
        }
        tray::allow_dark_menu();
        overlay_win::register_class();
        let class = wide(ipc::MAIN_CLASS);
        let inst: HINSTANCE = GetModuleHandleW(None).unwrap_or_default().into();
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: inst,
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        });
        let main = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            w!("Minitoring"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(inst),
            None,
        )
        .expect("window");
        // Explorer and the settings window run with fewer rights; let exactly these messages through
        let m = messages();
        for msg in [m.reload, m.quit, m.pause_keys, m.taskbar, RUN, tray::CALLBACK] {
            let _ = ChangeWindowMessageFilterEx(main, msg, MSGFLT_ALLOW, None);
        }
        let path = config_path();
        let cfg = Config::load(&path);
        let first_run = !cfg.welcomed;
        let sim =
            args.iter().position(|a| a == "--sim").and_then(|i| args.get(i + 1)?.parse().ok()).map(|fps| Sim { fps, t: 0.0, seed: 1 });
        let app = App {
            main,
            cfg,
            file: path,
            games: Vec::new(),
            desktop: Monitor::new(0, HWND::default(), "", Frames::default()).expect("overlay window"),
            device: None,
            readings: Readings::default(),
            sensors: None,
            // what the sensors said the last time holds until they are asked again
            status: Status::load(&data_dir()),
            session: None,
            session_wait: 0.0,
            session_error: String::new(),
            busy_keys: Vec::new(),
            dragged: HWND::default(),
            window: HWND::default(),
            pid: 0,
            kind: Kind::App,
            path: String::new(),
            candidate: None,
            last_app: String::new(),
            learned: Vec::new(),
            searched: false,
            ask_again: 0.0,
            queue: Vec::new(),
            graph_on: false,
            fed: 0.0,
            late: (0, 0.0, 0.0),
            own: [0.0; 3],
            tick_ms: 0,
            sim,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        // before the first look at the windows, so that no change is missed
        let hook =
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let drag = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_drag), 0, 0, WINEVENT_OUTOFCONTEXT);
        let minimize =
            SetWinEventHook(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, None, Some(on_minimize), 0, 0, WINEVENT_OUTOFCONTEXT);
        with(|a| {
            a.apply();
            a.share_status();
            a.register_keys(true);
            a.report_update();
            if first_run {
                a.save();
                a.open_settings();
            }
        });
        SetTimer(Some(main), UPDATE, 2 * 60_000, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(hook);
        let _ = UnhookWinEvent(drag);
        let _ = UnhookWinEvent(minimize);
    }
}
