//! Minitoring for Linux, made for SteamOS: the same overlay in game mode and on the desktop.
//! The settings window uses the parts that find programs and talk to the overlay.
#![cfg(target_os = "linux")]
pub mod app;
mod frames;
pub mod games;
mod gamescope;
pub mod remote;
mod sensors;
pub mod system;
mod tray;
mod x11;
