//! What X knows: the overlay's window, the game's window with its frames, and the hotkeys.
//! Games run on X in both modes of SteamOS, on the desktop through Xwayland.
use minitoring_core::{
    config::Hotkeys,
    hotkey::{self, Hotkey},
    overlay::Rect,
};
use std::{
    collections::HashMap,
    os::fd::AsRawFd,
    time::{Duration, Instant},
};
use x11rb::{
    connection::Connection,
    errors::ReplyError,
    protocol::{
        present,
        present::ConnectionExt as _,
        randr::ConnectionExt as _,
        res,
        res::ConnectionExt as _,
        shape,
        xfixes::ConnectionExt as _,
        xinput::{self, ConnectionExt as _, Device, KeyEventFlags, XIEventMask},
        xproto::*,
        Event,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub type Error = Box<dyn std::error::Error>;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        // the overlay owns the first one, so that the settings window can find it
        _MINITORING,
        _MINITORING_PAUSE_KEYS,
        _MINITORING_RELOAD,
        _NET_ACTIVE_WINDOW,
        _NET_CLIENT_LIST,
        _NET_WM_NAME,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_NOTIFICATION,
        _NET_WORKAREA,
        UTF8_STRING,
        GAMESCOPE_EXTERNAL_OVERLAY,
        GAMESCOPE_NO_FOCUS,
        GAMESCOPE_FOCUSED_APP,
        GAMESCOPE_FOCUSED_APP_GFX,
        GAMESCOPE_FOCUSED_WINDOW,
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Toggle,
    NextView,
    NextPlace,
}

/// The overlay's window.
#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Hidden,
    Shown,
    /// Still open, but with nothing in it.
    Wiped(Instant),
}
/// Many frames, also on a slow screen.
const WIPE: Duration = Duration::from_millis(500);

/// What the settings window says.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Message {
    Reload,
    PauseKeys(bool),
}

/// A frame that a window has shown, `t` in seconds on the monotonic clock.
pub struct Frame {
    /// The top-level window of the game.
    pub game: Window,
    /// The window that was drawn into: the same one, or one inside it.
    pub source: Window,
    pub t: f64,
}

pub struct X {
    conn: RustConnection,
    root: Window,
    atoms: Atoms,
    overlay: Window,
    gc: Gcontext,
    state: State,
    gamescope: bool,
    /// Where the picture is on the screen.
    area: Rect,
    /// How large the window is.
    size: (i32, i32),
    /// In gamescope: the part of the window where the picture was before, and still is.
    stale: Option<Rect>,
    /// Windows whose frames are counted: the event id and the game's top-level window.
    counted: HashMap<Window, (u32, Window)>,
    /// Came in with the last events.
    pub messages: Vec<Message>,
}

