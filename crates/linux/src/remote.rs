//! What the settings window asks X, and what it tells the overlay.
use crate::{
    games,
    x11::{keysym, modifiers, Atoms, Error},
};
use minitoring_core::{
    games::{Kind, Rule},
    hotkey::*,
};
use x11rb::{
    connection::Connection,
    protocol::{
        res::{self, ConnectionExt as _},
        xproto::*,
    },
    resource_manager,
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub enum Pressed {
    Nothing,
    Cancel,
    Key(Hotkey),
    Unknown,
}

pub struct Remote {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
}
impl Remote {
    pub fn connect() -> Result<Self, Error> {
        let (conn, screen) = x11rb::connect(None)?;
        let atoms = Atoms::new(&conn)?.reply()?;
        conn.res_query_version(1, 2)?.reply()?;
        let root = conn.setup().roots[screen].root;
        Ok(Self { conn, root, atoms })
    }

    fn tell(&self, message: Atom, value: u32) -> Result<(), Error> {
        let overlay = self.conn.get_selection_owner(self.atoms._MINITORING)?.reply()?.owner;
        if overlay != x11rb::NONE {
            let e = ClientMessageEvent::new(32, overlay, message, [value, 0, 0, 0, 0]);
            self.conn.send_event(false, overlay, EventMask::NO_EVENT, e)?;
            self.conn.sync()?;
        }
        Ok(())
    }
    pub fn tell_reload(&self) -> Result<(), Error> {
        self.tell(self.atoms._MINITORING_RELOAD, 0)
    }
    /// Lets the overlay let go of its hotkeys while a new one is being picked, or take them back.
    pub fn pause_keys(&self, on: bool) -> Result<(), Error> {
        self.tell(self.atoms._MINITORING_PAUSE_KEYS, on as u32)
    }

    fn numbers(&self, w: Window, a: Atom) -> Result<Vec<u32>, Error> {
        let r = self.conn.get_property(false, w, a, AtomEnum::ANY, 0, 4096)?.reply()?;
        let n = r.value32().map(|v| v.collect());
        Ok(n.unwrap_or_default())
    }
    /// What the window calls itself.
    fn title(&self, w: Window) -> Option<String> {
        let name = self.conn.get_property(false, w, self.atoms._NET_WM_NAME, AtomEnum::ANY, 0, 256).ok()?.reply().ok()?;
        String::from_utf8(name.value).ok().map(|t| t.trim().to_string()).filter(|t| !t.is_empty())
    }
    /// Programs that have a window open now, what they are, and for games the name on their window:
    /// that of another program is often the page or the file that is open in it.
    pub fn programs(&self, rules: &[Rule]) -> Result<Vec<(String, Kind, Option<String>)>, Error> {
        let mut out: Vec<(String, Kind, Option<String>)> = Vec::new();
        for w in self.numbers(self.root, self.atoms._NET_CLIENT_LIST)? {
            let spec = res::ClientIdSpec { client: w, mask: res::ClientIdMask::LOCAL_CLIENT_PID };
            // windows can go away in between
            let Ok(r) = self.conn.res_query_client_ids(&[spec])?.reply() else { continue };
            let Some(pid) = r.ids.first().and_then(|i| i.value.first()) else { continue };
            let (path, kind) = games::of_process(*pid, rules);
            if *pid != std::process::id() && !path.is_empty() && !out.iter().any(|p| p.0 == path) {
                let title = if kind == Kind::Game { self.title(w) } else { None };
                out.push((path, kind, title));
            }
        }
        Ok(out)
    }
    /// Brings the window with this title to the front, if there is one.
    pub fn focus(&self, title: &str) -> Result<bool, Error> {
        for w in self.numbers(self.root, self.atoms._NET_CLIENT_LIST)? {
            let Ok(name) = self.conn.get_property(false, w, self.atoms._NET_WM_NAME, AtomEnum::ANY, 0, 256)?.reply() else { continue };
            if name.value == title.as_bytes() {
                // 2: the person asked for it, so the window manager doesn't hold it back
                let e = ClientMessageEvent::new(32, w, self.atoms._NET_ACTIVE_WINDOW, [2, x11rb::CURRENT_TIME, 0, 0, 0]);
                let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
                self.conn.send_event(false, self.root, mask, e)?;
                self.conn.sync()?;
                return Ok(true);
            }
        }
        Ok(false)
    }
    /// Width of the whole screen in its own pixels: a line of the overlay can't be wider than that.
    pub fn screen_width(&self) -> Result<u32, Error> {
        Ok(self.conn.get_geometry(self.root)?.reply()?.width as u32)
    }
    /// Height that is free of panels, in the units the window library uses.
    pub fn work_height(&self) -> Result<f32, Error> {
        let area = self.numbers(self.root, self.atoms._NET_WORKAREA)?;
        let whole = self.conn.get_geometry(self.root)?.reply()?.height as u32;
        let dpi = resource_manager::new_from_default(&self.conn)?.get_value::<f32>("Xft.dpi", "")?.unwrap_or(96.0);
        Ok(area.get(3).copied().filter(|h| *h > 0).unwrap_or(whole) as f32 / (dpi / 96.0).max(1.0))
    }

    /// What is held down right now. Asked directly, because a key that is already someone's hotkey
    /// never arrives as an ordinary key press.
    pub fn pressed(&self) -> Result<Pressed, Error> {
        let held = self.conn.query_keymap()?.reply()?.keys;
        let s = self.conn.setup();
        let map = self.conn.get_keyboard_mapping(s.min_keycode, s.max_keycode - s.min_keycode + 1)?.reply()?;
        let per = (map.keysyms_per_keycode as usize).max(1);
        let down = |i: &usize| {
            let code = i + s.min_keycode as usize;
            held[code / 8] & 1 << (code % 8) != 0
        };
        let codes = map.keysyms.chunks(per).enumerate().filter(|(i, _)| down(i)).map(|(_, syms)| syms);
        Ok(combination(codes))
    }
    /// Tries the combination for a moment: X refuses one that another program holds.
    pub fn is_free(&self, h: Hotkey) -> Result<bool, Error> {
        let Some(sym) = keysym(h.vk) else { return Ok(false) };
        let s = self.conn.setup();
        let map = self.conn.get_keyboard_mapping(s.min_keycode, s.max_keycode - s.min_keycode + 1)?.reply()?;
        let per = (map.keysyms_per_keycode as usize).max(1);
        let Some(i) = map.keysyms.chunks(per).position(|c| c.contains(&sym)) else { return Ok(false) };
        let (code, mods) = (s.min_keycode + i as u8, modifiers(h.mods));
        let free = self.conn.grab_key(false, self.root, mods, code, GrabMode::ASYNC, GrabMode::ASYNC)?.check().is_ok();
        self.conn.ungrab_key(code, self.root, mods)?.check()?;
        Ok(free)
    }
}

/// What the held keys mean together. Each comes with everything it can type.
fn combination<'a>(held: impl Iterator<Item = &'a [Keysym]>) -> Pressed {
    let (mut mods, mut key) = (0, None);
    for syms in held {
        let bit = syms.iter().find_map(|s| match s {
            0xFFE1 | 0xFFE2 => Some(SHIFT),
            0xFFE3 | 0xFFE4 => Some(CTRL),
            0xFFE7..=0xFFEA | 0xFE03 => Some(ALT),
            0xFFEB | 0xFFEC => Some(WIN),
            _ => None,
        });
        match bit {
            Some(b) => mods |= b,
            None if syms.contains(&0xFF1B) => return Pressed::Cancel,
            None => {
                let vk = |s: &Keysym| (1..=0xFEu16).find(|vk| key_name(*vk).is_some() && keysym(*vk) == Some(*s));
                key = key.or(Some(syms.iter().find_map(vk)));
            }
        }
    }
    match key {
        None => Pressed::Nothing,
        Some(Some(vk)) => Pressed::Key(Hotkey::new(mods, vk)),
        Some(None) => Pressed::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn text(held: &[&[Keysym]]) -> String {
        match combination(held.iter().copied()) {
            Pressed::Nothing => "nothing".into(),
            Pressed::Cancel => "cancel".into(),
            Pressed::Unknown => "unknown".into(),
            Pressed::Key(h) => h.to_string(),
        }
    }
    #[test]
    fn held_keys_become_a_hotkey() {
        const SHIFT_L: &[Keysym] = &[0xFFE1];
        const CTRL_R: &[Keysym] = &[0xFFE4];
        assert_eq!(text(&[]), "nothing");
        assert_eq!(text(&[SHIFT_L]), "nothing", "waits for the key itself");
        assert_eq!(text(&[&[0xFFC3]]), "F6");
        assert_eq!(text(&[SHIFT_L, &[0x6D, 0x4D, 0x6CD]]), "Shift+M", "also with a second layout");
        assert_eq!(text(&[&[0xFF95, 0xFFB7], CTRL_R]), "Ctrl+Num7");
        assert_eq!(text(&[&[0xFFE9, 0xFFE7], &[0x2C, 0x3C]]), "Alt+,");
        assert_eq!(text(&[&[0x1008FF13]]), "unknown", "a volume key");
        assert_eq!(text(&[CTRL_R, &[0xFF1B]]), "cancel");
    }
}
