//! Names shared by the overlay and the settings window. The messages carry no data:
//! what changed is always read from the settings file.
pub const APP_DIR: &str = "Minimon";
pub const CONFIG_FILE: &str = "config.toml";
pub const MAIN_CLASS: &str = "MinimonMain";
pub const SETTINGS_TITLE: &str = "Minimon settings";
pub const MSG_RELOAD: &str = "MinimonReload";
pub const MSG_QUIT: &str = "MinimonQuit";
/// wParam 1: let go of the hotkeys while a new one is being picked; 0: take them back.
pub const MSG_PAUSE_KEYS: &str = "MinimonPauseKeys";
