# Changelog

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
