#![windows_subsystem = "windows"]
//! Minitoring: a small FPS, temperature and load overlay that lives in the tray.
mod amd;
mod frames;
mod graph_win;
mod overlay_win;
mod sensors;
mod task;
mod tray;
mod util;

use graph_win::GraphWindow;
use minitoring_core::{config::*, games, hotkey::Hotkey, ipc, overlay::*, stats::FrameStats};
use minitoring_win::Kind;
use overlay_win::OverlayWindow;
use std::{cell::RefCell, path::PathBuf, sync::OnceLock};
use util::*;
use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const TICK: usize = 1; // once a second: sensors and text
const GRAPH: usize = 2; // ten times a second: hand new frames to the graph
const FOLLOW: usize = 4; // only while a game window is being dragged
const KEYS_BACK: usize = 3; // take the hotkeys back if the settings window died while picking one

struct Messages {
    reload: u32,
    quit: u32,
    pause_keys: u32,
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
            taskbar: reg("TaskbarCreated"),
        }
    })
}

struct App {
    main: HWND,
    cfg: Config,
    file: PathBuf,
    overlay: OverlayWindow,
    graph: Option<(GraphWindow, Rect)>,
    device: Option<graph_win::Device>,
    scene: Option<Scene>,
    room: Room,
    sensors: Option<sensors::Sensors>,
    session: Option<frames::Session>,
    session_failed: bool,
    stats: FrameStats,
    last_frame: f64,
    /// When the current run of frames without a pause began.
    run_start: f64,
    window: HWND,
    kind: Kind,
    path: String,
    /// The last program the person used, apart from the desktop and Minitoring itself.
    last_app: String,
    /// Games recognised by how they behave, until Minitoring is closed.
    learned: Vec<games::Rule>,
    ticks: u32,
    size: (i32, i32),
    pid: u32,
    source: u64,
    queue: Vec<(u64, f64)>,
    shown: bool,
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

/// The active window and the process whose frames count. Store apps draw in a child of a shared frame window.
fn foreground() -> (HWND, u32) {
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
        let h = GetForegroundWindow();
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut name = [0u16; 32];
        let n = GetClassNameW(h, &mut name) as usize;
        if String::from_utf16_lossy(&name[..n]) == "ApplicationFrameWindow" {
            let mut found = (pid, pid);
            let _ = EnumChildWindows(Some(h), Some(child), LPARAM(&mut found as *mut _ as isize));
            pid = found.1;
        }
        (h, pid)
    }
}

impl App {
    fn metrics(&self) -> Metrics {
        *self.cfg.metrics()
    }

    /// Brings everything in line with the settings: what runs, what is stopped, what is on screen.
    fn apply(&mut self) {
        let on = self.cfg.visible;
        tray::update(self.main, on, &self.cfg.hotkeys.toggle.to_string());
        unsafe {
            if on {
                SetTimer(Some(self.main), TICK, 1000, None);
            } else {
                let _ = KillTimer(Some(self.main), TICK);
            }
        }
        if on && self.sensors.is_none() {
            self.sensors = Some(sensors::Sensors::open());
        }
        self.scene = None;
        if on {
            self.pid = 0; // look at the active program afresh: its rule may have changed
            self.retarget();
            self.tick();
        } else {
            self.graph = None;
            self.show(false);
            self.count_frames(false);
        }
        self.graph_timer();
    }
    fn graph_timer(&self) {
        unsafe {
            if self.graph.is_some() && self.shown {
                SetTimer(Some(self.main), GRAPH, 100, None);
            } else {
                let _ = KillTimer(Some(self.main), GRAPH);
            }
        }
    }
    fn show(&mut self, on: bool) {
        if self.shown != on {
            self.shown = on;
            self.overlay.set_visible(on);
            if let Some((g, _)) = &self.graph {
                g.set_visible(on);
            }
            self.graph_timer();
        }
    }
    fn forget_frames(&mut self) {
        self.stats.reset();
        self.last_frame = 0.0;
        self.source = 0;
        if let Some((g, _)) = &mut self.graph {
            g.graph.clear();
            let _ = g.restart();
        }
    }
    fn retarget(&mut self) {
        let (window, pid) = foreground();
        if pid != 0 && pid != unsafe { GetCurrentProcessId() } {
            self.window = window;
        }
        if pid != self.pid && pid != 0 && pid != unsafe { GetCurrentProcessId() } {
            self.pid = pid;
            self.path = minitoring_win::process_path(pid);
            self.identify();
            if !games::is_system(&self.path) && !self.path.is_empty() {
                self.last_app = self.path.clone();
            }
            frames::set_target(pid);
            self.forget_frames();
            self.count_frames(self.may_be_game());
        }
        if self.shown {
            self.overlay.raise();
            self.follow();
        }
    }
    fn identify(&mut self) {
        self.kind = minitoring_win::classify(&self.path, &self.cfg.apps);
        if self.kind == Kind::Unknown {
            self.kind = games::by_path(&self.path, &self.learned);
        }
    }
    /// Frames are counted only for games and for full-screen programs we can't place yet.
    fn may_be_game(&self) -> bool {
        match self.kind {
            Kind::Game => true,
            Kind::App => false,
            Kind::Unknown => minitoring_win::is_fullscreen(self.window),
        }
    }
    /// Starts or stops listening to frame events. On the desktop nothing is listened to at all.
    fn count_frames(&mut self, on: bool) {
        let on = on && self.cfg.visible && self.metrics().needs_frames();
        if !on {
            self.session = None;
            self.session_failed = false;
        } else if self.session.is_none() && !self.session_failed && self.sim.is_none() {
            match frames::Session::start() {
                Ok(s) => self.session = Some(s),
                Err(e) => {
                    self.session_failed = true;
                    log(&format!("frame events: {e}"));
                }
            }
        }
    }
    /// Once a second, for a program that neither its path nor Windows could place: full screen with a
    /// steady stream of frames for a few seconds is a game.
    fn watch_unknown(&mut self) {
        if self.kind != Kind::Unknown {
            return;
        }
        self.ticks += 1;
        if self.ticks.is_multiple_of(10) {
            self.identify(); // Windows may have recognised it by now
        }
        let candidate = self.may_be_game();
        let steady = now() - self.last_frame < 1.5 && self.last_frame - self.run_start > 4.0;
        if self.kind == Kind::Unknown && candidate && steady && self.stats.fps(self.last_frame).is_some_and(|f| f >= 20) {
            self.kind = Kind::Game;
            games::set_rule(&mut self.learned, &self.path, true);
        }
        self.count_frames(candidate);
    }
    fn in_game(&self) -> bool {
        self.kind == Kind::Game
    }
    fn area(&self) -> overlay_win::Area {
        if self.in_game() {
            if let Some(a) = overlay_win::inside_window(self.window) {
                return a;
            }
        }
        overlay_win::primary_screen()
    }
    /// Moves the overlay to where it belongs now, without drawing it again.
    fn follow(&mut self) {
        let at = self.area().origin(self.cfg.place, self.size.0);
        if at != self.overlay.at {
            self.overlay.move_to(at);
            if let Some((g, r)) = &self.graph {
                g.place(at, *r);
            }
        }
    }

