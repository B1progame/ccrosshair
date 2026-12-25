# Crosshair Overlay 2 (Rust)

A rewrite of the app in `../src` and `../frontend`. Released as 2.0. See "Still missing" for what 1.x had that is not back.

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

## Still missing compared with 1.5.3

- Per-game loadout editing, custom collections and tags, duplicate finder, compare view
- Creator layers and reopening a saved drawing
- Zoom: the game-crosshair cleanup mask, activation animation, in/out/reset hotkeys
- Per-monitor offsets (one global offset instead), fullscreen-only mode, settings backup preview

Settings for these are kept untouched in `settings.json`, so 1.x still sees them.
