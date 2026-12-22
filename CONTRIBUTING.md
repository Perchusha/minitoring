# Contributing

Bug reports with the log (`%APPDATA%\Minimon\log.txt`) and your hardware are very welcome, most of all from computers with AMD or Intel parts: Minimon has been developed on a single Ryzen and NVIDIA machine.

## Building

You need Windows 10 or 11, [Rust](https://rustup.rs), the C++ tools of Visual Studio and, for the installer, [Inno Setup 6](https://jrsoftware.org/isdl.php).

```powershell
cargo test --workspace                 # tests
cargo build --release                  # target\release\minimon.exe and minimon-settings.exe
.\installer\build.ps1                  # everything, and dist\Minimon-Setup-<version>.exe
```

Try the look without a game or administrator rights. The frames are made up, and there is no CPU temperature:

```powershell
target\release\minimon.exe --no-elevate --sim 144
```

Close an installed copy first, only one runs at a time. Set `MINIMON_DIR` to keep the test settings away from your own.

## Where things are

| Folder | What it holds |
|---|---|
| `crates/core` | Settings, statistics, drawing. No system calls, it also builds on Linux |
| `crates/win` | Telling games from other programs |
| `crates/app` | The overlay: windows, sensors, frame events, tray |
| `crates/settings` | The settings window, a separate program so that it takes no memory when closed |
| `installer` | The Inno Setup script |
| `steamos` | The same look as presets for MangoHud |

## Before a pull request

- `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`
- Minimon has to stay small. If a change adds memory or processor time, please say how much, measured in a game.
- After changing dependencies, run `python tools/licenses.py`.

## Releasing

Raise the version in `Cargo.toml`, add a section to `CHANGELOG.md`, commit, then push a tag such as `v0.1.3`. GitHub builds the installer and publishes the release.
