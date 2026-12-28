//! The few places where the settings window talks to SteamOS and to the running overlay.
use minitoring_core::{
    games::{Kind, Rule},
    hotkey::Hotkey,
    ipc,
};
pub use minitoring_linux::{
    remote::Pressed,
    system::{config_path, data_dir, test_dir},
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
pub const AUTOSTART: &str = "Start with SteamOS";
pub const ABOUT_GAMES: &str = "The overlay follows the active game, stays inside its window and counts its FPS. Games are recognised automatically. If Minitoring got one wrong, switch it here: start the program and it will appear in the list.";

/// Programs that have a window open now, and what they are. Only programs that use X, as games do.
pub fn programs(rules: &[Rule]) -> Vec<(String, Kind)> {
    // the tests draw the page without a screen
    if cfg!(test) {
        return Vec::new();
    }
    let mut all = x(|x| x.programs(rules)).unwrap_or_default();
    all.sort_by_key(|p| minitoring_core::games::file_name(&p.0).to_lowercase());
    all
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
pub fn work_height() -> f32 {
    x(|x| x.work_height()).unwrap_or(720.0)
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
