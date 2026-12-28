//! Minitoring for Linux, made for SteamOS: the same overlay in game mode and on the desktop.
#[cfg(target_os = "linux")]
mod app;
#[cfg(target_os = "linux")]
mod frames;
#[cfg(target_os = "linux")]
mod games;
#[cfg(target_os = "linux")]
mod gamescope;
#[cfg(target_os = "linux")]
mod sensors;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod x11;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    app::main()
}
#[cfg(not(target_os = "linux"))]
fn main() {}
