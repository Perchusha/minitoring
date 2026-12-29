# Changelog

## 0.5.3 - 2026-12-29

Fixed: with the graph on, moving the overlay to another place of the screen could leave the line of the graph behind where the overlay had been. It happened when the numbers changed at the same moment, which they nearly always do with readings that are updated often.

When the graph is kept waiting, the log now also says how long the program's own steps took, so it can be told whether the wait was its own doing.

## 0.5.2 - 2026-12-29

The overlay no longer jumps into sight, or from one size to the next:

- **It slides in and out.** Shown, the overlay comes down from under the top edge while it gets solid, and it leaves the same way when it is hidden or the game goes out of sight.
- **The box flows into its new shape.** Another view, a reading that is switched on, a number that needs one digit more: the box grows or shrinks into the new size instead of jumping there. Text that stays where it is stays solid; text that moves leaves before the new one comes. Digits that change in their places are shown at once, as before.
- On SteamOS in game mode a picture that moves or changes its size is wiped and drawn in one step, and the overlay's window no longer changes its size along with it.

The numbers can come more often, and a busy computer no longer holds them back:

- **How often the readings are updated is a setting.** The General page has **Update readings every**: 1 s, 0.5 s, 0.25 s or 0.1 s. It stays at one second until you change it; more often costs a little more of the processor.
- Loads and watts are averages over the last second at every one of these rates, so they don't jump about when they are read more often.
- **The graph no longer comes in pieces while the processor is full.** With every core busy the overlay had to wait for its turn: the numbers stood still, and the end of the graph fell behind and then jumped ahead. On Windows the overlay now runs at high priority, like Task Manager. When the graph is kept waiting all the same, the log says so.

**A new icon**: two neon waves that cross each other on a flat dark tile, with no shadow and no depth. Both waves are grey while the overlay is hidden.

The files of a release keep their old names beside the new ones for a month after 0.5.1, not for one release only. A copy of 0.5.0 or older that was not running on the day of 0.5.1 still updates by itself.

Fixed: the Look page of the settings had a scroll bar although all of it was in sight, and with the overlay in the center its last line was cut off. The note about the center now stands under the preview, which gets lower to make room for it, so nothing on the page moves and nothing has to be scrolled. The first start in Russian fits into its window too.

Fixed: two quick clicks on the tray icon could open the settings window twice. A second start now brings the first window to the front, also while that one is still on its way to the screen.

## 0.5.1 - 2026-12-29

- **A new icon**: a square tile with the line of a pulse on it, whose two peaks make an M. The settings window has it in its title bar.
- **The files of a release say what they are**: `Minitoring-<version>-Windows-Setup.exe` and `Minitoring-<version>-SteamOS.tar.gz`, and the notes of every release begin with a table of them. Installed copies keep updating by themselves: the first release with the new names has the files under the old ones too.
- On SteamOS the commands that install Minitoring changed along with the names. The README has the new ones.

## 0.5.0 - 2026-12-29

The settings window was reworked:

- **A new look.** The window draws its own title bar and has darker, calmer surfaces. Colour is left for what is switched on; the chosen view and position are simply lighter.
- **It shows the overlay.** A strip at the top draws the overlay exactly as a game will show it, with made-up numbers, and follows every change. A click on a third of the strip moves the overlay there. The first start has the same strip, so the three views can be seen before one is chosen.
- **Russian.** The window, the menu of the icon and the messages follow the language of the system. The General page has a switch.
- **A reading that this computer can't tell says why**, next to its tick: no PawnIO driver, no administrator rights, or nothing from the hardware.
- The top of the window says whether the overlay is on and where it appears. The choice between games only and everywhere moved to the Games page.
- The Games page keeps games, other open programs and programs that are not running apart, and on Windows shows their names and icons instead of file names. It tells an automatic answer from your own, and **Reset** takes yours back.
- The readings stand in the groups the overlay shows them in: processor and graphics card, frames, system.
- A hotkey is changed by clicking the key itself, **Reset** brings the usual three back, and the keys for the next view and position are written next to those.
- Sliders have a mark at the usual value, and a double click goes back to it.
- A line of the overlay that is wider than the screen is pointed out, and so is that the center always shows one line.
- A line at the bottom of every page has the version and a way to report a problem. The General page links to what's new and to the folder with the log.
- The top of the window stays in place while a page scrolls, and the last page is called General.

Fixes:

- A line on the Games page no longer jumps away right after its switch was flipped.
- A game recognised by how it behaves is shown as a game in the settings too.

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
