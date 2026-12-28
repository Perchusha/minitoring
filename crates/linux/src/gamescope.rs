//! Frame times from gamescope, the compositor of SteamOS' game mode. It tells anyone who asks how long
//! the newest frame of a game took. One question gets one answer, so the next is asked right away.
use std::{
    collections::HashSet,
    error::Error,
    os::fd::{AsFd, AsRawFd},
    os::unix::net::UnixStream,
    path::PathBuf,
};
use wayland_client::{protocol::wl_registry, Connection, Dispatch, EventQueue, Proxy, QueueHandle};

mod protocol {
    #![allow(clippy::all, dead_code, non_camel_case_types, non_upper_case_globals, unused)]
    use wayland_client;
    pub mod __interfaces {
        use wayland_backend;
        wayland_scanner::generate_interfaces!("protocol/gamescope-control.xml");
    }
    use self::__interfaces::*;
    wayland_scanner::generate_client_code!("protocol/gamescope-control.xml");
}
use protocol::gamescope_control::{Event, GamescopeControl};

#[derive(Default)]
struct State {
    control: Option<GamescopeControl>,
    app: u32,
    asked: HashSet<u32>,
    frames: Vec<f32>,
}
impl State {
    fn ask(&mut self) {
        let Some(c) = self.control.as_ref().filter(|_| self.app != 0) else { return };
        if self.asked.insert(self.app) {
            c.request_app_performance_stats(self.app);
        }
    }
}
impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(s: &mut Self, reg: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, q: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            if interface == GamescopeControl::interface().name && version >= 6 {
                s.control = Some(reg.bind(name, 6, q, ()));
            }
        }
    }
}
impl Dispatch<GamescopeControl, ()> for State {
    fn event(s: &mut Self, _: &GamescopeControl, e: Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let Event::AppPerformanceStats { app_id, frametime_ns_lo, frametime_ns_hi } = e {
            s.asked.remove(&app_id);
            if app_id == s.app {
                s.frames.push((((frametime_ns_hi as u64) << 32 | frametime_ns_lo as u64) as f64 / 1e6) as f32);
                s.ask();
            }
        }
    }
}

pub struct Gamescope {
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
}
impl Gamescope {
    /// `None` if gamescope isn't running. The environment can still name one that has ended.
    pub fn connect() -> Option<Result<Self, Box<dyn Error>>> {
        let name = std::env::var_os("GAMESCOPE_WAYLAND_DISPLAY")?;
        let path = PathBuf::from(std::env::var_os("XDG_RUNTIME_DIR")?).join(name);
        Some(Self::start(UnixStream::connect(path).ok()?))
    }
    fn start(socket: UnixStream) -> Result<Self, Box<dyn Error>> {
        let conn = Connection::from_socket(socket)?;
        let mut queue = conn.new_event_queue();
        conn.display().get_registry(&queue.handle(), ());
        let mut state = State::default();
        queue.roundtrip(&mut state)?;
        Ok(Self { conn, queue, state })
    }
    pub fn counts_frames(&self) -> bool {
        self.state.control.is_some()
    }
    pub fn fd(&self) -> i32 {
        self.conn.as_fd().as_raw_fd()
    }
    /// Whose frames to count; 0 for nobody's.
    pub fn follow(&mut self, app: u32) {
        if self.state.app != app {
            self.state.app = app;
            self.state.frames.clear();
        }
        self.state.ask();
        let _ = self.conn.flush();
    }
    /// Frame times in ms that came in since the last call.
    pub fn frames(&mut self) -> Result<Vec<f32>, Box<dyn Error>> {
        self.queue.dispatch_pending(&mut self.state)?;
        if let Some(guard) = self.queue.prepare_read() {
            match guard.read() {
                Err(wayland_client::backend::WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                r => drop(r?),
            }
        }
        self.queue.dispatch_pending(&mut self.state)?;
        self.conn.flush()?;
        Ok(std::mem::take(&mut self.state.frames))
    }
}
