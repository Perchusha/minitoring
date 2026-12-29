//! The few places where the settings window talks to SteamOS and to the running overlay.
use crate::Described;
use minitoring_core::{
    games::{Kind, Rule},
    hotkey::Hotkey,
    ipc,
    words::Words,
};
pub use minitoring_linux::{
    remote::Pressed,
    system::{config_path, data_dir, language, test_dir},
};
use minitoring_linux::{remote::Remote, system};
use std::cell::OnceCell;

/// Without X there is no window either, so nothing here has to complain about it.
fn x<T>(f: impl FnOnce(&Remote) -> Result<T, Box<dyn std::error::Error>>) -> Option<T> {
    thread_local!(static X: OnceCell<Option<Remote>> = const { OnceCell::new() });
    X.with(|x| f(x.get_or_init(|| Remote::connect().ok()).as_ref()?).ok())
}

/// Windows looks for libraries in unsafe places, Linux doesn't.
pub fn harden() {}
/// Where the output of the overlay goes too, when it has started this.
pub fn log(s: &str) {
    eprintln!("minitoring: {s}");
}
pub fn autostart(w: &Words) -> &'static str {
    w.start_steamos
}
pub fn about_games(w: &Words) -> &'static str {
    w.about_steamos
}
/// What a reading needs when the overlay runs without the rights for it.
pub fn rights(w: &Words) -> &'static str {
    w.needs_root
}
/// The name of the link to the folder with the settings. The log is not there: it goes to the journal.
pub fn folder(w: &Words) -> &'static str {
    w.open_folder
}

/// Programs that have a window open now, what they are, and what the windows of games are called.
/// Only programs that use X, as games do.
pub fn programs(rules: &[Rule]) -> Vec<(String, Kind, Option<String>)> {
    // the tests draw the page without a screen
    if cfg!(test) {
        return Vec::new();
    }
    x(|x| x.programs(rules)).unwrap_or_default()
}
/// A file says nothing about its program here; the name comes from the window, see `programs`.
pub fn describe(_: &str) -> Described {
    Described::default()
}
pub fn tell_reload() {
    if !cfg!(test) {
        x(|x| x.tell_reload());
    }
}
pub fn pause_keys(on: bool) {
    x(|x| x.pause_keys(on));
}
/// If the window is already open, brings it to the front.
pub fn focus_existing() -> bool {
    x(|x| x.focus(ipc::SETTINGS_TITLE)).unwrap_or(false)
}
/// Is this the only settings window? Another one may be open or, after two quick clicks on the icon, still
/// on its way to the screen: that one is brought to the front, and this one has nothing to do.
/// `closing`: the other one is the old version, which an update is replacing right now.
pub fn is_only(closing: bool) -> bool {
    // a test copy has a folder of its own, so that it can run beside the real one
    let dir = test_dir().or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(Into::into)).unwrap_or_else(std::env::temp_dir);
    let Ok(f) = std::fs::File::create(dir.join("minitoring-settings.lock")) else { return true };
    for _ in 0..50 {
        if f.try_lock().is_ok() {
            std::mem::forget(f); // the lock is held for as long as the file stays open: until this program ends
            return true;
        }
        if !closing && focus_existing() {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    closing // an old version that never left is replaced all the same
}
pub fn work_height() -> f32 {
    x(|x| x.work_height()).unwrap_or(720.0)
}
/// Width of the screen in its own pixels, or 0 if X doesn't say.
pub fn screen_width() -> u32 {
    if cfg!(test) {
        return 1280;
    }
    x(|x| x.screen_width()).unwrap_or(0)
}
/// Opens a web page or a folder with the program the desktop has for it.
pub fn open(target: &str) {
    if !cfg!(test) {
        system::open(target);
    }
}
pub fn pressed() -> Pressed {
    x(|x| x.pressed()).unwrap_or(Pressed::Nothing)
}
pub fn is_free(h: Hotkey) -> bool {
    x(|x| x.is_free(h)).unwrap_or(false)
}
pub fn is_installed() -> bool {
    system::is_installed()
}
pub fn cache_dir() -> std::path::PathBuf {
    system::cache_dir()
}
pub fn become_new(args: &[&str]) -> std::io::Error {
    system::become_new_settings(args)
}
