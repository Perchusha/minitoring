#![windows_subsystem = "windows"]
//! The settings window. It is a separate program, so its memory is gone once it is closed.
#[cfg_attr(windows, path = "system_windows.rs")]
#[cfg_attr(not(windows), path = "system_linux.rs")]
mod system;
mod update;
mod widgets;

use eframe::egui::*;
use minitoring_core::{
    config::*,
    games::{self, Kind},
    hotkey::Hotkey,
    ipc,
    update::Version,
};
use std::{
    path::PathBuf,
    sync::mpsc::{channel, Receiver, TryRecvError},
    time::{Duration, Instant, SystemTime},
};
use widgets::*;

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Toggle,
    NextView,
    NextPlace,
}
impl Key {
    const ALL: [Key; 3] = [Key::Toggle, Key::NextView, Key::NextPlace];
    fn title(self) -> &'static str {
        ["Show or hide", "Next view", "Next position"][self as usize]
    }
    fn of(self, h: &mut Hotkeys) -> &mut Hotkey {
        match self {
            Key::Toggle => &mut h.toggle,
            Key::NextView => &mut h.next_view,
            Key::NextPlace => &mut h.next_place,
        }
    }
}

impl Update {
    fn check() -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(update::check().map(|o| o.map(|o| o.version)).map_err(update::Problem::text)));
        Self::Checking(rx)
    }
    fn install() -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || tx.send(update::install_newest(true)));
        Self::Installing(rx, Instant::now())
    }
    /// Looks whether the work in the background is done.
    fn advance(&mut self) {
        let next = match self {
            Self::Checking(rx) => match rx.try_recv() {
                Ok(Ok(None)) => Self::Newest,
                Ok(Ok(Some(v))) => Self::Available(v),
                Ok(Err(e)) => Self::Failed(e),
                Err(_) => return,
            },
            Self::Installing(rx, since) => match rx.try_recv() {
                // normally the installer closes this window within seconds
                Ok(Ok(update::Done::Started)) => {
                    *since = Instant::now();
                    return;
                }
                Ok(Ok(_)) => Self::Newest,
                Ok(Err(e)) => Self::Failed(e),
                Err(TryRecvError::Disconnected) if since.elapsed() > Duration::from_secs(180) => {
                    Self::Failed("The update did not finish. Try again, or download it from GitHub".into())
                }
                _ => return,
            },
            _ => return,
        };
        *self = next;
    }
}

struct Picking {
    key: Key,
    /// Becomes true once nothing is held: the Enter that pressed the button must not be taken.
    armed: bool,
    since: Instant,
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Overlay,
    Games,
    General,
}

/// One line on the Games page.
struct Program {
    path: String,
    game: bool,
}

/// What the update row says. The network is only used after a press of its button.
enum Update {
    Idle,
    Checking(Receiver<Result<Option<Version>, String>>),
    Newest,
    Available(Version),
    /// The installer is being downloaded, or has started already and will close this window.
    Installing(Receiver<Result<update::Done, String>>, Instant),
    Failed(String),
}

struct Window {
    tab: Tab,
    update: Update,
    programs: Vec<Program>,
    programs_at: Option<Instant>,
    cfg: Config,
    path: PathBuf,
    stamp: Option<SystemTime>,
    welcome: bool,
    picking: Option<Picking>,
    note: Option<(Key, String)>,
}

