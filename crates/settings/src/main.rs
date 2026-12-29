#![windows_subsystem = "windows"]
//! The settings window. It is a separate program, so its memory is gone once it is closed.
mod preview;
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
    status::{self, Status, Why},
    update::Version,
    words::{fill, Language, Words},
};
use preview::Preview;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        mpsc::{channel, Receiver, TryRecvError},
        Arc,
    },
    time::{Duration, Instant, SystemTime},
};
use widgets::*;

const ISSUES: &str = "https://github.com/Perchusha/minitoring/issues";

#[derive(Clone, Copy, PartialEq)]
enum Key {
    Toggle,
    NextView,
    NextPlace,
}
impl Key {
    const ALL: [Key; 3] = [Key::Toggle, Key::NextView, Key::NextPlace];
    fn title(self, w: &Words) -> &'static str {
        [w.key_toggle, w.key_view, w.key_place][self as usize]
    }
    fn of(self, h: &mut Hotkeys) -> &mut Hotkey {
        match self {
            Key::Toggle => &mut h.toggle,
            Key::NextView => &mut h.next_view,
            Key::NextPlace => &mut h.next_place,
        }
    }
}
/// A key the way it is written on a keycap: "Shift + F6".
fn key_text(h: Hotkey) -> String {
    h.to_string().replace('+', " + ")
}
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |first| first.to_uppercase().chain(c).collect())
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
    fn advance(&mut self, w: &Words) {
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
                Err(TryRecvError::Disconnected) if since.elapsed() > Duration::from_secs(180) => Self::Failed(w.update_stuck.into()),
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

/// What a program calls itself, and its picture as width, height and RGBA.
#[derive(Default)]
pub struct Described {
    pub name: Option<String>,
    pub icon: Option<(usize, usize, Vec<u8>)>,
}
/// The same, looked up once and ready to be drawn.
struct Known {
    name: Option<String>,
    icon: Option<TextureHandle>,
}

/// The parts of the list on the Games page.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Games,
    Other,
    Closed,
}
/// One line on the Games page.
struct Program {
    path: String,
    /// What the program calls itself, or the name of its file.
    name: String,
    /// The second line: the file, if the name is not it, and the folder.
    detail: String,
    icon: Option<TextureHandle>,
    game: bool,
    /// The person has decided about it themselves.
    own: bool,
    /// The overlay has seen it behave like a game.
    learned: bool,
    open: bool,
    /// Where it was put when the page was opened. It stays there for as long as the page is open, so that
    /// a line doesn't run away from under the pointer when its switch is flipped.
    part: Part,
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
    /// The texts in the chosen language.
    w: &'static Words,
    update: Update,
    programs: Vec<Program>,
    programs_at: Option<Instant>,
    known: HashMap<String, Known>,
    /// The longer explanation on the Games page is open.
    about_games: bool,
    cfg: Config,
    path: PathBuf,
    stamp: Option<SystemTime>,
    /// What the overlay has found missing on this computer.
    status: Status,
    status_stamp: Option<SystemTime>,
    preview: Preview,
    /// The icon, for the title bar. Made when the bar is first drawn.
    logo: Option<TextureHandle>,
    welcome: bool,
    picking: Option<Picking>,
    note: Option<(Key, String)>,
    /// How much room is left under the page that is open. Below zero the page has to be scrolled.
    #[cfg(test)]
    spare: f32,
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

/// The texts for these settings. The tests always read English.
fn words(cfg: &Config) -> &'static Words {
    let system = system::language();
    cfg.language.words(if cfg!(test) { "en" } else { &system })
}

type Field = fn(&mut Metrics) -> &mut bool;
/// Readings that belong together, under one name.
struct Group {
    name: &'static str,
    color: Color32,
    /// Why none of them can be shown on this computer.
    why: Option<String>,
    rows: Vec<Reading>,
}
struct Reading {
    name: &'static str,
    field: Field,
    why: Option<String>,
}
fn reading(name: &'static str, field: Field, why: Option<String>) -> Reading {
    Reading { name, field, why }
}

