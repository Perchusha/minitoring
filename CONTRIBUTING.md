# Contributing

Bug reports with the log (`%APPDATA%\Minitoring\log.txt`) and your hardware are very welcome, most of all from computers with AMD or Intel parts: Minitoring has been developed on a single Ryzen and NVIDIA machine.

## Building

You need Windows 10 or 11, [Rust](https://rustup.rs), the C++ tools of Visual Studio and, for the installer, [Inno Setup 6](https://jrsoftware.org/isdl.php).

```powershell
cargo test --workspace                 # tests
cargo build --release                  # target\release\minitoring.exe and minitoring-settings.exe
.\installer\build.ps1                  # everything, and dist\Minitoring-<version>-Windows-Setup.exe
```

Try the look without a game or administrator rights. The frames are made up, and there is no CPU temperature:

```powershell
target\release\minitoring.exe --no-elevate --sim 144
```

Close an installed copy first, only one runs at a time. Set `MINITORING_DIR` to keep the test settings away from your own.

On Linux you need Rust and a C compiler as the linker:

```bash
cargo test -p minitoring-core -p minitoring-linux -p minitoring-settings
cargo build --release -p minitoring-linux -p minitoring-settings
MINITORING_DIR=/tmp/try target/release/minitoring-linux --verbose
./steamos/install.sh                   # installs what you built
./steamos/package.sh                   # dist/Minitoring-<version>-SteamOS.tar.gz, as in a release
```

## Where things are

| Folder | What it holds |
|---|---|
| `crates/core` | Settings, statistics, drawing. No system calls, it also builds on Linux |
| `crates/win` | Telling games from other programs |
| `crates/app` | The overlay: windows, sensors, frame events, tray |
| `crates/settings` | The settings window, a separate program so that it takes no memory when closed |
| `installer` | The Inno Setup script |
| `crates/linux` | The overlay for SteamOS: window, sensors, frame times, tray. The settings window uses it to talk to the overlay |
| `steamos` | The installer for SteamOS, and the same look as presets for MangoHud |

Every text of the window, the menus and the messages is in `crates/core/src/words.rs`, English and Russian side by side. A new text goes there in both.

## Before a pull request

- `cargo fmt --all` and `cargo clippy --workspace --all-targets -- -D warnings`
- Minitoring has to stay small. If a change adds memory or processor time, please say how much, measured in a game.
- After changing dependencies, run `python tools/licenses.py`.

## Releasing

Raise the version in `Cargo.toml`, add a section to `CHANGELOG.md`, commit, then push a tag such as `v0.1.3`. GitHub builds the installer and the archive for SteamOS, signs the update and publishes the release. Installed copies pick it up within a day.

They only accept releases signed with the key whose public half is `assets/update.pub`. The private half is the repository secret `UPDATE_KEY`; without it the workflow stops. `tools/update-key.ps1` makes a new pair, but copies installed before the change won't accept the new key, so keep the old one safe.