fn set_fonts(ctx: &Context) {
    let mut f = FontDefinitions::empty();
    for (name, family, data) in [
        ("regular", FontFamily::Proportional, &include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf")[..]),
        ("bold", FontFamily::Name("bold".into()), &include_bytes!("../../../assets/fonts/NotoSans-SemiBold.ttf")[..]),
    ] {
        f.font_data.insert(name.into(), FontData::from_static(data).into());
        f.families.insert(family, vec![name.into()]);
    }
    f.families.insert(FontFamily::Monospace, vec!["regular".into()]);
    ctx.set_fonts(f);
}

impl Window {
    fn new(cc: &eframe::CreationContext) -> Self {
        set_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_theme(Theme::Dark);
        cc.egui_ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
        cc.egui_ctx.all_styles_mut(|s| {
            s.visuals.panel_fill = BG;
            s.visuals.selection.bg_fill = MINT;
            s.visuals.slider_trailing_fill = true;
            for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] {
                w.bg_fill = EDGE;
                w.fg_stroke.color = TEXT;
            }
            s.spacing.item_spacing = vec2(8.0, 6.0);
        });
        let page = std::env::args().nth(1);
        let tab = match page.as_deref() {
            Some("--games") => Tab::Games,
            Some("--general") => Tab::General,
            _ => Tab::Overlay,
        };
        let path = system::config_path();
        let cfg = Config::load(&path);
        let mut w = Self::with(cfg, path, tab);
        w.stamp = w.modified();
        w
    }
    fn with(cfg: Config, path: PathBuf, tab: Tab) -> Self {
        Self {
            tab,
            update: Update::Idle,
            programs: Vec::new(),
            programs_at: None,
            welcome: !cfg.welcomed,
            cfg,
            path,
            stamp: None,
            picking: None,
            note: None,
        }
    }
    fn modified(&self) -> Option<SystemTime> {
        std::fs::metadata(&self.path).and_then(|m| m.modified()).ok()
    }
    fn save(&mut self) {
        if self.cfg.save(&self.path).is_ok() {
            self.stamp = self.modified();
            system::tell_reload();
        }
    }

    fn pick_key(&mut self, ctx: &Context) {
        let Some(p) = &mut self.picking else { return };
        ctx.request_repaint_after(Duration::from_millis(15));
        let key = p.key;
        let focused = ctx.input(|i| i.focused);
        if !focused || p.since.elapsed() > Duration::from_secs(15) {
            return self.stop_picking();
        }
        match system::pressed() {
            system::Pressed::Nothing => p.armed = true,
            _ if !p.armed => {}
            system::Pressed::Cancel => self.stop_picking(),
            system::Pressed::Unknown => self.note = Some((key, "This key can't be used, try another one".into())),
            system::Pressed::Key(h) => {
                let taken = Key::ALL.into_iter().find(|&k| k != key && *k.of(&mut self.cfg.hotkeys) == h);
                let problem = if h.steals_typing() {
                    Some(format!("{h} is needed for typing. Add Ctrl or Alt"))
                } else if let Some(k) = taken {
                    Some(format!("{h} is already used for “{}”", k.title()))
                } else if !system::is_free(h) {
                    Some(format!("{h} is taken by another program, try another one"))
                } else {
                    None
                };
                p.armed = false;
                p.since = Instant::now();
                system::pause_keys(true); // the overlay takes its keys back after a while
                self.note = problem.map(|t| (key, t));
                if self.note.is_none() {
                    *key.of(&mut self.cfg.hotkeys) = h;
                    self.stop_picking();
                    self.save();
                }
            }
        }
    }
    fn stop_picking(&mut self) {
        self.picking = None;
        system::pause_keys(false);
    }
    fn key_row(&mut self, ui: &mut Ui, key: Key) {
        let picking = self.picking.as_ref().is_some_and(|p| p.key == key);
        let current = *key.of(&mut self.cfg.hotkeys);
        let (mut start, mut stop, mut clear) = (false, false, false);
        row(ui, 38.0, key.title(), |ui| {
            if picking {
                stop = button(ui, vec2(92.0, 30.0), "Cancel", false).clicked();
                keycap(ui, "Press a key", true);
            } else {
                start = button(ui, vec2(92.0, 30.0), "Change", false).clicked();
                if key != Key::Toggle && current.is_set() {
                    clear = button(ui, vec2(30.0, 30.0), "×", false).on_hover_text("Remove the key").clicked();
                }
                keycap(ui, &if current.is_set() { current.to_string().replace('+', " + ") } else { "none".into() }, false);
            }
        });
        if let Some((k, text)) = &self.note {
            if *k == key {
                ui.label(RichText::new(text).font(font(13.0)).color(WARN));
            }
        }
        if start {
            self.note = None;
            self.picking = Some(Picking { key, armed: false, since: Instant::now() });
            system::pause_keys(true);
        }
        if stop {
            self.stop_picking();
        }
        if clear {
            *key.of(&mut self.cfg.hotkeys) = Hotkey::default();
            self.save();
        }
    }

    fn view_choice(&mut self, ui: &mut Ui) {
        title(ui, "View");
        if let Some(v) = choice(ui, &View::ALL, self.cfg.view, View::title) {
            self.cfg.view = v;
            self.save();
        }
    }
    fn place_choice(&mut self, ui: &mut Ui) {
        title(ui, "Position");
        if let Some(p) = choice(ui, &Place::ALL, self.cfg.place, Place::title) {
            self.cfg.place = p;
            self.save();
        }
    }

    /// What the chosen view shows. Only that view: the overlay on the screen changes along with it.
    fn readings(&mut self, ui: &mut Ui) -> bool {
        type Field = fn(&mut Metrics) -> &mut bool;
        let hardware: [(&str, Field); 7] = [
            ("Temperature", |m| &mut m.temp),
            ("Load", |m| &mut m.load),
            ("Power", |m| &mut m.power),
            ("Busiest CPU core", |m| &mut m.core),
            ("GPU clock", |m| &mut m.clock),
            ("Video memory", |m| &mut m.vram),
            ("System memory", |m| &mut m.ram),
        ];
        let frames: [(&str, Field); 6] = [
            ("FPS", |m| &mut m.fps),
            ("0.1% low", |m| &mut m.low01),
            ("1% low", |m| &mut m.low1),
            ("Frame time", |m| &mut m.frame_time),
            ("Frame time graph", |m| &mut m.graph),
            ("Time of day", |m| &mut m.time),
        ];
        let view = self.cfg.view;
        let default = *Config::default().metrics_mut(view);
        let mut changed = false;
        Frame::new().fill(PANEL).corner_radius(10).inner_margin(Margin { left: 14, right: 14, top: 8, bottom: 6 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                ui.label(RichText::new(format!("{} shows", view.title())).font(font(13.0)).color(MUTED));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if text_button(ui, "Reset", *self.cfg.metrics() != default) {
                        *self.cfg.metrics_mut(view) = default;
                        changed = true;
                    }
                });
            });
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns(2, |ui| {
                for (ui, rows) in ui.iter_mut().zip([&hardware[..], &frames[..]]) {
                    for (name, field) in rows {
                        changed |= check_row(ui, name, field(self.cfg.metrics_mut(view)));
                    }
                }
            });
        });
        changed
    }

    fn all_settings(&mut self, ui: &mut Ui) {
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Overlay").font(bold(20.0)).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed |= switch(ui, &mut self.cfg.visible, "Show overlay");
                let k = self.cfg.hotkeys.toggle;
                if k.is_set() {
                    keycap(ui, &k.to_string().replace('+', " + "), false);
                }
            });
        });
        ui.add_space(4.0);
        if let Some(t) = tabs(ui, &[(Tab::Overlay, "Look"), (Tab::Games, "Games"), (Tab::General, "Hotkeys, startup, updates")], self.tab) {
            self.tab = t;
            self.programs_at = None;
        }
        ui.add_space(12.0);
        changed |= match self.tab {
            Tab::Overlay => self.look_page(ui),
            Tab::Games => self.games_page(ui),
            Tab::General => self.general_page(ui),
        };
        if changed {
            self.save();
        }
    }
    fn look_page(&mut self, ui: &mut Ui) -> bool {
        self.view_choice(ui);
        ui.add_space(2.0);
        let mut changed = self.readings(ui);
        ui.add_space(12.0);
        self.place_choice(ui);
        ui.add_space(12.0);
        title(ui, "Size and background");
        changed |= slider(ui, &mut self.cfg.font_px, 10..=24, 1.0, "Font size", " px");
        changed |= slider(ui, &mut self.cfg.opacity, 0..=100, 5.0, "Background opacity", "%");
        changed
    }
    fn general_page(&mut self, ui: &mut Ui) -> bool {
        title(ui, "Hotkeys");
        for k in Key::ALL {
            self.key_row(ui, k);
        }
        ui.add_space(14.0);
        title(ui, "Behaviour");
        let desktop = switch_row(ui, "Show on the desktop too, not only in games", &mut self.cfg.on_desktop);
        let start = switch_row(ui, system::AUTOSTART, &mut self.cfg.autostart);
        ui.add_space(14.0);
        title(ui, "Updates");
        let auto = switch_row(ui, "Install updates automatically, while no game is open", &mut self.cfg.auto_update);
        self.update_row(ui);
        desktop || start || auto
    }
    fn update_row(&mut self, ui: &mut Ui) {
        self.update.advance();
        let current = Version::current();
        let (text, action) = match &self.update {
            Update::Idle | Update::Failed(_) => (format!("Version {current}"), Some("Check for updates".to_string())),
            Update::Checking(_) => (format!("Version {current}. Checking…"), None),
            Update::Newest => (format!("Version {current} is the newest one"), Some("Check for updates".to_string())),
            Update::Available(v) => (format!("Version {current}"), Some(format!("Update to {v}"))),
            Update::Installing(..) => ("Updating… Minitoring will be back in a moment".to_string(), None),
        };
        let ready = matches!(self.update, Update::Available(_));
        let pressed = row(ui, 38.0, &text, |ui| action.is_some_and(|a| button(ui, vec2(160.0, 30.0), &a, ready).clicked()));
        if let Update::Failed(e) = &self.update {
            ui.label(RichText::new(e).font(font(13.0)).color(WARN));
        }
        if pressed {
            self.update = if ready { Update::install() } else { Update::check() };
        }
    }
    /// Open programs and the ones the person has already decided about.
    fn refresh_programs(&mut self) {
        let mut all = system::programs(&self.cfg.apps);
        for r in &self.cfg.apps {
            if !all.iter().any(|p| games::same_path(&p.0, &r.path)) {
                all.push((r.path.clone(), if r.game { Kind::Game } else { Kind::App }));
            }
        }
        self.programs = all.into_iter().map(|(path, kind)| Program { game: kind == Kind::Game, path }).collect();
        self.programs.sort_by_key(|p| !p.game);
        self.programs_at = Some(Instant::now());
    }
    fn games_page(&mut self, ui: &mut Ui) -> bool {
        if self.programs_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.refresh_programs();
        }
        ui.label(RichText::new(system::ABOUT_GAMES).font(font(14.0)).color(MUTED));
        ui.add_space(10.0);
        let mut changed = false;
        if self.programs.is_empty() {
            ui.label(RichText::new("No programs are open.").font(font(14.0)).color(TEXT));
        }
        for p in &mut self.programs {
            let name = games::file_name(&p.path).to_string();
            let folder = p.path.strip_suffix(&name).unwrap_or("").trim_end_matches(['\\', '/']).to_string();
            let flipped = ui
                .allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), |ui| {
                    let flipped = switch(ui, &mut p.game, &format!("{name} is a game"));
                    ui.add_space(8.0);
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(4.0);
                        ui.add(Label::new(RichText::new(&name).font(font(14.0)).color(TEXT)).truncate());
                        ui.add(Label::new(RichText::new(&folder).font(font(12.0)).color(MUTED)).truncate());
                    });
                    flipped
                })
                .inner;
            if flipped {
                games::set_rule(&mut self.cfg.apps, &p.path, p.game);
                changed = true;
            }
        }
        changed
    }

    fn first_run(&mut self, ui: &mut Ui) {
        ui.label(RichText::new("Minitoring is ready").font(bold(20.0)).color(TEXT));
        ui.label(
            RichText::new(
                "The overlay appears when you open a game. Choose how it looks. To change this later, click the icon next to the clock.",
            )
            .font(font(14.0))
            .color(MUTED),
        );
        ui.add_space(12.0);
        self.view_choice(ui);
        ui.add_space(10.0);
        self.place_choice(ui);
        ui.add_space(12.0);
        title(ui, "Hotkey");
        self.key_row(ui, Key::Toggle);
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 8.0) / 2.0;
            let done = button(ui, vec2(w, 40.0), "Done", true).clicked();
            let more = button(ui, vec2(w, 40.0), "All settings", false).clicked();
            if done || more {
                self.welcome = false;
                self.cfg.welcomed = true;
                self.save();
                ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(WIDTH, full_height())));
            }
            if done {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
        });
    }
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // the overlay writes the same file when its hotkeys or tray menu are used
        ctx.request_repaint_after(Duration::from_millis(500));
        if self.picking.is_none() && self.modified() != self.stamp {
            self.stamp = self.modified();
            self.cfg = Config::load(&self.path);
        }
        self.pick_key(&ctx);
        CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                Frame::new().inner_margin(Margin::symmetric(24, 18)).show(ui, |ui| {
                    if self.welcome {
                        self.first_run(ui)
                    } else {
                        self.all_settings(ui)
                    }
                });
            });
        });
    }
    fn persist_egui_memory(&self) -> bool {
        false
    }
    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        if self.picking.is_some() {
            system::pause_keys(false);
        }
        if self.welcome {
            self.cfg.welcomed = true;
            self.save();
        }
    }
}

