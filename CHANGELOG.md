# Changelog

## 0.4.1 - 2026-12-28

Fixes on SteamOS:

- In game mode a hidden overlay is really gone. Before, its last picture stayed on the screen after `F6` and after leaving a game.
- In game mode the overlay stays out of Steam: it is hidden in the library, in Steam's menus over a game and while Steam starts.
- Hotkeys work in games that take the whole keyboard for themselves.

## 0.4.0 - 2026-12-28

- **An early version for SteamOS**, for game mode and the desktop: the same three views, without root and without anything loaded into the game. On the desktop it has an icon next to the clock, the same settings window as on Windows, and it updates itself. The release has a ready archive for it, `Minitoring-SteamOS.tar.gz`.
- **New installations show the overlay only in games.** Before, it was also on the desktop and in other programs. The settings have a switch for this, and if you already use Minitoring, yours stays as it is.

## 0.3.0 - 2026-12-23

- **Minitoring updates itself.** Once a day it looks for a new release on GitHub and installs it while no game is open. The settings have a switch for this and a button to check right away. Updates are signed, and nothing else is installed.
- **Every open game has its own overlay.** It stays with the game while you are in another program and keeps counting, and two games have two overlays. What covers the game covers its overlay too.
- The one-line views keep the same gap inside a group whatever the numbers: a load that has been at 100% no longer leaves a hole, and the groups after it stay in place.
- The 0.1% and 1% lows follow the last 10 seconds instead of the last minute, so they no longer stand still long after a stutter.
- The 0.1% low appears after 100 frames instead of 1000: in a second or two instead of the dash for ten seconds or more.

Fixes:

- FPS in 32-bit games with vsync is counted from the game's own frames, and a menu drawn another way no longer resets the count in Vulkan games.
- The CPU temperature no longer stays away until a restart when another monitoring program was reading it at the same moment.
- Changing a setting doesn't make the loads jump, and "Hotkey is taken" is said once.
- A program recognised as a game by its behaviour can be unticked in the tray menu with one click.
- The tray icon appears even if Explorer was busy at the start.
- Settings saved in another encoding are kept as `config.toml.bad` instead of being overwritten.
- Other programs can no longer use the settings folder or environment variables to gain administrator rights through Minitoring.

## 0.2.0 - 2026-12-22

**Minimon is now called Minitoring**, for mini and monitoring: another monitor was already using the old name. The installer replaces Minimon and keeps your settings.

Six more readings, all off until you tick them:

- **Busiest CPU core.** A game often waits for one core while the average load looks low.
- **GPU clock**, to see whether the card slows itself down.
- **Video memory** in use. When it runs out, games start to stutter.
- **System memory** in use.
- **Frame time** as a number.
- **Time of day**, for full-screen games that hide the clock.

## 0.1.3 - 2026-12-22

- The settings show the readings of the chosen view right under it, with a **Reset** button that brings back the defaults.
- The gaps in the one-line views follow one rule: the same between groups and the same inside a group, in every view.
- The place for a number grows at once and shrinks after half a minute, so a load that flickers between 99% and 100% doesn't move the rest.

## 0.1.2 - 2026-12-22

The first public release.

- Three views: Minimal, Detailed and Graph, each with its own choice of readings.
- Three positions along the top edge, inside the game's window.
- FPS, 0.1% and 1% lows and a frame time graph that moves at the refresh rate of the monitor.
- Temperature, load and power of the processor and the graphics card (NVIDIA and AMD).
- Games are recognised automatically, with manual correction in the settings.
- Hotkeys for show or hide, next view and next position, all of them changeable.
- Installer with an optional download of the PawnIO driver.
- The start-up task is no longer created through a file in the shared temporary folder, where another program could have replaced it.
