# Crosshair Overlay 2 (Rust)

A rewrite of the app in `../src` and `../frontend`. Version 2.2. See "Still missing" for what 1.x had that is not back.

## Build

```powershell
rustup target add wasm32-unknown-unknown
cargo install trunk --locked
pwsh -File release.ps1
```

The result is `dist\CrosshairOverlay-Setup-<version>.exe`. Building needs Visual Studio (for the
C++ runtime files), and the first build downloads ONNX Runtime.

It uses the same data folder as 1.x (`%APPDATA%\CrosshairOverlay`). To try it without touching
that, set `CROSSHAIR_DATA_DIR` to an empty folder first. Do not run 1.x and 2 at the same time.

## Layout

| Folder | Contents |
| --- | --- |
| `crates/core` | crosshair shapes, settings, file formats, the 310 built-ins |
| `app` | Tauri shell, native overlay, tray, game detection |
| `ui` | the interface, Rust (Leptos) compiled to WebAssembly |
| `crates/zoom` | magnifier and local AI upscaling |
| `crates/updater` | verified updates from GitHub |
| `installer` | the setup program |
| `packaging/linux` | Flatpak manifest and desktop files |

## Added in 2.1

- Per-game loadouts, custom collections and tags, duplicate finder, compare view
- Creator layers and reopening saved drawings (`.chgrid`, as in 1.x)
- Zoom: cover for the game's crosshair, grow-in animation, zoom in / out / reset keys
- An offset per screen, fullscreen-only mode, preview of the settings backup
- A light crosshair turns gray over a bright background (Windows; exclusive full screen cannot be read)

## Added in 2.2

- Zoom: live preview, target screen, mouse-wheel zoom (in a game with a profile)
- Fire key, repeat while held, gap widening and opacity pulse, everywhere and per loadout
- Creator: line tool, brush size, grid size; any crosshair can become a drawing
- Renaming collections, and the compatibility page

## Still missing compared with 1.5.3

- Zoom: the "at the crosshair" window mode (`display_mode`); capture is around the screen center and ignores the crosshair offset
- Zoom: lowering the quality automatically when the graphics card is busy (`auto_adapt_enabled`)
- The fade into and out of aiming (`ads_transition_ms`)
- High contrast, interface density and text size
- Choosing another library folder, and switching off all game profiles at once
- Recent colors in the creator

Settings for these are kept untouched in `settings.json`, so 1.x still sees them.