const WIDTH: f32 = 520.0;
fn full_height() -> f32 {
    (system::work_height() - 60.0).min(700.0)
}

fn main() -> eframe::Result {
    system::harden();
    if std::env::args().nth(1).as_deref() == Some(minitoring_core::update::ARG) {
        std::process::exit(update::install_newest(false).is_err() as i32);
    }
    // with settings of its own (see CONTRIBUTING.md) it is a test copy that may run beside the real one
    let updated = std::env::args().any(|a| a == update::RESTARTED); // the window of the old version may still be closing
    if system::test_dir().is_none() && !updated && system::focus_existing() {
        return Ok(());
    }
    let welcome = !Config::load(&system::config_path()).welcomed;
    let size = vec2(WIDTH, if welcome { 410.0 } else { full_height() });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/minitoring-64.png")).unwrap_or_default();
    let viewport = ViewportBuilder::default()
        .with_icon(icon)
        .with_title(ipc::SETTINGS_TITLE)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false);
    let options = eframe::NativeOptions { viewport, centered: true, persist_window: false, ..Default::default() };
    eframe::run_native("minitoring-settings", options, Box::new(|cc| Ok(Box::new(Window::new(cc)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The look page without a window: clicks go straight to the interface.
    struct Page {
        ctx: Context,
        w: Window,
        dir: PathBuf,
    }
    impl Page {
        fn new(name: &str, cfg: Config) -> Self {
            let dir = std::env::temp_dir().join(format!("minitoring-page-{name}-{}", std::process::id()));
            let ctx = Context::default();
            set_fonts(&ctx);
            let mut p = Self { ctx, w: Window::with(cfg, dir.join("config.toml"), Tab::Overlay), dir };
            p.frame(vec![]);
            p.frame(vec![]);
            p
        }
        /// Draws one frame and returns every text on it with its place.
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
            let input = RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, 700.0))), events, ..Default::default() };
            let w = &mut self.w;
            let mut out = self.ctx.run_ui(input, |ui| {
                CentralPanel::default().show(ui, |ui| w.all_settings(ui));
            });
            out.textures_delta.clear(); // nothing is drawn for real
            let mut texts = Vec::new();
            for s in std::mem::take(&mut out.shapes) {
                if let Shape::Text(t) = s.shape {
                    texts.push((t.galley.text().to_string(), t.visual_bounding_rect()));
                }
            }
            texts
        }
        fn click(&mut self, text: &str) {
            let at = self.frame(vec![]).into_iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} on the page")).1.center();
            self.click_at(at);
        }
        fn click_at(&mut self, at: Pos2) {
            let button = |pressed| Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
            self.frame(vec![Event::PointerMoved(at)]);
            self.frame(vec![button(true)]);
            self.frame(vec![button(false)]);
        }
        fn has(&mut self, text: &str) -> bool {
            self.frame(vec![]).iter().any(|t| t.0 == text)
        }
    }
    impl Drop for Page {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    #[test]
    fn readings_belong_to_the_chosen_view() {
        let mut p = Page::new("views", Config::default());
        assert!(p.has("Minimal shows") && !p.has("Graph shows"));
        p.click("Power");
        assert!(p.w.cfg.views.minimal.power, "ticked for the chosen view");
        p.click("Graph");
        assert_eq!(p.w.cfg.view, View::Graph);
        assert!(p.has("Graph shows") && !p.has("Minimal shows"));
        p.click("Frame time graph");
        assert!(!p.w.cfg.views.graph.graph);
        assert_eq!(p.w.cfg.views.detailed, Views::default().detailed, "other views are left alone");
        assert_eq!(Config::load(&p.w.path), p.w.cfg, "saved at once");
    }
    #[test]
    fn reset_brings_back_only_this_view() {
        let mut cfg = Config::default();
        cfg.views.minimal.low1 = true;
        cfg.views.minimal.temp = false;
        cfg.views.graph.fps = false;
        let mut p = Page::new("reset", cfg);
        p.click("Reset");
        assert_eq!(p.w.cfg.views.minimal, Views::default().minimal);
        assert!(!p.w.cfg.views.graph.fps, "the graph view keeps its own changes");
        p.click("Reset"); // nothing left to do, nothing breaks
        assert_eq!(p.w.cfg.views.minimal, Views::default().minimal);
    }
    #[test]
    fn update_row_follows_the_work() {
        let mut p = Page::new("update", Config::default());
        p.w.tab = Tab::General;
        let version = format!("Version {}", Version::current());
        assert!(p.has(&version) && p.has("Check for updates"), "no network before the button is pressed");
        let (tx, rx) = channel();
        p.w.update = Update::Checking(rx);
        assert!(p.has(&format!("{version}. Checking…")) && !p.has("Check for updates"));
        tx.send(Ok(Version::parse("9.0.0"))).unwrap();
        assert!(p.has("Update to 9.0.0"));
        let (tx, rx) = channel();
        p.w.update = Update::Installing(rx, Instant::now());
        assert!(p.has("Updating… Minitoring will be back in a moment"));
        tx.send(Err("No luck".into())).unwrap();
        assert!(p.has("No luck") && p.has("Check for updates"));
        let (tx, rx) = channel();
        p.w.update = Update::Checking(rx);
        tx.send(Ok(None)).unwrap();
        assert!(p.has(&format!("{version} is the newest one")));
    }
    #[test]
    fn automatic_updates_can_be_switched_off() {
        let mut p = Page::new("auto", Config::default());
        p.w.tab = Tab::General;
        assert!(p.w.cfg.auto_update);
        let text = "Install updates automatically, while no game is open";
        let at = p.frame(vec![]).into_iter().find(|t| t.0 == text).unwrap().1;
        assert!(at.right() < WIDTH - 24.0 - 44.0, "room for the switch: {at:?}");
        p.click_at(pos2(WIDTH - 40.0, at.center().y));
        assert!(!p.w.cfg.auto_update && !Config::load(&p.w.path).auto_update);
    }
}
