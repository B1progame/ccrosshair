<p align="center">
  <img src="docs/media/banner.svg" alt="Crosshair Overlay: a fast, click-through crosshair for Windows, written in Rust" width="100%">
</p>

<p align="center">
  <a href="https://github.com/B1progame/ccrosshair/releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/B1progame/ccrosshair?style=for-the-badge&color=67d4ae&labelColor=0c0f0e"></a>
  <a href="https://github.com/B1progame/ccrosshair/releases"><img alt="Downloads" src="https://img.shields.io/github/downloads/B1progame/ccrosshair/total?style=for-the-badge&color=5b9dff&labelColor=0c0f0e"></a>
  <img alt="Windows 10 and 11" src="https://img.shields.io/badge/Windows-10%20%7C%2011-a95ae2?style=for-the-badge&labelColor=0c0f0e">
</p>

<p align="center">
  <a href="https://github.com/B1progame/ccrosshair/releases/latest"><b>Download</b></a> ·
  <a href="#what-it-does">Features</a> ·
  <a href="#hotkeys">Hotkeys</a> ·
  <a href="#fair-play">Fair play</a> ·
  <a href="rust/README.md">Build it yourself</a>
</p>

> **Version 2** is a full rewrite in Rust. [Download 2.3](https://github.com/B1progame/ccrosshair/releases/latest).

<p align="center">
  <a href="docs/media/promo.mp4"><img src="docs/media/promo.webp" alt="Promo: Crosshair Overlay 2 (click for the video with sound)" width="100%"></a>
  <br><sub>Click for the video with sound (MP4).</sub>
</p>

<p align="center">
  <img src="docs/media/animated.svg" alt="Eight animated crosshairs: pulse, breathe, spin and rainbow" width="100%">
</p>

<p align="center">
  <img src="docs/media/library.png" alt="The library with 310 crosshairs and a live preview" width="100%">
</p>

## What it does

| | |
| --- | --- |
| **310 crosshairs** | Crosses, dots, rings, brackets, pixel art. Search, favorite, or press *Surprise me*. |
| **Animated** | Pulse, breathe, spin or rainbow, on any crosshair. |
| **Live tuning** | Color, length, gap, thickness, edge, rotation and opacity, previewed on dark, light and scene backgrounds. |
| **Creator** | Paint your own on a 32 × 32 grid with four-way mirroring and undo. |
| **Share codes** | Copy a crosshair as a line of text. A friend pastes it in. |
| **Right-click aiming** | Hold or toggle. Hide the crosshair or swap to another. The click still reaches the game. |
| **Fire pulse** | The arms spread for a moment on left click. |
| **Game profiles** | Finds Steam and Epic games and switches crosshair when one comes to the front. |
| **Zoom** | A magnifier window with Fast, Balanced and two local AI upscalers: a light one and Real-ESRGAN (AI Max). Windows only. |
| **Position** | Nudge the crosshair up to 128 px in any direction. |
| **Stays out of the way** | A native click-through overlay, a tray icon, and no window needed while you play. |

<p align="center">
  <img src="docs/media/zoom.png" alt="Zoom with AI upscaling" width="49%">
  <img src="docs/media/animated.png" alt="Animated crosshairs in the library" width="49%">
</p>

<p align="center">
  <img src="docs/media/create.png" alt="The creator" width="49%">
  <img src="docs/media/settings.png" alt="Settings" width="49%">
</p>

## Linux and macOS

The [v2.2 release](https://github.com/B1progame/ccrosshair/releases/tag/v2.2.0) includes experimental Linux builds (`.AppImage`, `.deb`, `.flatpak`) and a macOS build (`.dmg`). The Flatpak has not been tested on a real system yet.

| | Windows | Linux (X11) | Linux (Wayland, Flatpak) | macOS |
| --- | --- | --- | --- | --- |
| Crosshair overlay | yes | yes | over XWayland and Proton games | built, never run |
| Hotkeys, right-click aiming | yes | yes | only while an X11 window has focus | built, never run |
| Zoom and in-app update | yes | no | no | no |

The Flatpak also has no start at login, game scan or per-game switching.

## New in 2.3

- The crosshair stays on top of fullscreen games and sits in the middle of the game window
- Borderless fullscreen for games that only run in a window, with a countdown and restore
- A clear question when a game runs as administrator, and a hint for exclusive fullscreen

## New in 2.2

- Zoom: live preview, a choice of screen for the zoom window, mouse-wheel zoom
- Fire key, repeat while held, gap widening and fade, everywhere or per loadout
- Creator: line tool, brush size, grid size; turn any crosshair into a drawing
- Collections can be renamed
- A compatibility page: capture test, zoom diagnostics, notes on the games' own settings

## Install

1. Get the setup file from the [latest release](https://github.com/B1progame/ccrosshair/releases/latest).
2. Run it. It installs for your user only and needs no administrator rights.
3. The installer is not code-signed yet, so Windows may show a SmartScreen warning.

Your settings and imported crosshairs live in `%APPDATA%\CrosshairOverlay` and survive updates and uninstall.

## Hotkeys

| Keys | Does |
| --- | --- |
| `Ctrl` `Alt` `H` | Show or hide the crosshair |
| `Ctrl` `Alt` `↑` / `↓` | Next or previous crosshair |
| `Ctrl` `Alt` `F` | Next favorite |
| `N` | Zoom, when switched on |
| `Ctrl` `K` | Search inside the app |

All but `Ctrl` `K` can be changed in the app.

## Fair play

The overlay is a window on top of your game. It does not inject into it, read its memory or send input. That is not a guarantee: **some games and tournaments forbid overlays or screen magnifiers**, so check the rules first. Use borderless or windowed mode; exclusive fullscreen can hide any overlay.

## Privacy

No account and no telemetry. The only network request is the update check against GitHub.

## Files

`.xhair` (one crosshair), `.xpack` (several), `.chgrid` (creator drawing) and `.chpack` (old packs) can all be imported.

## License

Made by B1progame (Benji). See [LICENSE](LICENSE). The two bundled upscaling models are Apache-2.0 and BSD-3-Clause; their notices are in [MODEL_NOTICE.md](rust/crates/zoom/assets/MODEL_NOTICE.md).