    /// Moves new frames into the statistics and the graph.
    fn collect(&mut self) {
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
                self.queue.push((2, s.t));
            }
        } else if let Some(s) = &self.session {
            s.flush();
            frames::drain(&mut self.queue);
        } else {
            return;
        }
        // a game can own several swap chains: follow the busiest one, and the kernel's count only without any
        let mut counts: Vec<(u64, usize)> = Vec::new();
        for (k, _) in &self.queue {
            match counts.iter_mut().find(|c| c.0 == *k) {
                Some(c) => c.1 += 1,
                None => counts.push((*k, 1)),
            }
        }
        if let Some(best) = counts.iter().max_by_key(|c| (c.0 != frames::KERNEL, c.1, c.0 == self.source)) {
            let current = counts.iter().find(|c| c.0 == self.source).map_or(0, |c| c.1);
            let upgrade = self.source == frames::KERNEL && best.0 != frames::KERNEL;
            let idle = now() - self.last_frame > 1.0;
            if best.0 != self.source
                && (upgrade || (current == 0 && idle) || (current > 0 && best.1 > current * 2 && best.0 != frames::KERNEL))
            {
                self.source = best.0;
                self.stats.reset();
            }
        }
        let mut rescaled = false;
        for i in 0..self.queue.len() {
            let (k, t) = self.queue[i];
            if k == self.source {
                let ms = self.stats.push(t);
                if t - self.last_frame > 0.5 {
                    self.run_start = t;
                }
                self.last_frame = t;
                if let Some((g, _)) = &mut self.graph {
                    rescaled |= g.graph.push(t, ms);
                }
            }
        }
        if let Some((g, _)) = &mut self.graph {
            if let Err(e) = g.advance(rescaled) {
                log(&format!("graph: {e}"));
                (self.graph, self.device) = (None, None);
                self.scene = None;
            }
        }
    }

    fn tick(&mut self) {
        self.collect();
        let m = self.metrics();
        // events come in batches, so "now" for the statistics is the newest frame
        self.watch_unknown();
        let playing = self.in_game() && now() - self.last_frame < 2.5;
        if !self.cfg.on_desktop && !self.in_game() {
            return self.show(false);
        }
        let mut r = self.sensors.as_mut().map(|s| s.read(&m)).unwrap_or_default();
        if playing {
            r.fps = self.stats.fps(self.last_frame);
            r.frame_time = r.fps.map(|f| 1000.0 / f as f32);
            r.low01 = m.low01.then(|| self.stats.low(0.001)).flatten();
            r.low1 = m.low1.then(|| self.stats.low(0.01)).flatten();
        }
        self.room.update(&r, now());
        let area = self.area();
        let scene = Scene::new(&self.cfg, &r, &self.room, area.scale);
        if self.scene.as_ref() != Some(&scene) {
            let p = scene.draw();
            self.size = (p.canvas.w as i32, p.canvas.h as i32);
            let at = area.origin(self.cfg.place, self.size.0);
            if let Err(e) = self.overlay.show_picture(&p.canvas, at) {
                log(&format!("draw: {e}"));
            }
            self.scene = Some(scene);
            match (p.graph, &self.graph) {
                (Some(r), Some((g, old))) if (r.w, r.h) == (old.w, old.h) => {
                    g.place(at, r);
                    self.graph.as_mut().unwrap().1 = r;
                }
                (Some(r), _) => {
                    self.graph = None;
                    let scale = area.scale * self.cfg.font_px as f32 / 13.0;
                    let device = self.device.take().map_or_else(graph_win::Device::new, Ok);
                    self.device = device.as_ref().ok().cloned();
                    match device.and_then(|d| GraphWindow::new(d, self.overlay.hwnd, at, r, scale)) {
                        Ok(g) => {
                            g.set_visible(self.shown);
                            self.graph = Some((g, r));
                        }
                        Err(e) => {
                            self.device = None;
                            log(&format!("graph window: {e}"));
                        }
                    }
                    self.graph_timer();
                }
                (None, _) => self.graph = None,
            }
        } else {
            self.follow();
        }
        self.show(true);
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
                let game = minitoring_win::classify(&self.last_app, &self.cfg.apps) == Kind::Game;
                games::set_rule(&mut self.cfg.apps, &self.last_app, !game);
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
        unsafe {
            if let Ok(h) = FindWindowW(None, PCWSTR(wide(ipc::SETTINGS_TITLE).as_ptr())) {
                let _ = ShowWindow(h, SW_RESTORE);
                let _ = SetForegroundWindow(h);
                return;
            }
        }
        let exe = std::env::current_exe().unwrap_or_default().with_file_name("minitoring-settings.exe");
        if let Err(e) = std::process::Command::new(&exe).spawn() {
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
        self.apply();
    }
    fn register_keys(&self, on: bool) {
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
        if !busy.is_empty() {
            log(&format!("hotkeys taken: {}", busy.join(", ")));
            tray::balloon(
                self.main,
                "Hotkey is taken",
                &format!("{} is used by another program. Pick a different key in the settings.", busy.join(", ")),
            );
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
        if h == a.window && a.shown && event == EVENT_SYSTEM_MOVESIZESTART {
            SetTimer(Some(a.main), FOLLOW, 10, None);
        } else {
            let _ = KillTimer(Some(a.main), FOLLOW);
            a.follow();
        }
    });
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let m = messages();
    match msg {
        WM_TIMER if wp.0 == TICK => drop(with(|a| a.tick())),
        WM_TIMER if wp.0 == GRAPH => drop(with(|a| a.collect())),
        WM_TIMER if wp.0 == FOLLOW => drop(with(|a| a.follow())),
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
                    (!a.last_app.is_empty()).then(|| {
                        (games::file_name(&a.last_app).to_string(), minitoring_win::classify(&a.last_app, &a.cfg.apps) == Kind::Game)
                    })
                };
                if let Some((cfg, app)) = with(|a| (a.cfg.clone(), app(a))) {
                    if let Some(c) = tray::menu(h, &cfg, app) {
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
        WM_DISPLAYCHANGE | WM_DPICHANGED => drop(with(|a| {
            a.scene = None;
            a.graph = None;
        })),
        WM_ENDSESSION if wp.0 != 0 => drop(APP.with(|a| a.take())),
        WM_DESTROY => {
            tray::remove(h);
            drop(APP.with(|a| a.take()));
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
        _ if msg == m.quit => drop(DestroyWindow(h)),
        _ if msg == m.taskbar => drop(with(|a| tray::update(h, a.cfg.visible, &a.cfg.hotkeys.toggle.to_string()))),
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
    unsafe {
        let _ = SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_SYSTEM32);
    }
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
        if !task::elevated() && !has("--no-elevate") {
            task::relaunch_elevated();
            return;
        }
        log_start();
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
            overlay: OverlayWindow::new().expect("overlay window"),
            graph: None,
            device: None,
            scene: None,
            room: Room::default(),
            sensors: None,
            session: None,
            session_failed: false,
            stats: FrameStats::default(),
            last_frame: 0.0,
            run_start: 0.0,
            window: HWND::default(),
            kind: Kind::App,
            path: String::new(),
            last_app: String::new(),
            learned: Vec::new(),
            ticks: 0,
            size: (0, 0),
            pid: 0,
            source: 0,
            queue: Vec::new(),
            shown: false,
            sim,
        };
        APP.with(|a| *a.borrow_mut() = Some(app));
        with(|a| {
            a.apply();
            a.register_keys(true);
            if first_run {
                a.save();
                a.open_settings();
            }
        });
        let hook =
            SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(on_foreground), 0, 0, WINEVENT_OUTOFCONTEXT);
        let drag = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_drag), 0, 0, WINEVENT_OUTOFCONTEXT);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            DispatchMessageW(&msg);
        }
        let _ = UnhookWinEvent(hook);
        let _ = UnhookWinEvent(drag);
    }
}