impl X {
    pub fn connect(gamescope: bool) -> Result<Self, Error> {
        let (conn, screen) = x11rb::connect(None)?;
        let atoms = Atoms::new(&conn)?.reply()?;
        // each of these has to be greeted before use
        conn.present_query_version(1, 0)?.reply()?;
        conn.xfixes_query_version(5, 0)?.reply()?;
        conn.res_query_version(1, 2)?.reply()?;
        let s = &conn.setup().roots[screen];
        let root = s.root;
        let depth = s.allowed_depths.iter().find(|d| d.depth == 32);
        let visual = depth.and_then(|d| d.visuals.iter().find(|v| v.class == VisualClass::TRUE_COLOR)).ok_or("no transparent windows")?;
        let colormap = conn.generate_id()?;
        conn.create_colormap(ColormapAlloc::NONE, colormap, root, visual.visual_id)?;
        let overlay = conn.generate_id()?;
        let look = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .bit_gravity(Gravity::NORTH_WEST)
            .override_redirect(1) // the window manager leaves it alone and keeps it above everything
            .colormap(colormap);
        conn.create_window(32, overlay, root, 0, 0, 1, 1, 0, WindowClass::INPUT_OUTPUT, visual.visual_id, &look)?;
        conn.change_property8(PropMode::REPLACE, overlay, atoms._NET_WM_NAME, atoms.UTF8_STRING, b"Minitoring")?;
        conn.change_property8(PropMode::REPLACE, overlay, AtomEnum::WM_CLASS, AtomEnum::STRING, b"minitoring\0Minitoring\0")?;
        conn.change_property32(
            PropMode::REPLACE,
            overlay,
            atoms._NET_WM_WINDOW_TYPE,
            AtomEnum::ATOM,
            &[atoms._NET_WM_WINDOW_TYPE_NOTIFICATION],
        )?;
        if gamescope {
            for a in [atoms.GAMESCOPE_EXTERNAL_OVERLAY, atoms.GAMESCOPE_NO_FOCUS] {
                conn.change_property32(PropMode::REPLACE, overlay, a, AtomEnum::CARDINAL, &[1])?;
            }
        }
        conn.set_selection_owner(overlay, atoms._MINITORING, x11rb::CURRENT_TIME)?;
        // clicks go through it
        let nothing = conn.generate_id()?;
        conn.xfixes_create_region(nothing, &[])?;
        conn.xfixes_set_window_shape_region(overlay, shape::SK::INPUT, 0, 0, nothing)?;
        conn.xfixes_destroy_region(nothing)?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, overlay, &CreateGCAux::new())?;
        // says at once when another window becomes the active one
        conn.change_window_attributes(root, &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE))?;
        conn.sync()?;
        let area = Rect { x: 0, y: 0, w: 0, h: 0 };
        let (state, size, counted, messages) = (State::Hidden, (1, 1), HashMap::new(), Vec::new());
        Ok(Self { conn, root, atoms, overlay, gc, state, gamescope, area, size, stale: None, counted, messages })
    }
    pub fn fd(&self) -> i32 {
        self.conn.stream().as_raw_fd()
    }

    // ---- where to be

    fn number(&self, w: Window, a: Atom) -> Result<Option<u32>, Error> {
        let r = self.conn.get_property(false, w, a, AtomEnum::ANY, 0, 1)?.reply()?;
        let n = r.value32().and_then(|mut v| v.next());
        Ok(n)
    }
    /// What gamescope shows now and what the keyboard and controllers go to, by their Steam numbers; 0 is
    /// something without a number. They differ while a menu of Steam is open over a game.
    pub fn gamescope_apps(&self) -> Result<(u32, u32), Error> {
        let a = &self.atoms;
        let shown = self.app(a.GAMESCOPE_FOCUSED_APP_GFX)?;
        let used = self.app(a.GAMESCOPE_FOCUSED_APP)?;
        Ok(match (shown, used) {
            // gamescope started without Steam doesn't tell either, so there the window is the number
            (None, None) => {
                let w = self.number(self.root, a.GAMESCOPE_FOCUSED_WINDOW)?.unwrap_or(0);
                (w, w)
            }
            (shown, used) => (shown.or(used).unwrap_or(0), used.or(shown).unwrap_or(0)),
        })
    }
    /// With Steam the property is always there, but empty for windows without a number, such as Steam's own
    /// while it starts.
    fn app(&self, a: Atom) -> Result<Option<u32>, Error> {
        let r = self.conn.get_property(false, self.root, a, AtomEnum::ANY, 0, 1)?.reply()?;
        let n = r.value32().and_then(|mut v| v.next()).unwrap_or(0);
        Ok((r.type_ != x11rb::NONE).then_some(n))
    }
    /// The X window with the keyboard; `None` while a Wayland program has it.
    pub fn active(&self) -> Result<Option<Window>, Error> {
        Ok(self.number(self.root, self.atoms._NET_ACTIVE_WINDOW)?.filter(|w| *w != 0))
    }
    pub fn pid(&self, w: Window) -> Option<u32> {
        let spec = res::ClientIdSpec { client: w, mask: res::ClientIdMask::LOCAL_CLIENT_PID };
        let r = self.conn.res_query_client_ids(&[spec]).ok()?.reply().ok()?;
        r.ids.first()?.value.first().copied()
    }
    /// The whole screen in gamescope. X itself can have another size there than the real screen, but mangoapp,
    /// the overlay of SteamOS, always runs in game mode and is told the real one.
    pub fn screen(&self) -> Result<Rect, Error> {
        let mut size = self.conn.get_geometry(self.root)?.reply()?;
        for w in self.conn.query_tree(self.root)?.reply()?.children {
            // windows can go away in between
            if w == self.overlay || !matches!(self.number(w, self.atoms.GAMESCOPE_EXTERNAL_OVERLAY), Ok(Some(1))) {
                continue;
            }
            match self.conn.get_geometry(w)?.reply() {
                Ok(g) if g.width >= 640 && g.height >= 360 => size = g,
                _ => {}
            }
        }
        Ok(Rect { x: 0, y: 0, w: size.width as i32, h: size.height as i32 })
    }
    pub fn monitors(&self) -> Result<Vec<Rect>, Error> {
        let mut m = self.conn.randr_get_monitors(self.root, true)?.reply()?.monitors;
        m.sort_by_key(|m| !m.primary);
        Ok(m.iter().map(|m| Rect { x: m.x as i32, y: m.y as i32, w: m.width as i32, h: m.height as i32 }).collect())
    }
    pub fn window_area(&self, w: Window) -> Option<Rect> {
        let g = self.conn.get_geometry(w).ok()?.reply().ok()?;
        let at = self.conn.translate_coordinates(w, self.root, 0, 0).ok()?.reply().ok()?;
        Some(Rect { x: at.dst_x as i32, y: at.dst_y as i32, w: g.width as i32, h: g.height as i32 })
    }
    /// Display scaling, which desktops tell X programs as a font resolution.
    pub fn desktop_scale(&self) -> f32 {
        let read = || -> Result<Option<f32>, Error> {
            let r = self.conn.get_property(false, self.root, AtomEnum::RESOURCE_MANAGER, AtomEnum::STRING, 0, 65536)?.reply()?;
            let s = String::from_utf8_lossy(&r.value).into_owned();
            Ok(s.lines().find_map(|l| l.strip_prefix("Xft.dpi:")?.trim().parse().ok()))
        };
        (read().ok().flatten().unwrap_or(96.0) / 96.0).clamp(1.0, 4.0)
    }

    // ---- frames

    /// Counts the frames of this window and of those inside it, from now on. X reports every picture that
    /// a window has shown to anyone who asks, so the game itself is not touched.
    pub fn count_frames(&mut self, game: Window) -> Result<(), Error> {
        let mut found = vec![(game, 0)];
        let mut i = 0;
        while i < found.len() && found.len() < 64 {
            let (w, depth) = found[i];
            i += 1;
            if depth < 4 {
                if let Ok(t) = self.conn.query_tree(w)?.reply() {
                    found.extend(t.children.into_iter().map(|c| (c, depth + 1)));
                }
            }
        }
        for (w, _) in found {
            if !self.counted.contains_key(&w) {
                let eid = self.conn.generate_id()?;
                if self.conn.present_select_input(eid, w, present::EventMask::COMPLETE_NOTIFY)?.check().is_ok() {
                    self.counted.insert(w, (eid, game));
                }
            }
        }
        // forget the windows that are gone
        let gone: Vec<Window> = self.counted.keys().copied().filter(|w| !self.exists(*w)).collect();
        for w in gone {
            self.counted.remove(&w);
        }
        Ok(())
    }
    fn exists(&self, w: Window) -> bool {
        self.conn.get_geometry(w).ok().is_some_and(|c| c.reply().is_ok())
    }
    pub fn is_counting(&self) -> bool {
        !self.counted.is_empty()
    }
    pub fn games(&self) -> Vec<Window> {
        self.counted.values().map(|c| c.1).collect()
    }
    pub fn stop_counting(&mut self) -> Result<(), Error> {
        for (w, (eid, _)) in std::mem::take(&mut self.counted) {
            self.conn.present_select_input(eid, w, present::EventMask::NO_EVENT)?.ignore_error();
        }
        Ok(self.conn.flush()?)
    }

    // ---- what happened

    /// Everything that came in. Returns true if another window may be the active one now.
    pub fn events(&mut self, frames: &mut Vec<Frame>, now: f64) -> Result<bool, Error> {
        let mut moved = false;
        while let Some(e) = self.conn.poll_for_event()? {
            match e {
                Event::PresentCompleteNotify(e) if e.kind == present::CompleteKind::PIXMAP => {
                    if let Some((_, game)) = self.counted.get(&e.window) {
                        let t = e.ust as f64 / 1e6;
                        // some drivers leave the time out
                        let t = if (now - 5.0..now + 1.0).contains(&t) { t } else { now };
                        frames.push(Frame { game: *game, source: e.window, t });
                    }
                }
                Event::ClientMessage(e) if e.type_ == self.atoms._MINITORING_RELOAD => self.messages.push(Message::Reload),
                Event::ClientMessage(e) if e.type_ == self.atoms._MINITORING_PAUSE_KEYS => {
                    self.messages.push(Message::PauseKeys(e.data.as_data32()[0] != 0));
                }
                Event::PropertyNotify(e) => {
                    let a = &self.atoms;
                    moved |= [a._NET_ACTIVE_WINDOW, a.GAMESCOPE_FOCUSED_APP, a.GAMESCOPE_FOCUSED_APP_GFX, a.GAMESCOPE_FOCUSED_WINDOW]
                        .contains(&e.atom);
                }
                _ => {}
            }
        }
        Ok(moved)
    }

    // ---- the overlay

    /// Gamescope draws the window from the corner of the screen, wherever it is. So there the window begins
    /// in the corner, and the way to the picture is an empty part of it.
    fn margin(&self) -> (i32, i32) {
        if self.gamescope {
            (self.area.x, self.area.y)
        } else {
            (0, 0)
        }
    }
    /// Puts pixels at `r` inside the picture.
    pub fn draw(&self, r: Rect, px: &[u32]) -> Result<(), Error> {
        let bytes: Vec<u8> = px.iter().flat_map(|p| p.to_ne_bytes()).collect();
        let (mx, my) = self.margin();
        let (x, y) = ((r.x + mx) as i16, (r.y + my) as i16);
        self.conn.put_image(ImageFormat::Z_PIXMAP, self.overlay, self.gc, r.w as u16, r.h as u16, x, y, 0, 32, &bytes)?;
        Ok(self.conn.flush()?)
    }
    /// Puts the whole picture. In gamescope the same request wipes what the picture has left where it
    /// was before: a window that is seen between a wipe and a picture gives an empty frame.
    pub fn draw_all(&mut self, px: &[u32]) -> Result<(), Error> {
        let (mx, my) = self.margin();
        let new = Rect { x: mx, y: my, w: self.area.w, h: self.area.h };
        let Some(old) = self.stale.take() else { return self.draw(Rect { x: 0, y: 0, ..new }, px) };
        // one picture over both places, with nothing around the new one
        let (x, y) = (old.x.min(new.x), old.y.min(new.y));
        let (w, h) = ((old.x + old.w).max(new.x + new.w) - x, (old.y + old.h).max(new.y + new.h) - y);
        let mut all = vec![0; (w * h) as usize];
        for (row, line) in px.chunks_exact(new.w as usize).enumerate() {
            let at = ((new.y - y) as usize + row) * w as usize + (new.x - x) as usize;
            all[at..at + line.len()].copy_from_slice(line);
        }
        self.draw(Rect { x: x - mx, y: y - my, w, h }, &all)
    }
    /// Returns true if the picture has to be drawn again, with `draw_all`.
    pub fn place(&mut self, r: Rect) -> Result<bool, Error> {
        if r == self.area {
            return Ok(false);
        }
        if self.gamescope && self.state == State::Shown {
            let (x, y) = self.margin();
            let (old, s) = (Rect { x, y, w: self.area.w, h: self.area.h }, self.stale.unwrap_or(Rect { x, y, w: 0, h: 0 }));
            let (x, y) = (old.x.min(s.x), old.y.min(s.y));
            self.stale = Some(Rect { x, y, w: (old.x + old.w).max(s.x + s.w) - x, h: (old.y + old.h).max(s.y + s.h) - y });
        }
        self.area = r;
        let (mx, my) = self.margin();
        // in gamescope the window only grows. A picture on its way somewhere would ask for another size
        // at every step, and what is left over of the window is as empty as the way from the corner
        self.size = if self.gamescope { (self.size.0.max(r.w + mx), self.size.1.max(r.h + my)) } else { (r.w, r.h) };
        let size = ConfigureWindowAux::new().width(self.size.0 as u32).height(self.size.1 as u32);
        self.conn.configure_window(self.overlay, &size.x(r.x - mx).y(r.y - my).stack_mode(StackMode::ABOVE))?;
        Ok(self.gamescope)
    }
    /// Returns true if it was hidden before: the picture is gone then.
    pub fn show(&mut self) -> Result<bool, Error> {
        let before = std::mem::replace(&mut self.state, State::Shown);
        if before == State::Hidden {
            self.conn.map_window(self.overlay)?;
        }
        Ok(before != State::Shown)
    }
    /// Gamescope goes on showing the last picture of a window that has closed. So there the picture is wiped
    /// first, and the window closes at a later call, when gamescope has surely seen that.
    pub fn hide(&mut self) -> Result<(), Error> {
        match self.state {
            State::Shown if self.gamescope => {
                self.conn.clear_area(false, self.overlay, 0, 0, 0, 0)?;
                (self.state, self.stale) = (State::Wiped(Instant::now()), None);
            }
            State::Wiped(t) if t.elapsed() < WIPE => return Ok(()),
            State::Hidden => return Ok(()),
            _ => {
                self.conn.unmap_window(self.overlay)?;
                self.state = State::Hidden;
            }
        }
        Ok(self.conn.flush()?)
    }
}

