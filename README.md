<div align="center">

<img src="assets/minitoring-256.png" width="108" alt="The icon of Minitoring">

# Minitoring

**FPS and hardware monitoring for games.**<br>
A tiny overlay that lives in the tray and loads nothing into your game.

[![Release](https://img.shields.io/github/v/release/Perchusha/minitoring?label=release&color=8FF0D4&labelColor=14151A)](https://github.com/Perchusha/minitoring/releases/latest)
[![Tests](https://img.shields.io/github/actions/workflow/status/Perchusha/minitoring/ci.yml?branch=main&label=tests&color=8FF0D4&labelColor=14151A)](https://github.com/Perchusha/minitoring/actions/workflows/ci.yml)
[![Windows 10 and 11](https://img.shields.io/badge/Windows-10%20and%2011-7BA0F8?labelColor=14151A)](#download)
[![SteamOS](https://img.shields.io/badge/SteamOS-early%20version-7BA0F8?labelColor=14151A)](#steamos)
[![License: MIT](https://img.shields.io/github/license/Perchusha/minitoring?color=A3A6B0&labelColor=14151A)](LICENSE)

**[Download](#download)** &nbsp;·&nbsp; [What it shows](#what-it-shows) &nbsp;·&nbsp; [Using it](#using-it) &nbsp;·&nbsp; [SteamOS](#steamos) &nbsp;·&nbsp; [Русская версия](README.ru.md)

<img src="docs/overlay.png" alt="The three views of Minitoring: a one-line pill, a card and a card with a frame time graph">

</div>

<table>
<tr>
<td align="center" width="33%"><h3>12 MB</h3>of memory, 20 MB with the graph</td>
<td align="center" width="33%"><h3>up to 0.04%</h3>of the processor, with every reading on</td>
<td align="center" width="33%"><h3>Nothing</h3>is loaded into the game</td>
</tr>
</table>

The name is mini + monitoring: FPS, 0.1% lows, frame times, temperatures, load and power, and nothing else.

## Download

### On Windows

**[Get the installer from the latest release](https://github.com/Perchusha/minitoring/releases/latest)**: the file is called `Minitoring-<version>-Windows-Setup.exe`. It is for 64-bit Windows 10 (1809 or newer) and Windows 11.

> [!NOTE]
> Windows will probably say that it doesn't know the publisher, because the installer isn't signed. Choose **More info**, then **Run anyway**.

<details>
<summary>Check that the installer was built from this code</summary>

<br>

GitHub builds the installer from the code in this repository and vouches for it:

```powershell
gh attestation verify Minitoring-<version>-Windows-Setup.exe --repo Perchusha/minitoring
```

</details>

### On SteamOS

In desktop mode, open Konsole and run these three lines. The first one asks which version is the newest.

```bash
v=$(curl -fsSL https://github.com/Perchusha/minitoring/releases/latest/download/update.txt | awk '/^SteamOS/ {print $2}')
curl -fL "https://github.com/Perchusha/minitoring/releases/download/v$v/Minitoring-$v-SteamOS.tar.gz" | tar xz
./minitoring-steamos/install.sh
```

It is an early version; [what it can and can't do yet](#steamos) is further down.

## What it shows

Each of the three views has its own list, and you choose what is on it.

| | |
|---|---|
| **Processor** | Temperature, load, load of the busiest core, power |
| **Graphics card** | Temperature, load, power, clock, video memory in use |
| **Frames** | FPS, 0.1% low, 1% low, frame time, frame time graph |
| **Other** | System memory in use, time of day |

## Using it

<img src="docs/settings.png" width="300" align="right" alt="The settings window: a preview of the overlay, the three views, the readings of the chosen view, position and size">

| Key | What it does |
|---|---|
| `F6` | Shows or hides the overlay |
| `Shift + F6` | Next view: Minimal, Detailed, Graph |
| `Ctrl + F6` | Next position: left, center, right |

**Click the tray icon** for the settings: which readings each view shows, font size, background, hotkeys and start with Windows. **Right-click** it for a quick menu.

- The window shows the overlay as it will look in a game, so nothing is set up blindly.
- Where this computer can't tell a reading, the window says why.
- The window and the menu are in English and Russian. They follow the language of Windows, and the **General** page has a switch.
- The readings are updated once a second. The **General** page can make that 0.5, 0.25 or 0.1 s, for [a little more of the processor](#what-it-costs).

> [!TIP]
> **The overlay appears only in games.** To see it on the desktop and in other programs too, choose **Everywhere** on the **Games** page of the settings.

**Games are recognised automatically** by their folder (Steam, Epic, GOG, Xbox and others), by Windows' own list of games and by how they behave. Every open game gets its own overlay, which stays inside the game's window and counts its FPS, also while you are in another program. Two games, two overlays.

If Minitoring got a program wrong, correct it on the **Games** page of the settings, or right-click the tray icon while the program is open. **Reset** next to your own answer leaves the program to Minitoring again.

<br clear="right">

## Updates

Once a day Minitoring looks for a new release here on GitHub. If there is one, it installs it while no game is open: the overlay goes away for a few seconds and comes back as the new version. You can switch this off, or check right away, on the **General** page of the settings.

Only releases signed with the project's key are installed. [SECURITY.md](SECURITY.md) has the details.

## What it costs

Measured on a Ryzen 7 9800X3D and an RTX 5080 at 2560 × 1440.

| | Memory | Processor |
|---|---|---|
| Hidden | 12 MB | 0% |
| Minimal or Detailed | 12 MB | up to 0.01% |
| Graph | 20 MB | up to 0.02% |
| Every reading at once | 20 MB | up to 0.04% |

With the graph on and the graphics card fully loaded, a test program ran at 377 FPS instead of 379.

The table is for readings updated once a second, the way Minitoring comes. Updated more often, the numbers cost that many times more: ten times a second, Minimal takes about 0.07% instead of 0.01%. The graph's own share stays as it is.

It stays this small because the sensors are read once a second unless you ask for more, the picture is redrawn only when a number changes, and the graph is slid along by Windows itself. When the overlay is hidden, nothing is measured.

## Where the numbers come from

| Reading | Source | Works with |
|---|---|---|
| FPS and frame times | Windows' own frame events | DirectX 9 to 12, OpenGL, Vulkan |
| Processor temperature | The [PawnIO](https://pawnio.eu) driver | AMD Ryzen, Intel |
| Processor power | Windows' energy meter | Processors that Windows has a meter for |
| Graphics card temperature, load, clock and memory | Windows, as in Task Manager | Any card |
| Graphics card power | Windows and the card's driver | NVIDIA, AMD |

Nothing is loaded into the game. Minitoring needs administrator rights to see frame events; the installer sets it up so that Windows asks only once.

> [!IMPORTANT]
> **Tested so far** on one computer, with a Ryzen processor and an NVIDIA card. The frame count was checked against test programs using DirectX 9, DirectX 11 and OpenGL. Vulkan, Intel processors and AMD cards are supported but haven't been tried yet, so [reports](https://github.com/Perchusha/minitoring/issues) are very welcome.

## Good to know

- **Install it from an account with administrator rights.** With someone else's administrator password it won't start with Windows by itself.
- **Old games in exclusive full screen** may cover the overlay. Borderless and windowed modes work.
- **AMD cards before the RX 7000 series** report the power of the chip, not of the whole card, so the number is lower.
- **Intel graphics cards** don't show power.
- **The 0.1% and 1% lows** cover the last 10 seconds and appear after the first hundred frames. Below 200 FPS the 0.1% low is simply the slowest frame of those 10 seconds.
- **Without PawnIO** everything works except the processor temperature. Uninstalling Minitoring leaves PawnIO in place, because other programs may use it.

## SteamOS

There is an early version for SteamOS, for game mode and the desktop. It has the same three views, and nothing is loaded into the game here either: gamescope and X tell how long each frame took. Root is not needed. The three lines that install it are [above](#on-steamos).

It starts with SteamOS from then on and updates itself like on Windows. `./minitoring-steamos/install.sh --remove` takes it away. To build it yourself, see [CONTRIBUTING.md](CONTRIBUTING.md).

- **Hotkeys** are the same. Without a keyboard, or on the desktop while a Wayland program is active, use `~/.local/bin/minitoring-linux toggle`, `view` and `place`.
- **The icon next to the clock** is there on the desktop. Right-click it for a quick menu: the view, the position and whether the last program is a game. Game mode has no place for an icon.
- **The settings window** is the same as on Windows: click the icon next to the clock, or open Minitoring from the application menu. Game mode has no window for it, so set things up on the desktop.
- **On the desktop**, FPS is counted for games that run on X, which is what Proton uses. One overlay follows the active game.
- **In game mode** the FPS can't be higher than what the screen shows.
- **Processor power** needs root on SteamOS, so there is a dash instead. AMD graphics cards only for now.

If you would rather keep MangoHud, [`steamos/presets.conf`](steamos/presets.conf) gives it a look close to Minitoring's: copy the file to `~/.config/MangoHud/`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for how to build Minitoring and where things are. For a vulnerability, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE). Minitoring includes the Noto Sans font (OFL 1.1) and two unmodified modules from [PawnIO.Modules](https://github.com/namazso/PawnIO.Modules) (LGPL 2.1). The full list is in [THIRD-PARTY.txt](assets/THIRD-PARTY.txt).
