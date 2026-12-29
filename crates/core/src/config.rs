//! The settings file. Both the overlay and the settings window read and write it.
use crate::games::Rule;
use crate::hotkey::{Hotkey, CTRL, SHIFT};
use crate::words::Language;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum View {
    #[default]
    Minimal,
    Detailed,
    Graph,
}
impl View {
    pub const ALL: [View; 3] = [View::Minimal, View::Detailed, View::Graph];
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 3]
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Place {
    #[default]
    Left,
    Center,
    Right,
}
impl Place {
    pub const ALL: [Place; 3] = [Place::Left, Place::Center, Place::Right];
    pub fn next(self) -> Self {
        Self::ALL[(self as usize + 1) % 3]
    }
}

/// What one view shows.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(default)]
pub struct Metrics {
    pub temp: bool,
    pub load: bool,
    pub power: bool,
    /// Load of the busiest processor core.
    pub core: bool,
    /// Clock of the graphics card.
    pub clock: bool,
    pub vram: bool,
    pub ram: bool,
    pub fps: bool,
    pub low01: bool,
    pub low1: bool,
    pub graph: bool,
    pub frame_time: bool,
    /// Time of day.
    pub time: bool,
}
impl Default for Metrics {
    fn default() -> Self {
        Self { temp: true, load: true, fps: true, ..Self::NOTHING }
    }
}
impl Metrics {
    pub const NOTHING: Self = Self {
        temp: false,
        load: false,
        power: false,
        core: false,
        clock: false,
        vram: false,
        ram: false,
        fps: false,
        low01: false,
        low1: false,
        graph: false,
        frame_time: false,
        time: false,
    };
    pub fn needs_frames(&self) -> bool {
        self.fps || self.low01 || self.low1 || self.graph || self.frame_time
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Views {
    pub minimal: Metrics,
    pub detailed: Metrics,
    pub graph: Metrics,
}
impl Default for Views {
    fn default() -> Self {
        let detailed = Metrics { power: true, low01: true, ..Metrics::default() };
        Self { minimal: Metrics::default(), detailed, graph: Metrics { graph: true, ..detailed } }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Hotkeys {
    pub toggle: Hotkey,
    pub next_view: Hotkey,
    pub next_place: Hotkey,
}
impl Default for Hotkeys {
    fn default() -> Self {
        const F6: u16 = 0x75;
        Self { toggle: Hotkey::new(0, F6), next_view: Hotkey::new(SHIFT, F6), next_place: Hotkey::new(CTRL, F6) }
    }
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Config {
    pub visible: bool,
    pub view: View,
    pub place: Place,
    /// Text height in pixels at 100% display scaling.
    pub font_px: u32,
    /// Background density, 0 to 100.
    pub opacity: u32,
    /// How often the numbers are read and written anew, in ms: one of `Config::REFRESH`.
    pub refresh_ms: u32,
    /// Also show the overlay when the active window is not a game.
    pub on_desktop: bool,
    pub autostart: bool,
    /// Look for a new version once a day and install it while no game is open.
    pub auto_update: bool,
    pub welcomed: bool,
    /// Of the window, the menus and the messages.
    pub language: Language,
    pub hotkeys: Hotkeys,
    pub views: Views,
    /// Programs the person marked as a game or not a game.
    pub apps: Vec<Rule>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            visible: true,
            view: View::Minimal,
            place: Place::Left,
            font_px: 13,
            opacity: 80,
            refresh_ms: 1000,
            on_desktop: false,
            autostart: true,
            auto_update: true,
            welcomed: false,
            language: Language::Auto,
            hotkeys: Hotkeys::default(),
            views: Views::default(),
            apps: Vec::new(),
        }
    }
}

impl Config {
    /// The slowest first. More often than ten times a second nobody could read the numbers.
    pub const REFRESH: [u32; 4] = [1000, 500, 250, 100];
    pub fn metrics(&self) -> &Metrics {
        match self.view {
            View::Minimal => &self.views.minimal,
            View::Detailed => &self.views.detailed,
            View::Graph => &self.views.graph,
        }
    }
    pub fn metrics_mut(&mut self, view: View) -> &mut Metrics {
        match view {
            View::Minimal => &mut self.views.minimal,
            View::Detailed => &mut self.views.detailed,
            View::Graph => &mut self.views.graph,
        }
    }
    fn sane(mut self) -> Self {
        self.font_px = self.font_px.clamp(9, 40);
        self.opacity = self.opacity.min(100);
        if !Self::REFRESH.contains(&self.refresh_ms) {
            self.refresh_ms = Self::default().refresh_ms;
        }
        self
    }
    /// A missing file gives the defaults; a damaged one is kept beside as `.bad`, never silently lost.
    pub fn load(path: &Path) -> Self {
        let mut data = fs::read(path);
        for _ in 0..10 {
            match &data {
                // the other program or an antivirus has it open for a moment
                Err(e) if e.kind() != io::ErrorKind::NotFound => std::thread::sleep(std::time::Duration::from_millis(20)),
                _ => break,
            }
            data = fs::read(path);
        }
        let Ok(data) = data else { return Self::default() };
        match std::str::from_utf8(&data).ok().and_then(|s| toml::from_str::<Config>(s).ok()) {
            Some(c) => c.sane(),
            None => {
                let _ = fs::copy(path, path.with_extension("toml.bad"));
                Self { welcomed: true, ..Self::default() }
            }
        }
    }
    /// Written to a temporary file first, so a crash can't leave half a file.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let text = toml::to_string_pretty(self).map_err(io::Error::other)?;
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, text)?;
        fs::rename(&tmp, path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn dir(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("minitoring-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }
    #[test]
    fn save_and_load() {
        let p = dir("save").join("config.toml");
        let mut c = Config { view: View::Graph, place: Place::Right, font_px: 15, language: Language::Ru, ..Config::default() };
        c.hotkeys.toggle = Hotkey::parse("Ctrl+Alt+M").unwrap();
        c.views.minimal.power = true;
        crate::games::set_rule(&mut c.apps, r"D:\Игры\a.exe", true);
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
    #[test]
    fn only_in_games_unless_chosen_otherwise() {
        assert!(!Config::default().on_desktop);
        // settings from when it was on by default have it written down
        let p = dir("desktop").join("config.toml");
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "on_desktop = true\n").unwrap();
        assert!(Config::load(&p).on_desktop);
        fs::remove_dir_all(p.parent().unwrap()).unwrap();
    }
    #[test]
    fn partial_and_damaged_files() {
        let d = dir("bad");
        fs::create_dir_all(&d).unwrap();
        let p = d.join("config.toml");
        fs::write(&p, "view = \"graph\"\nfont_px = 900\nrefresh_ms = 7\n").unwrap();
        let c = Config::load(&p);
        assert_eq!((c.view, c.font_px, c.opacity), (View::Graph, 40, 80));
        assert_eq!(c.refresh_ms, 1000, "a rate that can't be chosen gives the usual one");
        fs::write(&p, "view = [[[").unwrap();
        assert_eq!(Config::load(&p).view, View::Minimal);
        assert!(d.join("config.toml.bad").exists());
        let old_editor = b"font_px = 12 # \xE8\xE3\xF0\xFB"; // not UTF-8
        fs::write(&p, old_editor).unwrap();
        assert_eq!(Config::load(&p).font_px, 13);
        assert_eq!(fs::read(d.join("config.toml.bad")).unwrap(), old_editor);
        fs::remove_dir_all(d).unwrap();
    }
}