impl Window {
    fn new(cc: &eframe::CreationContext) -> Self {
        set_fonts(&cc.egui_ctx);
        cc.egui_ctx.set_theme(Theme::Dark);
        cc.egui_ctx.send_viewport_cmd(ViewportCommand::SetTheme(SystemTheme::Dark));
        cc.egui_ctx.all_styles_mut(|s| {
            s.visuals.panel_fill = BG;
            s.visuals.selection.bg_fill = MINT;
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
            w: words(&cfg),
            update: Update::Idle,
            programs: Vec::new(),
            programs_at: None,
            known: HashMap::new(),
            about_games: false,
            welcome: !cfg.welcomed,
            cfg,
            path,
            stamp: None,
            status: Status::default(),
            status_stamp: None,
            preview: Preview::default(),
            logo: None,
            picking: None,
            note: None,
            #[cfg(test)]
            spare: 0.0,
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
    /// Reads again what the overlay or the person has changed on the disk.
    fn follow_files(&mut self) {
        // the overlay writes the settings too, when its hotkeys or the menu of its icon are used
        if self.picking.is_none() && self.modified() != self.stamp {
            self.stamp = self.modified();
            self.cfg = Config::load(&self.path);
            self.w = words(&self.cfg);
        }
        let file = self.path.with_file_name(status::FILE);
        let seen = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
        if seen != self.status_stamp {
            self.status_stamp = seen;
            self.status = file.parent().map(Status::load).unwrap_or_default();
        }
    }
    fn open_tab(&mut self, tab: Tab) {
        self.tab = tab;
        // the list of programs is put in order anew
        self.programs.clear();
        self.programs_at = None;
    }

    fn pick_key(&mut self, ctx: &Context) {
        let w = self.w;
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
            system::Pressed::Unknown => self.note = Some((key, w.key_unusable.into())),
            system::Pressed::Key(h) => {
                let taken = Key::ALL.into_iter().find(|&k| k != key && *k.of(&mut self.cfg.hotkeys) == h);
                let problem = if h.steals_typing() {
                    Some(fill(w.key_typing, &[&h]))
                } else if let Some(k) = taken {
                    Some(fill(w.key_used, &[&h, &k.title(w)]))
                } else if !system::is_free(h) {
                    Some(fill(w.key_taken, &[&h]))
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
    /// The key itself is the button: a click on it waits for the new one.
    fn key_row(&mut self, ui: &mut Ui, key: Key) {
        let w = self.w;
        let picking = self.picking.as_ref().is_some_and(|p| p.key == key);
        let current = *key.of(&mut self.cfg.hotkeys);
        let (mut pressed, mut clear) = (false, false);
        row(ui, 38.0, key.title(w), |ui| {
            if picking {
                pressed = key_button(ui, "…", true, w.key_press).clicked();
                muted(ui, w.key_press, 13.0);
            } else {
                let text = if current.is_set() { key_text(current) } else { w.key_none.into() };
                pressed = key_button(ui, &text, false, w.key_change).on_hover_text(w.key_change).clicked();
                if key != Key::Toggle && current.is_set() {
                    clear = text_button(ui, w.remove, true);
                }
            }
        });
        if let Some((k, text)) = &self.note {
            if *k == key {
                ui.label(RichText::new(text).font(font(13.0)).color(WARN));
            }
        }
        if pressed && picking {
            self.stop_picking();
        } else if pressed {
            if self.picking.is_some() {
                self.stop_picking();
            }
            self.note = None;
            self.picking = Some(Picking { key, armed: false, since: Instant::now() });
            system::pause_keys(true);
        }
        if clear {
            *key.of(&mut self.cfg.hotkeys) = Hotkey::default();
            self.save();
        }
    }

    /// The overlay itself, on a made-up screen. A click on a third of it moves the overlay there.
    fn preview_strip(&mut self, ui: &mut Ui, height: f32) -> bool {
        match self.preview.show(ui, &self.cfg, self.w, height) {
            Some(place) if place != self.cfg.place => {
                self.cfg.place = place;
                true
            }
            _ => false,
        }
    }
    fn view_choice(&mut self, ui: &mut Ui) {
        let w = self.w;
        let key = self.cfg.hotkeys.next_view;
        title_with(ui, w.view, |ui| key.is_set().then(|| key_hint(ui, &key_text(key), w.key_view)));
        if let Some(v) = choice(ui, &View::ALL, self.cfg.view, |v| w.view(v)) {
            self.cfg.view = v;
            self.save();
        }
    }
    fn place_choice(&mut self, ui: &mut Ui) {
        let w = self.w;
        let key = self.cfg.hotkeys.next_place;
        title_with(ui, w.position, |ui| key.is_set().then(|| key_hint(ui, &key_text(key), w.key_place)));
        if let Some(p) = choice(ui, &Place::ALL, self.cfg.place, |p| w.place(p)) {
            self.cfg.place = p;
            self.save();
        }
    }
    /// What the person can't know without a game: in the center everything is one line, and a line can
    /// be wider than the screen. Laid out for the width at hand.
    fn place_note(&self, ui: &Ui) -> Option<Arc<Galley>> {
        let w = self.w;
        let (wide, screen) = (self.preview.width_px(), system::screen_width());
        let (text, colour) = if screen > 0 && wide > screen {
            (fill(w.too_wide, &[&wide, &screen]), WARN)
        } else if self.cfg.place == Place::Center && self.cfg.view != View::Minimal {
            (w.center_note.to_string(), MUTED)
        } else {
            return None;
        };
        Some(ui.painter().layout(text, font(13.0), colour, ui.available_width()))
    }
    /// The strip with the note about the place under it. The two are `height` tall together, with a note
    /// and without one: the strip makes room for it. So nothing under them moves when the note comes or
    /// goes, and a page that fits into the window keeps fitting.
    fn preview_and_note(&mut self, ui: &mut Ui, height: f32) -> bool {
        let note = self.place_note(ui);
        let gap = ui.spacing().item_spacing.y;
        let moved = self.preview_strip(ui, height - note.as_ref().map_or(0.0, |n| n.size().y + gap));
        if let Some(n) = note {
            ui.label(n);
        }
        moved
    }

    /// The readings in the groups the overlay shows them in, each with the reason if this computer can't tell it.
    fn groups(&self) -> [Vec<Group>; 2] {
        let (w, s) = (self.w, &self.status);
        let why = |y: Why| match y {
            Why::Driver => w.needs_driver,
            Why::Rights => system::rights(w),
            Why::Hardware => w.not_reported,
        };
        // the processor and the graphics card share these lines, so the reason names the one it is about
        let both = |cpu: Option<Why>, gpu: Option<Why>| {
            let lines: Vec<String> =
                [("CPU", cpu), ("GPU", gpu)].into_iter().filter_map(|(name, y)| Some(format!("{name}: {}", why(y?)))).collect();
            (!lines.is_empty()).then(|| lines.join("\n"))
        };
        let alone = |y: Option<Why>| y.map(|y| capital(why(y)));
        let group = |name, color, why, rows| Group { name, color, why, rows };
        [
            vec![
                group(
                    w.cpu_and_gpu,
                    MUTED,
                    None,
                    vec![
                        reading(w.temperature, |m| &mut m.temp, both(s.cpu_temp, s.gpu)),
                        reading(w.load, |m| &mut m.load, both(None, s.gpu)),
                        reading(w.power, |m| &mut m.power, both(s.cpu_power, s.gpu.or(s.gpu_power))),
                    ],
                ),
                group("CPU", CPU, None, vec![reading(w.busiest_core, |m| &mut m.core, None)]),
                group(
                    "GPU",
                    GPU,
                    alone(s.gpu),
                    vec![reading(w.clock, |m| &mut m.clock, None), reading(w.video_memory, |m| &mut m.vram, None)],
                ),
            ],
            vec![
                group(
                    w.frames,
                    MINT,
                    alone(s.frames),
                    vec![
                        reading("FPS", |m| &mut m.fps, None),
                        reading(w.low01, |m| &mut m.low01, None),
                        reading(w.low1, |m| &mut m.low1, None),
                        reading(w.frame_time, |m| &mut m.frame_time, None),
                        reading(w.frame_graph, |m| &mut m.graph, None),
                    ],
                ),
                group(w.system, MUTED, None, vec![reading(w.memory, |m| &mut m.ram, None), reading(w.time_of_day, |m| &mut m.time, None)]),
            ],
        ]
    }
    /// What the chosen view shows. Only that view: the overlay on the screen changes along with it.
    fn readings(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let view = self.cfg.view;
        let default = *Config::default().metrics_mut(view);
        let columns = self.groups();
        let mut changed = false;
        card().inner_margin(Margin { left: 14, right: 14, top: 6, bottom: 8 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.horizontal(|ui| {
                ui.set_min_height(32.0);
                muted(ui, &fill(w.shows, &[&w.view(view)]), 13.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if text_button(ui, w.reset, *self.cfg.metrics() != default) {
                        *self.cfg.metrics_mut(view) = default;
                        changed = true;
                    }
                });
            });
            ui.spacing_mut().item_spacing.x = 28.0;
            ui.columns(2, |ui| {
                for (ui, groups) in ui.iter_mut().zip(columns) {
                    for g in groups {
                        let m = self.cfg.metrics_mut(view);
                        group(ui, g.name, g.color);
                        // a reason is only said about what is ticked: that is where the dash will be
                        if let Some(why) = g.why.filter(|_| g.rows.iter().any(|r| *(r.field)(m))) {
                            warning(ui, &why);
                            ui.add_space(4.0);
                        }
                        for r in g.rows {
                            let on = (r.field)(m);
                            changed |= check_row(ui, r.name, r.why.as_deref().filter(|_| *on), on);
                        }
                    }
                }
            });
        });
        changed
    }
    fn size_and_background(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let d = Config::default();
        let differs = (self.cfg.font_px, self.cfg.opacity) != (d.font_px, d.opacity);
        let mut changed = title_with(ui, w.size_and_background, |ui| text_button(ui, w.reset, differs));
        if changed {
            (self.cfg.font_px, self.cfg.opacity) = (d.font_px, d.opacity);
        }
        changed |= slider(ui, &mut self.cfg.font_px, 10..=24, 1, d.font_px, w.font_size, " px");
        changed |= slider(ui, &mut self.cfg.opacity, 0..=100, 5, d.opacity, w.opacity, "%");
        changed
    }
    /// How often the overlay reads its numbers.
    fn refresh_row(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let size = vec2(ui.available_width(), 48.0);
        let picked = ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
            let picked = segments(ui, vec2(232.0, 36.0), &Config::REFRESH, self.cfg.refresh_ms, |ms| w.every(ms));
            ui.add_space(8.0);
            two_lines(ui, w.refresh, w.refresh_note);
            picked
        });
        picked.inner.map(|ms| self.cfg.refresh_ms = ms).is_some()
    }

    /// Whether the overlay is on, and where it shows. The last words lead to the place where that is chosen.
    fn status_line(&mut self, ui: &mut Ui) {
        let w = self.w;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if !self.cfg.visible {
                let key = self.cfg.hotkeys.toggle;
                return muted(ui, &if key.is_set() { fill(w.hidden_key, &[&key_text(key)]) } else { w.hidden.into() }, 13.0);
            }
            let (text, link) = if self.cfg.on_desktop { (w.on_shown, w.everywhere) } else { (w.on_appears, w.only_in_games) };
            muted(ui, text, 13.0);
            if widgets::link(ui, link, 13.0) {
                self.open_tab(Tab::Games);
            }
        });
    }
    fn header(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.label(RichText::new(w.overlay).font(bold(18.0)).color(TEXT));
                self.status_line(ui);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                changed |= switch(ui, &mut self.cfg.visible, w.show_overlay);
                let key = self.cfg.hotkeys.toggle;
                if key.is_set() {
                    keycap(ui, &key_text(key));
                }
            });
        });
        changed
    }
    /// The top stays where it is; only the page under it scrolls.
    fn all_settings(&mut self, ui: &mut Ui) {
        let w = self.w;
        let mut changed = false;
        Frame::new().inner_margin(Margin { left: SIDE, right: SIDE, top: 12, bottom: 0 }).show(ui, |ui| {
            changed |= self.header(ui);
            ui.add_space(2.0);
            if let Some(t) = tabs(ui, &[(Tab::Overlay, w.tab_look), (Tab::Games, w.tab_games), (Tab::General, w.tab_general)], self.tab) {
                self.open_tab(t);
            }
            if self.tab == Tab::Overlay {
                ui.add_space(8.0);
                changed |= self.preview_and_note(ui, 140.0);
            }
        });
        // every page remembers for itself how far it was scrolled
        let _page = ScrollArea::vertical().id_salt(self.tab as u8).auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin { left: SIDE, right: SIDE, top: 8, bottom: 10 }).show(ui, |ui| {
                changed |= match self.tab {
                    Tab::Overlay => self.look_page(ui),
                    Tab::Games => self.games_page(ui),
                    Tab::General => self.general_page(ui),
                };
            });
        });
        #[cfg(test)]
        {
            self.spare = _page.inner_rect.height() - _page.content_size.y;
        }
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
        changed |= self.size_and_background(ui);
        changed
    }
    fn general_page(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let usual = Hotkeys::default();
        let mut changed = title_with(ui, w.hotkeys, |ui| text_button(ui, w.reset, self.cfg.hotkeys != usual && self.picking.is_none()));
        if changed {
            (self.cfg.hotkeys, self.note) = (usual, None);
        }
        for k in Key::ALL {
            self.key_row(ui, k);
        }
        ui.add_space(14.0);
        title(ui, w.program);
        changed |= switch_row(ui, system::autostart(w), w.start_note, &mut self.cfg.autostart);
        let language =
            row(ui, 42.0, w.language, |ui| segments(ui, vec2(252.0, 36.0), &Language::ALL, self.cfg.language, |l| w.language_name(l)));
        if let Some(l) = language {
            self.cfg.language = l;
            self.w = words(&self.cfg);
            changed = true;
        }
        changed |= self.refresh_row(ui);
        ui.add_space(14.0);
        title(ui, w.updates);
        changed |= switch_row(ui, w.auto_update, w.auto_update_note, &mut self.cfg.auto_update);
        self.update_row(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 18.0;
            if text_button(ui, w.whats_new, true) {
                system::open(update::RELEASES);
            }
            if text_button(ui, system::folder(w), true) {
                system::open(&system::data_dir().to_string_lossy());
            }
        });
        changed
    }
    fn update_row(&mut self, ui: &mut Ui) {
        let w = self.w;
        let current = Version::current();
        let (text, action) = match &self.update {
            Update::Idle | Update::Failed(_) => (fill(w.version, &[&current]), Some(w.check.to_string())),
            Update::Checking(_) => (fill(w.checking, &[&current]), None),
            Update::Newest => (fill(w.newest, &[&current]), Some(w.check.to_string())),
            Update::Available(v) => (fill(w.version, &[&current]), Some(fill(w.update_to, &[v]))),
            Update::Installing(..) => (w.updating.to_string(), None),
        };
        let ready = matches!(self.update, Update::Available(_));
        let pressed = row(ui, 38.0, &text, |ui| {
            action.is_some_and(|a| {
                let width = ui.painter().layout_no_wrap(a.clone(), bold(13.5), TEXT).size().x + 28.0;
                button(ui, vec2(width.max(150.0), 30.0), &a, ready).clicked()
            })
        });
        if let Update::Failed(e) = &self.update {
            ui.label(RichText::new(update::local(e, w)).font(font(13.0)).color(WARN));
        }
        if pressed {
            self.update = if ready { Update::install() } else { Update::check() };
        }
    }

    /// Open programs and the ones the person has already decided about.
    fn refresh_programs(&mut self, ctx: &Context) {
        let old = std::mem::take(&mut self.programs);
        let mut all: Vec<Program> = Vec::new();
        for (path, kind, title) in system::programs(&self.cfg.apps) {
            let own = games::has_rule(&self.cfg.apps, &path);
            let learned = !own && kind == Kind::Unknown && self.status.learned.iter().any(|l| games::same_path(l, &path));
            all.push(self.program(ctx, path, title, kind == Kind::Game || learned, own, learned, true));
        }
        for r in self.cfg.apps.clone() {
            if !all.iter().any(|p| games::same_path(&p.path, &r.path)) {
                all.push(self.program(ctx, r.path, None, r.game, true, false, false));
            }
        }
        for p in &mut all {
            let before = old.iter().find(|o| o.open && games::same_path(&o.path, &p.path)).map(|o| o.part);
            p.part = match (p.open, before) {
                (false, _) => Part::Closed,
                (true, Some(part)) => part,
                (true, None) if p.game => Part::Games,
                (true, None) => Part::Other,
            };
        }
        all.sort_by_key(|p| (p.part as u8, p.name.to_lowercase()));
        self.programs = all;
        self.programs_at = Some(Instant::now());
    }
    #[allow(clippy::too_many_arguments)]
    fn program(&mut self, ctx: &Context, path: String, title: Option<String>, game: bool, own: bool, learned: bool, open: bool) -> Program {
        // Only the file of a program that is running is opened: a path that merely stands in the settings
        // could have been written there by anything.
        if open && !self.known.contains_key(&path) {
            let d = system::describe(&path);
            let picture = |(w, h, rgba): (usize, usize, Vec<u8>)| ColorImage::from_rgba_unmultiplied([w, h], &rgba);
            let icon = d.icon.map(|i| ctx.load_texture(path.clone(), picture(i), TextureOptions::LINEAR));
            self.known.insert(path.clone(), Known { name: d.name, icon });
        }
        let known = self.known.get(&path);
        let file = games::file_name(&path).to_string();
        let folder = path.strip_suffix(&file).unwrap_or("").trim_end_matches(['\\', '/']).to_string();
        let name = known.and_then(|k| k.name.clone()).or(title).unwrap_or_else(|| file.clone());
        let detail = if name == file { folder } else { format!("{file} · {folder}") };
        Program { name, detail, icon: known.and_then(|k| k.icon.clone()), path, game, own, learned, open, part: Part::Other }
    }
    fn games_page(&mut self, ui: &mut Ui) -> bool {
        let w = self.w;
        let mut changed = false;
        title(ui, w.where_title);
        if let Some(everywhere) = choice(ui, &[false, true], self.cfg.on_desktop, |all| if all { w.everywhere_too } else { w.only_games }) {
            self.cfg.on_desktop = everywhere;
            changed = true;
        }
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            muted(ui, w.about_games, 14.0);
            if link(ui, w.how_it_works, 14.0) {
                self.about_games = !self.about_games;
            }
        });
        if self.about_games {
            muted(ui, system::about_games(w), 13.0);
        }
        if self.programs_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.refresh_programs(ui.ctx());
        }
        if self.programs.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new(w.no_programs).font(font(14.0)).color(TEXT));
        }
        let mut forget = None;
        for (part, name) in [(Part::Games, w.tab_games), (Part::Other, w.other_programs), (Part::Closed, w.not_running)] {
            let count = self.programs.iter().filter(|p| p.part == part).count();
            if count == 0 {
                continue;
            }
            section(ui, name, count);
            for p in self.programs.iter_mut().filter(|p| p.part == part) {
                let (flipped, reset) = program_row(ui, w, p);
                if flipped {
                    games::set_rule(&mut self.cfg.apps, &p.path, p.game);
                    (p.own, p.learned, changed) = (true, false, true);
                }
                if reset {
                    forget = Some(p.path.clone());
                }
            }
        }
        if let Some(path) = forget {
            games::remove_rule(&mut self.cfg.apps, &path);
            self.refresh_programs(ui.ctx()); // what it is without the person's word
            changed = true;
        }
        changed
    }

    fn first_run(&mut self, ui: &mut Ui) {
        let w = self.w;
        ui.label(RichText::new(w.ready).font(bold(20.0)).color(TEXT));
        muted(ui, w.ready_note, 14.0);
        ui.add_space(6.0);
        let moved = self.preview_and_note(ui, 108.0);
        ui.add_space(10.0);
        self.view_choice(ui);
        ui.add_space(10.0);
        self.place_choice(ui);
        ui.add_space(12.0);
        title(ui, w.hotkey);
        self.key_row(ui, Key::Toggle);
        ui.add_space(12.0);
        let (mut done, mut more) = (false, false);
        ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::right_to_left(Align::Center), |ui| {
            more = text_button(ui, w.all_settings, true);
            ui.add_space(10.0);
            done = button(ui, vec2(ui.available_width(), 40.0), w.done, true).clicked();
        });
        ui.add_space(4.0);
        muted(ui, w.later_note, 13.0);
        if done || more {
            self.welcome = false;
            self.cfg.welcomed = true;
            ui.ctx().send_viewport_cmd(ViewportCommand::InnerSize(vec2(WIDTH, full_height())));
        }
        if done || more || moved {
            self.save();
        }
        if done {
            ui.ctx().send_viewport_cmd(ViewportCommand::Close);
        }
    }
    /// The window has no frame from the system. This bar is what it is dragged by, and it has the buttons.
    fn title_bar(&mut self, ui: &mut Ui) {
        let w = self.w;
        let (rect, bar) = ui.allocate_exact_size(vec2(ui.available_width(), BAR), Sense::click_and_drag());
        if bar.drag_started_by(PointerButton::Primary) {
            ui.ctx().send_viewport_cmd(ViewportCommand::StartDrag);
        }
        let mut inside = ui.new_child(UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)));
        inside.spacing_mut().item_spacing.x = 0.0;
        inside.add_space(10.0);
        logo(&mut inside, self.logo.get_or_insert_with(|| logo_picture(ui.ctx())));
        // painted, not a label: a label would take the drag for itself
        let at = pos2(inside.cursor().left() + 10.0, rect.center().y);
        inside.painter().text(at, Align2::LEFT_CENTER, w.window_title, font(13.0), MUTED);
        inside.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if window_button(ui, WindowButton::Close, w.close) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            if window_button(ui, WindowButton::Minimize, w.minimize) {
                ui.ctx().send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        });
    }
    /// The version and what is known about a newer one, and the way to report a problem, on every page.
    fn footer(&mut self, ui: &mut Ui) {
        let w = self.w;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), FOOT), Sense::hover());
        let line = Rect::from_min_max(rect.min + vec2(SIDE as f32 + 8.0, 0.0), rect.max - vec2(SIDE as f32, 6.0));
        let mut inside = ui.new_child(UiBuilder::new().max_rect(line).layout(Layout::left_to_right(Align::Center)));
        inside.spacing_mut().item_spacing.x = 4.0;
        let version = fill(w.version, &[&Version::current()]);
        let mut newer = false;
        match &self.update {
            Update::Checking(_) => muted(&mut inside, &fill(w.checking, &[&Version::current()]), 12.5),
            Update::Installing(..) => muted(&mut inside, w.updating, 12.5),
            Update::Newest => muted(&mut inside, &format!("{version} · {}", w.up_to_date), 12.5),
            Update::Available(v) => {
                muted(&mut inside, &format!("{version} ·"), 12.5);
                newer = link(&mut inside, &fill(w.is_out, &[v]), 12.5);
            }
            Update::Idle | Update::Failed(_) => muted(&mut inside, &version, 12.5),
        }
        inside.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if pill(ui, w.report) {
                system::open(ISSUES);
            }
        });
        if newer {
            self.open_tab(Tab::General); // where the button for it is
        }
    }
    /// The bar, the panel with the page in it, and under it the line with the version.
    fn page(&mut self, ui: &mut Ui) {
        self.update.advance(self.w);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        self.title_bar(ui);
        let foot = if self.welcome { 0.0 } else { FOOT };
        let (space, _) = ui.allocate_exact_size(vec2(ui.available_width(), (ui.available_height() - foot).max(0.0)), Sense::hover());
        let panel = Rect::from_min_max(space.min + vec2(8.0, 0.0), space.max - vec2(8.0, 8.0));
        ui.painter().rect(panel, CornerRadius::same(12), PANEL, Stroke::new(1.0, LINE), StrokeKind::Inside);
        let mut inside = ui.new_child(UiBuilder::new().max_rect(panel.shrink(1.0)).layout(Layout::top_down(Align::Min)));
        inside.set_clip_rect(panel.shrink(1.0).intersect(ui.clip_rect()));
        inside.spacing_mut().item_spacing = vec2(8.0, 6.0);
        if self.welcome {
            let _page = ScrollArea::vertical().auto_shrink(false).show(&mut inside, |ui| {
                Frame::new().inner_margin(Margin { left: SIDE, right: SIDE, top: 14, bottom: 14 }).show(ui, |ui| self.first_run(ui));
            });
            #[cfg(test)]
            {
                self.spare = _page.inner_rect.height() - _page.content_size.y;
            }
        } else {
            self.all_settings(&mut inside);
            self.footer(ui);
        }
        // where the system draws no edge around a window without a frame, this line is the edge
        let whole = ui.ctx().content_rect();
        ui.painter().rect_stroke(whole, CornerRadius::ZERO, Stroke::new(1.0, LINE), StrokeKind::Inside);
    }
}

