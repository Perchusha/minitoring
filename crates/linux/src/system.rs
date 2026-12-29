//! Folders, the service of systemd and other programs. Shared by the overlay and the settings window.
use minitoring_core::ipc;
use std::{
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

const SERVICE: &str = "minitoring.service";
const SETTINGS: &str = "minitoring-settings";

fn home(variable: &str, folder: &str) -> PathBuf {
    let home = || PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(folder);
    std::env::var_os(variable).map(PathBuf::from).filter(|p| p.is_absolute()).unwrap_or_else(home)
}
/// A folder for the settings of a test copy, see CONTRIBUTING.md.
pub fn test_dir() -> Option<PathBuf> {
    std::env::var_os("MINITORING_DIR").map(PathBuf::from)
}
/// Where the settings are.
pub fn data_dir() -> PathBuf {
    test_dir().unwrap_or_else(|| home("XDG_CONFIG_HOME", ".config").join("minitoring"))
}
pub fn config_path() -> PathBuf {
    data_dir().join(ipc::CONFIG_FILE)
}
pub fn cache_dir() -> PathBuf {
    test_dir().unwrap_or_else(|| home("XDG_CACHE_HOME", ".cache").join("minitoring"))
}
/// The folder of the running program.
pub fn program_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}
/// Was this copy put here by steamos/install.sh? Others, such as one built from the source, are left alone.
pub fn is_installed() -> bool {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    test_dir().is_none() && program_dir() == home.join(".local/bin") && home.join(".config/systemd/user").join(SERVICE).exists()
}
/// The language the person has chosen for the system, as a code such as "ru_RU.UTF-8".
pub fn language() -> String {
    ["LC_ALL", "LC_MESSAGES", "LANG"].into_iter().filter_map(|v| std::env::var(v).ok()).find(|v| !v.is_empty()).unwrap_or_default()
}
pub fn seconds() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Starts a program and doesn't wait for it.
fn start(mut c: Command) {
    match c.stdin(Stdio::null()).spawn() {
        // someone has to ask how it ended, or it stays around as a zombie
        Ok(mut p) => drop(std::thread::spawn(move || p.wait())),
        Err(e) => eprintln!("minitoring: {}: {e}", c.get_program().display()),
    }
}
/// Opens a web page or a folder with the program the desktop has for it.
pub fn open(target: &str) {
    let mut c = Command::new("xdg-open");
    c.arg(target).stdout(Stdio::null()).stderr(Stdio::null());
    start(c);
}
/// Starts the settings program. Outside the service, whose end would otherwise take it along: an update
/// restarts the service, and it is this program that installs the update.
pub fn start_settings(args: &[&str]) {
    let program = program_dir().join(SETTINGS);
    let mut c = if std::env::var_os("INVOCATION_ID").is_some() {
        let mut c = Command::new("systemd-run");
        c.args(["--user", "--scope", "--collect", "--quiet", "--"]).arg(program);
        c
    } else {
        Command::new(program)
    };
    c.args(args);
    start(c);
}
/// Replaces this program with the settings program as it is on the disk now.
pub fn become_new_settings(args: &[&str]) -> std::io::Error {
    use std::os::unix::process::CommandExt;
    Command::new(program_dir().join(SETTINGS)).args(args).exec()
}
/// Start with SteamOS, or not. What runs now goes on.
pub fn set_autostart(on: bool) {
    if is_installed() {
        let mut c = Command::new("systemctl");
        c.args(["--user", "--quiet", if on { "enable" } else { "disable" }, SERVICE]);
        start(c);
    }
}
pub fn notify(warning: bool, title: &str, text: &str) {
    let mut c = Command::new("notify-send");
    c.args(["--app-name=Minitoring", if warning { "--icon=dialog-warning" } else { "--icon=minitoring" }, title, text]);
    start(c);
}
