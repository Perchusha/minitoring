//! Small helpers: wide strings, time, the log file, paths.
pub use minitoring_win::system::{data_dir, program_dir};
use std::{fs, io::Write, path::PathBuf, sync::OnceLock};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn qpc_freq() -> f64 {
    static F: OnceLock<f64> = OnceLock::new();
    *F.get_or_init(|| {
        let mut f = 0;
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        f as f64
    })
}
/// Seconds on the clock that frame events and the compositor also use.
pub fn now() -> f64 {
    let mut t = 0;
    let _ = unsafe { QueryPerformanceCounter(&mut t) };
    t as f64 / qpc_freq()
}
/// Until 0.2.0 the program was called Minimon: its settings move over, once.
pub fn adopt_old_settings() {
    if minitoring_win::system::test_dir().is_some() {
        return;
    }
    let new = data_dir();
    let old = new.with_file_name("Minimon");
    if !new.exists() && old.join(minitoring_core::ipc::CONFIG_FILE).exists() {
        let _ = fs::rename(old, new);
    }
}
pub fn config_path() -> PathBuf {
    data_dir().join(minitoring_core::ipc::CONFIG_FILE)
}
/// Starts a new log on every run: it only ever holds the start-up facts and errors.
pub fn log_start() {
    let _ = fs::create_dir_all(data_dir());
    let _ = fs::write(data_dir().join("log.txt"), format!("Minitoring {}\n", env!("CARGO_PKG_VERSION")));
}
pub fn log(s: &str) {
    if cfg!(test) {
        return println!("{s}"); // not into the log of the installed copy
    }
    if let Ok(mut f) = fs::OpenOptions::new().append(true).open(data_dir().join("log.txt")) {
        let _ = writeln!(f, "{s}");
    }
}