/// One program: its picture and names, where the decision about it comes from, and the switch. Returns
/// whether the switch was flipped, and whether the person's own decision is to be forgotten.
fn program_row(ui: &mut Ui, w: &Words, p: &mut Program) -> (bool, bool) {
    let inside = |ui: &mut Ui| {
        let flipped = switch(ui, &mut p.game, &fill(w.is_a_game, &[&p.name]));
        ui.add_space(2.0);
        let mut reset = false;
        if p.own {
            tag(ui, w.your_choice, true);
            reset = text_button(ui, w.reset, true);
        } else {
            tag(ui, if p.learned { w.auto_behaviour } else { w.auto }, false);
        }
        ui.add_space(4.0);
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            icon(ui, p.icon.as_ref(), &p.name);
            two_lines(ui, &p.name, &p.detail);
        });
        (flipped, reset)
    };
    let row =
        |ui: &mut Ui| ui.allocate_ui_with_layout(vec2(ui.available_width(), 46.0), Layout::right_to_left(Align::Center), inside).inner;
    let done = card().inner_margin(Margin::symmetric(12, 5)).show(ui, row).inner;
    ui.add_space(2.0);
    done
}

impl eframe::App for Window {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(500));
        self.follow_files();
        self.pick_key(&ctx);
        CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| self.page(ui));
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
/// The look page fits into this without scrolling.
const HEIGHT: f32 = 980.0;
/// The first start fits into this, in the language with the longer texts too.
const WELCOME_HEIGHT: f32 = 626.0;
/// The title bar and the line at the bottom.
const BAR: f32 = 44.0;
const FOOT: f32 = 34.0;
/// Between the panel and what is in it, at the sides.
const SIDE: i8 = 16;
fn full_height() -> f32 {
    (system::work_height() - 28.0).min(HEIGHT)
}

