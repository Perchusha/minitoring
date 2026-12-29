//! The icon next to the clock and its menu, on the desktop. Game mode has no place for one.
use crate::system;
use ksni::{blocking::*, menu::*, Icon, MenuItem, ToolTip};
use minitoring_core::{
    config::{Config, Place, View},
    words::{fill, Words},
};
use std::{
    io::{Read, Write},
    os::{fd::AsRawFd, unix::net::UnixStream},
    sync::mpsc::{channel, Receiver, Sender},
};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Toggle,
    View(View),
    Place(Place),
    /// Mark the program that was active last as a game, or take the mark off.
    ToggleGame,
    Settings,
    Quit,
}

/// What the icon and the menu tell.
#[derive(Clone, PartialEq, Debug)]
struct State {
    visible: bool,
    on_desktop: bool,
    view: View,
    place: Place,
    /// For the toggle, the views and the places.
    keys: [String; 3],
    /// The last active program and whether it counts as a game.
    app: Option<(String, bool)>,
    /// The language of the menu, as its code.
    language: &'static str,
}
impl State {
    fn new(cfg: &Config, app: Option<(String, bool)>) -> Self {
        let h = &cfg.hotkeys;
        let keys = [h.toggle, h.next_view, h.next_place].map(|k| k.to_string());
        let language = cfg.language.words(&system::language()).code;
        Self { visible: cfg.visible, on_desktop: cfg.on_desktop, view: cfg.view, place: cfg.place, keys, app, language }
    }
}

struct Item {
    state: State,
    on: Vec<Icon>,
    off: Vec<Icon>,
    out: Sender<Command>,
    /// Wakes the main loop up.
    bell: UnixStream,
}
impl Item {
    fn send(&mut self, c: Command) {
        let _ = self.out.send(c);
        let _ = self.bell.write(&[1]);
    }
}
fn with_key(text: &str, key: &str) -> String {
    if key.is_empty() {
        text.to_string()
    } else {
        format!("{text} ({key})")
    }
}
/// In a menu one underscore marks the letter to press, and two are an underscore.
fn plain(text: &str) -> String {
    text.replace('_', "__")
}
fn head(text: String) -> MenuItem<Item> {
    StandardItem { label: text, enabled: false, ..Default::default() }.into()
}
fn entry(text: &str, c: Command) -> MenuItem<Item> {
    StandardItem { label: text.into(), activate: Box::new(move |t: &mut Item, _| t.send(c)), ..Default::default() }.into()
}
fn check(text: String, checked: bool, c: Command) -> MenuItem<Item> {
    CheckmarkItem { label: text, checked, activate: Box::new(move |t: &mut Item, _| t.send(c)), ..Default::default() }.into()
}
fn choice(titles: [&'static str; 3], selected: usize, c: fn(usize) -> Command) -> MenuItem<Item> {
    let options = titles.map(|t| RadioItem { label: t.into(), ..Default::default() }).into();
    RadioGroup { selected, select: Box::new(move |t: &mut Item, i, _| t.send(c(i))), options }.into()
}

impl ksni::Tray for Item {
    fn id(&self) -> String {
        "minitoring".into()
    }
    fn activate(&mut self, _: i32, _: i32, _: Option<String>) {
        self.send(Command::Settings);
    }
    fn title(&self) -> String {
        "Minitoring".into()
    }
    fn icon_pixmap(&self) -> Vec<Icon> {
        if self.state.visible { &self.on } else { &self.off }.clone()
    }
    fn tool_tip(&self) -> ToolTip {
        let w = Words::of(self.state.language);
        let description = if self.state.visible { w.tip_in_games } else { w.tip_hidden };
        let description = if self.state.visible && self.state.on_desktop { w.tip_shown } else { description };
        ToolTip { title: "Minitoring".into(), description: description.into(), ..Default::default() }
    }
    fn menu(&self) -> Vec<MenuItem<Self>> {
        let (s, w) = (&self.state, Words::of(self.state.language));
        let mut m = vec![
            check(with_key(w.show_overlay, &s.keys[0]), s.visible, Command::Toggle),
            MenuItem::Separator,
            head(with_key(w.view, &s.keys[1])),
            choice(View::ALL.map(|v| w.view(v)), s.view as usize, |i| Command::View(View::ALL[i])),
            MenuItem::Separator,
            head(with_key(w.position, &s.keys[2])),
            choice(Place::ALL.map(|p| w.place(p)), s.place as usize, |i| Command::Place(Place::ALL[i])),
            MenuItem::Separator,
        ];
        if let Some((name, game)) = &s.app {
            m.push(check(fill(w.is_a_game, &[&plain(name)]), *game, Command::ToggleGame));
            m.push(MenuItem::Separator);
        }
        m.push(entry(w.settings_menu, Command::Settings));
        m.push(entry(w.quit, Command::Quit));
        m
    }
}

/// The pictures in an .ico file, the way the tray wants them. The largest is of no use there.
fn icons(ico: &[u8]) -> Vec<Icon> {
    let number = |at: usize| ico.get(at..at + 4).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let count = ico.get(4).copied().unwrap_or(0) as usize;
    let pictures = (0..count).filter_map(|i| ico.get(number(18 + i * 16)..)?.get(..number(14 + i * 16)));
    pictures.filter_map(argb).filter(|i| i.width <= 64).collect()
}
fn argb(png: &[u8]) -> Option<Icon> {
    let mut r = png::Decoder::new(std::io::Cursor::new(png)).read_info().ok()?;
    let mut px = vec![0; r.output_buffer_size()?];
    let info = r.next_frame(&mut px).ok()?;
    if (info.color_type, info.bit_depth) != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return None;
    }
    px.as_chunks_mut::<4>().0.iter_mut().for_each(|p| p.rotate_right(1));
    Some(Icon { width: info.width as i32, height: info.height as i32, data: px })
}