/// The hotkeys on one X server.
pub struct Keys {
    conn: RustConnection,
    root: Window,
    taken: Vec<(Keycode, ModMask, Action)>,
}
impl Keys {
    /// One for every X server with programs. Gamescope has a second one that the games run on.
    pub fn connect(gamescope: bool) -> Result<Vec<Self>, Error> {
        let mut out = vec![Self::on(None)?];
        let first = std::env::var("DISPLAY").ok().and_then(|d| d.trim_start_matches(':').split('.').next()?.parse::<u32>().ok());
        if let Some(n) = first.filter(|_| gamescope) {
            let own = out[0].gamescope_pid()?;
            // usually the next number, unless another gamescope was starting at the same moment
            let others = (n + 1..n + 5).filter_map(|n| Self::on(Some(&format!(":{n}"))).ok());
            out.extend(others.filter(|k| own.is_some() && k.gamescope_pid().is_ok_and(|p| p == own)));
        }
        Ok(out)
    }
    /// Is this X server, the one the overlay goes to, inside gamescope?
    pub fn in_gamescope() -> Result<bool, Error> {
        Ok(Self::on(None)?.gamescope_pid()?.is_some())
    }
    fn on(display: Option<&str>) -> Result<Self, Error> {
        let (conn, screen) = x11rb::connect(display)?;
        let root = conn.setup().roots[screen].root;
        conn.xinput_xi_query_version(2, 2)?.reply()?; // from 2.1 on, grabs don't stop raw events
        let raw = xinput::EventMask { deviceid: Device::ALL_MASTER.into(), mask: vec![XIEventMask::RAW_KEY_PRESS] };
        conn.xinput_xi_select_events(root, &[raw])?.check()?;
        Ok(Self { conn, root, taken: Vec::new() })
    }
    /// Which gamescope this X server belongs to.
    fn gamescope_pid(&self) -> Result<Option<u32>, Error> {
        let a = self.conn.intern_atom(false, b"GAMESCOPE_PID")?.reply()?.atom;
        let r = self.conn.get_property(false, self.root, a, AtomEnum::ANY, 0, 1)?.reply()?;
        let pid = r.value32().and_then(|mut v| v.next());
        Ok(pid)
    }
    pub fn fd(&self) -> i32 {
        self.conn.stream().as_raw_fd()
    }
    fn keycode(&self, vk: u16) -> Result<Option<Keycode>, Error> {
        let Some(sym) = keysym(vk) else { return Ok(None) };
        let s = self.conn.setup();
        let map = self.conn.get_keyboard_mapping(s.min_keycode, s.max_keycode - s.min_keycode + 1)?.reply()?;
        let per = (map.keysyms_per_keycode as usize).max(1);
        Ok(map.keysyms.chunks(per).position(|c| c.contains(&sym)).map(|i| s.min_keycode + i as u8))
    }
    pub fn release(&mut self) -> Result<(), Error> {
        for (code, mods, _) in std::mem::take(&mut self.taken) {
            self.conn.ungrab_key(code, self.root, mods)?.ignore_error();
        }
        Ok(self.conn.flush()?)
    }
    /// Takes the hotkeys, instead of the ones from before. Returns those that another program has.
    /// On a Wayland desktop X sees the keyboard only while an X program such as a game is active.
    pub fn set(&mut self, h: &Hotkeys) -> Result<Vec<Hotkey>, Error> {
        self.release()?;
        let mut busy = Vec::new();
        for (key, action) in [(h.toggle, Action::Toggle), (h.next_view, Action::NextView), (h.next_place, Action::NextPlace)] {
            let Some(code) = self.keycode(key.vk)? else { continue };
            let mods = modifiers(key.mods);
            // Caps Lock and Num Lock count as held keys
            for lock in [ModMask::default(), ModMask::LOCK, ModMask::M2, ModMask::LOCK | ModMask::M2] {
                let m = mods | lock;
                match self.conn.grab_key(false, self.root, m, code, GrabMode::ASYNC, GrabMode::ASYNC)?.check() {
                    Ok(()) => self.taken.push((code, m, action)),
                    Err(ReplyError::X11Error(_)) if busy.contains(&key) => {}
                    Err(ReplyError::X11Error(_)) => busy.push(key),
                    Err(e) => return Err(e.into()),
                }
            }
        }
        Ok(busy)
    }
    /// Raw events, because they come even when a game has grabbed the whole keyboard. Then X doesn't look at
    /// hotkeys at all. Taking the keys only keeps them away from the other programs.
    pub fn pressed(&self) -> Result<Vec<Action>, Error> {
        let mut out = Vec::new();
        while let Some(e) = self.conn.poll_for_event()? {
            if let Event::XinputRawKeyPress(e) = e {
                let of_key = |k: &&(Keycode, ModMask, Action)| u32::from(k.0) == e.detail;
                if e.flags.contains(KeyEventFlags::KEY_REPEAT) || !self.taken.iter().any(|k| of_key(&k)) {
                    continue;
                }
                let mods = u16::from(self.conn.query_pointer(self.root)?.reply()?.mask) & 0xFF;
                out.extend(self.taken.iter().filter(of_key).find(|k| u16::from(k.1) == mods).map(|k| k.2));
            }
        }
        Ok(out)
    }
}

