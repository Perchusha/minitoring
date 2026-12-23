//! Names shared by the overlay and the settings window. The messages carry no data:
//! what changed is always read from the settings file.
pub const APP_DIR: &str = "Minitoring";
pub const CONFIG_FILE: &str = "config.toml";
pub const MAIN_CLASS: &str = "MinitoringMain";
pub const SETTINGS_TITLE: &str = "Minitoring settings";
pub const MSG_RELOAD: &str = "MinitoringReload";
pub const MSG_QUIT: &str = "MinitoringQuit";
/// wParam 1: let go of the hotkeys while a new one is being picked; 0: take them back.
pub const MSG_PAUSE_KEYS: &str = "MinitoringPauseKeys";
/// Answers 1 while an update by itself would be in the way.
pub const MSG_IS_BUSY: &str = "MinitoringIsBusy";
