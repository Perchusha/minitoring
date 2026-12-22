#![windows_subsystem = "windows"]
//! The settings window. It is a separate program, so its memory is gone once it is closed.
mod system;
mod widgets;

use eframe::egui::*;
use minimon_core::{config::*, games, hotkey::Hotkey, ipc};
use minimon_win::Kind;
use std::{
    path::PathBuf,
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

struct Window {
    tab: Tab,
    programs: Vec<Program>,
    programs_at: Option<Instant>,
    cfg: Config,
    path: PathBuf,
    stamp: Option<SystemTime>,
    welcome: bool,
    picking: Option<Picking>,
    note: Option<(Key, String)>,
}

impl Window {
    fn new(cc: &eframe::CreationContext) -> Self {
        let mut f = FontDefinitions::empty();
        for (name, family, data) in [
            ("regular", FontFamily::Proportional, &include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf")[..]),
            ("bold", FontFamily::Name("bold".into()), &include_bytes!("../../../assets/fonts/NotoSans-SemiBold.ttf")[..]),
        ] {
            f.font_data.insert(name.into(), FontData::from_static(data).into());
            f.families.insert(family, vec![name.into()]);
        }
        f.families.insert(FontFamily::Monospace, vec!["regular".into()]);
        cc.egui_ctx.set_fonts(f);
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
        let mut w = Self {
            tab,
            programs: Vec::new(),
            programs_at: None,
            welcome: !cfg.welcomed,
            cfg,
            path,
            stamp: None,
            picking: None,
            note: None,
        };
        w.stamp = w.modified();
        w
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

    fn view_and_place(&mut self, ui: &mut Ui) {
        title(ui, "View");
        if let Some(v) = choice(ui, &View::ALL, self.cfg.view, View::title) {
            self.cfg.view = v;
            self.save();
        }
        ui.add_space(10.0);
        title(ui, "Position");
        if let Some(p) = choice(ui, &Place::ALL, self.cfg.place, Place::title) {
            self.cfg.place = p;
            self.save();
        }
    }

    fn table(&mut self, ui: &mut Ui) -> bool {
        type Field = fn(&mut Metrics) -> &mut bool;
        let rows: [(&str, Field); 7] = [
            ("Temperature", |m| &mut m.temp),
            ("Load", |m| &mut m.load),
            ("Power, W", |m| &mut m.power),
            ("FPS", |m| &mut m.fps),
            ("0.1% low", |m| &mut m.low01),
            ("1% low", |m| &mut m.low1),
            ("Frame time graph", |m| &mut m.graph),
        ];
        let mut changed = false;
        let full = ui.available_width();
        let (col, h) = (88.0, 30.0);
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        let line = |ui: &mut Ui| {
            let (r, _) = ui.allocate_exact_size(vec2(full, 1.0), Sense::hover());
            ui.painter().rect_filled(r, CornerRadius::ZERO, LINE);
        };
        ui.horizontal(|ui| {
            ui.allocate_exact_size(vec2(full - col * 3.0, 24.0), Sense::hover());
            for v in View::ALL {
                let (r, _) = ui.allocate_exact_size(vec2(col, 24.0), Sense::hover());
                let color = if v == self.cfg.view { MINT } else { MUTED };
                ui.painter().text(r.center(), Align2::CENTER_CENTER, v.title(), font(13.0), color);
            }
        });
        for (name, field) in rows {
            line(ui);
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(full - col * 3.0, h), Sense::hover());
                ui.painter().text(r.left_center(), Align2::LEFT_CENTER, name, font(14.0), TEXT);
                for v in View::ALL {
                    changed |= check(ui, col, h, field(self.cfg.metrics_mut(v)), &format!("{name}, {}", v.title()));
                }
            });
        }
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
        if let Some(t) = tabs(ui, &[(Tab::Overlay, "Look"), (Tab::Games, "Games"), (Tab::General, "Hotkeys and startup")], self.tab) {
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
        self.view_and_place(ui);
        ui.add_space(12.0);
        title(ui, "What each view shows");
        let mut changed = ui.scope(|ui| self.table(ui)).inner;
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
        let start = switch_row(ui, "Start with Windows", &mut self.cfg.autostart);
        desktop || start
    }
    /// Open programs and the ones the person has already decided about.
    fn refresh_programs(&mut self) {
        let mut paths = minimon_win::open_programs();
        for r in &self.cfg.apps {
            if !paths.iter().any(|p| games::same_path(p, &r.path)) {
                paths.push(r.path.clone());
            }
        }
        self.programs =
            paths.into_iter().map(|path| Program { game: minimon_win::classify(&path, &self.cfg.apps) == Kind::Game, path }).collect();
        self.programs.sort_by_key(|p| !p.game);
        self.programs_at = Some(Instant::now());
    }
    fn games_page(&mut self, ui: &mut Ui) -> bool {
        if self.programs_at.is_none_or(|t| t.elapsed() > Duration::from_secs(3)) {
            self.refresh_programs();
        }
        ui.label(RichText::new("In a game the overlay stays inside its window and counts FPS. Games are recognised automatically. If Minimon got one wrong, switch it here: start the program and it will appear in the list.").font(font(14.0)).color(MUTED));
        ui.add_space(10.0);
        let mut changed = false;
        if self.programs.is_empty() {
            ui.label(RichText::new("No programs are open.").font(font(14.0)).color(TEXT));
        }
        for p in &mut self.programs {
            let name = games::file_name(&p.path).to_string();
            let folder = p.path.strip_suffix(&name).unwrap_or("").trim_end_matches('\\').to_string();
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
        ui.label(RichText::new("Minimon is ready").font(bold(20.0)).color(TEXT));
        ui.label(
            RichText::new("Choose how the overlay looks. You can change all of this later: click the icon next to the clock.")
                .font(font(14.0))
                .color(MUTED),
        );
        ui.add_space(12.0);
        self.view_and_place(ui);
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
    system::safe_dll_search();
    if system::focus_existing() {
        return Ok(());
    }
    let welcome = !Config::load(&system::config_path()).welcomed;
    let size = vec2(WIDTH, if welcome { 410.0 } else { full_height() });
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../../../assets/minimon-64.png")).unwrap_or_default();
    let viewport = ViewportBuilder::default()
        .with_icon(icon)
        .with_title(ipc::SETTINGS_TITLE)
        .with_inner_size(size)
        .with_resizable(false)
        .with_maximize_button(false);
    let options = eframe::NativeOptions { viewport, centered: true, persist_window: false, ..Default::default() };
    eframe::run_native("minimon-settings", options, Box::new(|cc| Ok(Box::new(Window::new(cc)))))
}