fn main() -> eframe::Result {
    system::harden();
    if std::env::args().nth(1).as_deref() == Some(minitoring_core::update::ARG) {
        std::process::exit(update::install_newest(false).is_err() as i32);
    }
    // One window only: a second start brings the first one to the front, also while that one is still on
    // its way to the screen. With settings of its own (see CONTRIBUTING.md) it is a test copy, which may
    // run beside the real one.
    let updated = std::env::args().any(|a| a == update::RESTARTED); // the window of the old version may still be closing
    if !system::is_only(updated) || (system::test_dir().is_none() && !updated && system::focus_existing()) {
        return Ok(());
    }
    let welcome = !Config::load(&system::config_path()).welcomed;
    let size = vec2(WIDTH, if welcome { WELCOME_HEIGHT.min(full_height()) } else { full_height() });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/minitoring-64.png")).unwrap_or_default();
    let viewport = ViewportBuilder::default()
        .with_icon(icon)
        .with_title(ipc::SETTINGS_TITLE)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false)
        .with_decorations(false); // the window draws its own title bar
    let options = eframe::NativeOptions { viewport, centered: true, persist_window: false, ..Default::default() };
    eframe::run_native("minitoring-settings", options, Box::new(|cc| Ok(Box::new(Window::new(cc)))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use minitoring_core::words::EN;

    /// The window without a window: clicks go straight to the interface.
    struct Page {
        ctx: Context,
        w: Window,
        dir: PathBuf,
        /// What the window has asked of the system so far: to close, to move, to get smaller.
        asked: Vec<ViewportCommand>,
        /// How tall the window is.
        height: f32,
    }
    impl Page {
        fn new(name: &str, cfg: Config) -> Self {
            let dir = std::env::temp_dir().join(format!("minitoring-page-{name}-{}", std::process::id()));
            let ctx = Context::default();
            set_fonts(&ctx);
            // tall enough for every page to be seen whole
            let mut p = Self { ctx, w: Window::with(cfg, dir.join("config.toml"), Tab::Overlay), dir, asked: Vec::new(), height: 1000.0 };
            p.w.welcome = false;
            p.frame(vec![]);
            p.frame(vec![]);
            p
        }
        /// Draws one frame and returns every text on it with its place.
        fn frame(&mut self, events: Vec<Event>) -> Vec<(String, Rect)> {
            let input =
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(WIDTH, self.height))), events, ..Default::default() };
            let w = &mut self.w;
            let mut out = self.ctx.run_ui(input, |ui| {
                CentralPanel::default().frame(Frame::new().fill(BG)).show(ui, |ui| w.page(ui));
                // as the real window does
            });
            out.textures_delta.clear(); // nothing is drawn for real
            self.asked.extend(out.viewport_output.values().flat_map(|v| v.commands.iter().cloned()));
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
        fn place_of(&mut self, text: &str) -> Rect {
            self.frame(vec![]).into_iter().find(|t| t.0 == text).unwrap_or_else(|| panic!("no {text:?} on the page")).1
        }
    }
    impl Drop for Page {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    /// A page that was laid out to fit has no scroll bar: the look page in every view and place, with the
    /// note about the center and with the warning that takes two lines, and the first start. In both languages.
    #[test]
    fn pages_fit_into_the_window_without_scrolling() {
        let page = |name: &str, cfg: Config, welcome: bool| {
            let mut p = Page::new(name, cfg);
            (p.w.welcome, p.height) = (welcome, if welcome { WELCOME_HEIGHT } else { HEIGHT });
            for _ in 0..3 {
                p.frame(vec![]);
            }
            p
        };
        for language in [Language::En, Language::Ru] {
            for view in View::ALL {
                for place in Place::ALL {
                    let cfg = Config { language, view, place, ..Config::default() };
                    let (look, first) = (page("fit", cfg.clone(), false), page("fit-first", cfg, true));
                    assert!(look.w.spare >= 0.0, "{language:?} {view:?} {place:?}: {} px too long", -look.w.spare);
                    assert!(first.w.spare >= 0.0, "{language:?} {view:?} {place:?}, first start: {} px too long", -first.w.spare);
                }
            }
            // every reading in the largest font is a line wider than the screen
            let mut cfg = Config { language, view: View::Graph, place: Place::Center, font_px: 24, ..Config::default() };
            let m = cfg.metrics_mut(View::Graph);
            (m.power, m.core, m.clock, m.vram, m.ram) = (true, true, true, true, true);
            (m.low01, m.low1, m.graph, m.frame_time, m.time) = (true, true, true, true, true);
            let mut wide = page("fit-wide", cfg, false);
            let warning = fill(language.words("en").too_wide, &[&wide.w.preview.width_px(), &1280]);
            assert!(wide.has(&warning), "{warning}");
            assert!(wide.w.spare >= 0.0, "{language:?} with the warning: {} px too long", -wide.w.spare);
        }
    }
    #[test]
    fn the_window_has_its_own_title_bar() {
        let mut p = Page::new("bar", Config::default());
        assert!(p.has("Minitoring settings"));
        p.asked.clear(); // what the first frames set up is not the point here
        p.click_at(pos2(WIDTH - 66.0, BAR / 2.0));
        assert_eq!(p.asked, [ViewportCommand::Minimized(true)]);
        p.click_at(pos2(WIDTH - 22.0, BAR / 2.0));
        assert_eq!(p.asked.last(), Some(&ViewportCommand::Close));
        // the bar is what the window is moved by: press on its empty part and pull
        p.asked.clear();
        let (from, to) = (pos2(260.0, BAR / 2.0), pos2(300.0, 60.0));
        let press = Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Modifiers::NONE };
        p.frame(vec![Event::PointerMoved(from)]);
        p.frame(vec![press]);
        p.frame(vec![Event::PointerMoved(to)]);
        assert_eq!(p.asked, [ViewportCommand::StartDrag]);
        // the line at the bottom is on every page, and tells about a newer version
        assert!(p.has(&format!("Version {}", Version::current())) && p.has("Report a problem"));
        p.w.update = Update::Available(Version::parse("9.0.0").unwrap());
        p.click("9.0.0 is out");
        assert!(p.w.tab == Tab::General && p.has("Update to 9.0.0"));
        p.w.update = Update::Newest;
        assert!(p.has(&format!("Version {} · up to date", Version::current())));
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
    fn readings_stand_in_the_groups_of_the_overlay() {
        let mut p = Page::new("groups", Config::default());
        for name in ["CPU AND GPU", "CPU", "GPU", "FRAMES", "SYSTEM"] {
            assert!(p.has(name), "{name}");
        }
        let (cpu, gpu, core, clock) = (p.place_of("CPU"), p.place_of("GPU"), p.place_of("Busiest core"), p.place_of("Clock"));
        assert!(cpu.bottom() < core.top() && core.bottom() < gpu.top() && gpu.bottom() < clock.top(), "each under its own name");
        // thirteen readings, as before
        let ticks = p.w.groups().iter().flatten().map(|g| g.rows.len()).sum::<usize>();
        assert_eq!(ticks, 13);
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
    fn size_goes_back_to_what_it_was() {
        let mut p = Page::new("size", Config { font_px: 20, opacity: 35, ..Config::default() });
        // the second Reset of the page; the first one belongs to the readings
        let at = p.frame(vec![]).into_iter().filter(|t| t.0 == "Reset").nth(1).unwrap().1.center();
        p.click_at(at);
        assert_eq!((p.w.cfg.font_px, p.w.cfg.opacity), (13, 80));
        assert_eq!(Config::load(&p.w.path), p.w.cfg);
    }
    #[test]
    fn slider_follows_the_pointer_and_keeps_its_steps() {
        let mut p = Page::new("slider", Config::default());
        let value = p.place_of("80%");
        // the slider is to the left of its number: a click near its left end
        p.click_at(pos2(value.left() - 190.0, value.center().y));
        assert!(p.w.cfg.opacity < 30 && p.w.cfg.opacity.is_multiple_of(5), "{}", p.w.cfg.opacity);
        assert_eq!(Config::load(&p.w.path).opacity, p.w.cfg.opacity);
    }
    #[test]
    fn preview_shows_and_moves_the_overlay() {
        let mut p = Page::new("preview", Config::default());
        let label = p.place_of("Preview · sample numbers");
        assert!(label.right() > WIDTH / 2.0, "in the corner the overlay is not in");
        p.click_at(pos2(WIDTH - 60.0, label.top() - 40.0));
        assert_eq!(p.w.cfg.place, Place::Right);
        assert!(p.place_of("Preview · sample numbers").left() < WIDTH / 2.0);
        p.click_at(pos2(WIDTH / 2.0, label.top() - 40.0));
        assert_eq!((p.w.cfg.place, Config::load(&p.w.path).place), (Place::Center, Place::Center));
        assert!(!p.has(EN.center_note), "the minimal view is a line anyway");
        p.click("Detailed");
        assert!(p.has(EN.center_note));
        assert!(p.w.preview.width_px() > 400, "one line now: {}", p.w.preview.width_px());
    }
    #[test]
    fn a_line_wider_than_the_screen_is_told() {
        let mut cfg = Config { font_px: 20, ..Config::default() };
        for g in Window::with(cfg.clone(), PathBuf::new(), Tab::Overlay).groups().iter().flatten() {
            for r in &g.rows {
                *(r.field)(&mut cfg.views.minimal) = true;
            }
        }
        let mut p = Page::new("wide", cfg);
        assert!(p.w.preview.width_px() > system::screen_width(), "{}", p.w.preview.width_px());
        assert!(p.frame(vec![]).iter().any(|t| t.0.starts_with("The line is 15")), "it says how wide");
        assert!(p.frame(vec![]).iter().any(|t| t.0.starts_with("Preview at ")), "and the preview is made to fit");
    }
    #[test]
    fn where_the_overlay_shows() {
        let mut p = Page::new("where", Config::default());
        assert!(p.has("On · appears") && p.has("only in games"));
        p.click("only in games");
        assert!(p.w.tab == Tab::Games, "the words lead to the choice");
        p.click("Everywhere");
        assert!(p.w.cfg.on_desktop && Config::load(&p.w.path).on_desktop);
        assert!(p.has("On · shown") && p.has("everywhere"));
        p.w.cfg.visible = false;
        assert!(p.has("Hidden · F6 shows it"));
        p.w.cfg.hotkeys.toggle = Hotkey::default();
        assert!(p.has("Hidden"));
    }
    #[test]
    fn own_decisions_can_be_taken_back() {
        let mut cfg = Config::default();
        games::set_rule(&mut cfg.apps, r"D:\Games\Thing\thing.exe", true);
        let mut p = Page::new("rules", cfg);
        p.w.open_tab(Tab::Games);
        assert!(p.has("NOT RUNNING") && p.has("thing.exe") && p.has("Your choice"));
        assert!(p.has(r"D:\Games\Thing"), "the folder under the name");
        p.click("Reset");
        assert!(p.w.cfg.apps.is_empty() && Config::load(&p.w.path).apps.is_empty());
        assert!(!p.has("thing.exe") && p.has("No programs are open."));
    }
    #[test]
    fn missing_readings_say_why() {
        let mut p = Page::new("why", Config::default());
        let rights = capital(system::rights(&EN));
        assert!(!p.has("CPU: needs the PawnIO driver") && !p.has(&rights));
        p.w.status =
            Status { cpu_temp: Some(Why::Driver), gpu_power: Some(Why::Hardware), frames: Some(Why::Rights), ..Default::default() };
        assert!(p.has("CPU: needs the PawnIO driver") && p.has(&rights), "temperature and FPS are ticked");
        assert!(!p.has("GPU: this computer doesn't report it"), "power is not");
        p.click("Power");
        assert!(p.has("GPU: this computer doesn't report it"));
        p.click("Temperature");
        p.click("FPS");
        assert!(!p.has("CPU: needs the PawnIO driver") && !p.has(&rights), "nothing is said about what is not shown");
        assert!(!p.w.cfg.views.minimal.temp && !p.w.cfg.views.minimal.fps && p.w.cfg.views.minimal.power, "the ticks still work");
    }
    #[test]
    fn speaks_russian() {
        let mut p = Page::new("ru", Config { language: Language::Ru, ..Config::default() });
        assert!(p.has("Оверлей") && p.has("Внешний вид") && p.has("«Минимум» показывает") && p.has("Потребление"));
        p.click("Общие");
        assert!(p.has("Горячие клавиши") && p.has("Автоматические обновления"));
        p.click("English");
        assert!(p.w.cfg.language == Language::En && Config::load(&p.w.path).language == Language::En);
        assert!(p.has("General") && p.has("Hotkeys") && !p.has("Общие"));
    }
    #[test]
    fn hotkeys_go_back_to_the_usual_ones() {
        let mut cfg = Config::default();
        cfg.hotkeys.next_view = Hotkey::parse("Ctrl+Alt+V").unwrap();
        let mut p = Page::new("keys", cfg);
        assert!(p.has("Ctrl + Alt + V"), "next to the views it changes");
        p.w.open_tab(Tab::General);
        assert!(p.has("Ctrl + Alt + V") && p.has("Remove"));
        p.click("Reset");
        assert_eq!(p.w.cfg.hotkeys, Hotkeys::default());
        assert!(p.has("Shift + F6") && Config::load(&p.w.path).hotkeys == Hotkeys::default());
        // while a new key is waited for, the line says how to get out
        p.w.picking = Some(Picking { key: Key::NextView, armed: false, since: Instant::now() });
        assert!(p.has(EN.key_press) && p.has("…") && !p.has("Shift + F6"));
    }
    #[test]
    fn first_start_shows_what_it_will_look_like() {
        let mut p = Page::new("first", Config::default());
        p.w.welcome = true;
        assert!(p.has("Minitoring is ready") && p.has("Preview · sample numbers") && !p.has("Games"));
        p.click("Detailed");
        assert_eq!(Config::load(&p.w.path).view, View::Detailed);
        p.click("All settings");
        assert!(!p.w.welcome && Config::load(&p.w.path).welcomed);
        assert!(p.has("Games") && p.has("Detailed shows"));
    }
    #[test]
    fn update_row_follows_the_work() {
        let mut p = Page::new("update", Config::default());
        p.w.tab = Tab::General;
        let version = format!("Version {}", Version::current());
        assert!(p.has(&version) && p.has("Check for updates"), "no network before the button is pressed");
        assert!(p.has("What's new") && p.has("Report a problem") && p.has(system::folder(&EN)));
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
        let at = p.place_of("Automatic updates");
        assert!(p.has("Checked once a day, installed while no game is open"), "what it means is under it");
        p.click_at(pos2(WIDTH - 40.0, at.center().y + 8.0));
        assert!(!p.w.cfg.auto_update && !Config::load(&p.w.path).auto_update);
    }
}