pub fn modifiers(mods: u8) -> ModMask {
    let all = [(hotkey::SHIFT, ModMask::SHIFT), (hotkey::CTRL, ModMask::CONTROL), (hotkey::ALT, ModMask::M1), (hotkey::WIN, ModMask::M4)];
    all.iter().filter(|h| mods & h.0 != 0).fold(ModMask::default(), |m, h| m | h.1)
}
/// X names keys by what they type, the settings file by Windows' numbers.
pub fn keysym(vk: u16) -> Option<Keysym> {
    let vk = vk as u32;
    Some(match vk {
        0x30..=0x39 => vk,
        0x41..=0x5A => vk + 0x20,
        0x60..=0x69 => 0xFFB0 + vk - 0x60,
        0x70..=0x87 => 0xFFBE + vk - 0x70,
        0x20 => 0x20,
        0x08 | 0x09 | 0x0D | 0x13 => 0xFF00 + vk,
        0x14 => 0xFFE5,
        0x21 => 0xFF55,
        0x22 => 0xFF56,
        0x23 => 0xFF57,
        0x24 => 0xFF50,
        0x25..=0x28 => 0xFF51 + vk - 0x25,
        0x2C => 0xFF61,
        0x2D => 0xFF63,
        0x2E => 0xFFFF,
        0x6A | 0x6B | 0x6D | 0x6E | 0x6F => 0xFFAA + vk - 0x6A,
        0x90 => 0xFF7F,
        0x91 => 0xFF14,
        0xBA => ';' as u32,
        0xBB => '=' as u32,
        0xBC => ',' as u32,
        0xBD => '-' as u32,
        0xBE => '.' as u32,
        0xBF => '/' as u32,
        0xC0 => '`' as u32,
        0xDB => '[' as u32,
        0xDC => '\\' as u32,
        0xDD => ']' as u32,
        0xDE => '\'' as u32,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_key_of_the_settings_has_a_keysym() {
        for vk in (1..=0xFE).filter(|vk| hotkey::key_name(*vk).is_some()) {
            assert!(keysym(vk).is_some(), "{:?}", hotkey::key_name(vk));
        }
        assert_eq!((keysym(0x75), keysym(0x41), keysym(0x26)), (Some(0xFFC3), Some(0x61), Some(0xFF52)));
    }
}