pub struct Tray {
    handle: Handle<Item>,
    state: State,
    commands: Receiver<Command>,
    bell: UnixStream,
}
impl Tray {
    /// The icon may come later: the overlay can start before the panel does.
    pub fn new(cfg: &Config) -> Result<Self, Box<dyn std::error::Error>> {
        let (out, commands) = channel();
        let (bell, ring) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ring.set_nonblocking(true)?;
        let state = State::new(cfg, None);
        let on = icons(include_bytes!("../../../assets/minitoring.ico"));
        let off = icons(include_bytes!("../../../assets/minitoring-off.ico"));
        let item = Item { state: state.clone(), on, off, out, bell: ring };
        Ok(Self { handle: item.assume_sni_available(true).spawn()?, state, commands, bell })
    }
    pub fn fd(&self) -> i32 {
        self.bell.as_raw_fd()
    }
    /// What was chosen in the menu since the last time.
    pub fn chosen(&mut self) -> Vec<Command> {
        while self.bell.read(&mut [0; 16]).is_ok_and(|n| n > 0) {}
        self.commands.try_iter().collect()
    }
    /// Shows the settings as they are now.
    pub fn update(&mut self, cfg: &Config, app: Option<(String, bool)>) {
        let new = State::new(cfg, app);
        if new != self.state {
            self.state = new.clone();
            self.handle.update(|t| t.state = new);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ksni::Tray as _;
    use minitoring_core::words::Language;

    #[test]
    fn both_icons_can_be_read() {
        for ico in [&include_bytes!("../../../assets/minitoring.ico")[..], include_bytes!("../../../assets/minitoring-off.ico")] {
            let all = icons(ico);
            assert_eq!(all.iter().map(|i| i.width).collect::<Vec<_>>(), [16, 20, 24, 32, 48, 64]);
            assert!(all.iter().all(|i| i.data.len() == (i.width * i.height * 4) as usize));
        }
        assert!(icons(&[]).is_empty() && icons(&[0, 0, 1, 0, 9, 0, 1]).is_empty());
    }
    #[test]
    fn menu_follows_the_settings_and_answers() {
        let (out, commands) = channel();
        let (bell, _ring) = UnixStream::pair().unwrap();
        let cfg = Config { view: View::Graph, language: Language::En, ..Config::default() };
        let state = State::new(&cfg, Some(("my_game.exe".into(), true)));
        let mut item = Item { state, on: vec![], off: vec![], out, bell };
        let mut checks = Vec::new();
        for m in item.menu() {
            match m {
                MenuItem::Checkmark(c) => {
                    checks.push((c.label.clone(), c.checked));
                    (c.activate)(&mut item, None);
                }
                MenuItem::RadioGroup(r) => (r.select)(&mut item, r.selected, None),
                _ => {}
            }
        }
        let expected = [("Show overlay (F6)", true), ("my__game.exe is a game", true)];
        assert_eq!(checks, expected.map(|(t, on)| (t.to_string(), on)));
        let chosen: Vec<_> = commands.try_iter().collect();
        let place = Command::Place(Place::Left);
        assert_eq!(chosen, [Command::Toggle, Command::View(View::Graph), place, Command::ToggleGame]);
        // the same menu in Russian
        item.state = State::new(&Config { language: Language::Ru, ..cfg }, None);
        let first = item.menu().into_iter().find_map(|m| if let MenuItem::Checkmark(c) = m { Some(c.label) } else { None });
        assert_eq!(first.as_deref(), Some("Показывать оверлей (F6)"));
        assert_eq!(item.tool_tip().description, "Оверлей появляется в играх");
    }
}
