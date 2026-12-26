# Changelog

## 2.3.0 - 2026-12-26

- Fixed the crosshair disappearing behind a full screen game that puts itself on top after it opens (Windows).
- Fixed the crosshair sitting beside the game's own crosshair when a game runs in a window or maximized: it now follows the middle of the game's picture (Windows). Your offsets still apply on top.
- Fixed the crosshair staying on the wrong screen when a game moves without losing focus (Windows).
- When a game runs as administrator, the app says so and offers to restart as administrator (only on your click).
- New on the Games page: "Borderless fullscreen" for games that only run in a window. A 5 second countdown gives you time to switch to the game, it can be put back, and it can be remembered for a game (Windows).
- A game in exclusive full screen now gets a hint to use Borderless, also explained on the compatibility page.

### Known limits
- A game in true exclusive full screen may still cover the crosshair and the zoom. Use Borderless or Windowed Fullscreen there.

## 2.2.0 - 2026-12-25

- Zoom: a live preview that keeps the window on screen, a choice of the screen it appears on, and mouse-wheel zoom in games with a profile (optionally kept from the game).
- Collections can be renamed.
- Per loadout and everywhere: an own fire key, repeat while held, gap widening and a brief fade can be set and now take effect (Windows; the key and the repeat do nothing on Linux and macOS).
- Creator: line tool, brush size, grid size, and any crosshair can be turned into a drawing.
- Added the compatibility page: screen capture test, zoom diagnostics, a report that can be saved, and notes on the games' own crosshair settings.

### Known limits
- The mouse wheel, fire key, repeat and zoom on a second screen have not been tried inside a game or with two screens.
- A grid above 32 cells makes a stretched drawing larger on screen.

## 2.1.0 - 2026-12-25

- Added per-game loadout editing, custom collections and tags, a duplicate finder and a compare view.
- Added creator layers and reopening of saved grid drawings (`.chgrid`).
- Zoom: cover for the game's crosshair, grow-in animation, zoom in, out and reset hotkeys.
- Added per-screen offsets, a fullscreen-only mode and a preview of the settings backup.
- A light crosshair now turns gray on bright backgrounds so it stays visible (Windows, can be switched off).
- Fixed zoom still working while the crosshair was switched off.
- Fixed settings rows stretching across the whole window.
- The installed app is now called ccrosshair and has the new logo.

### Known limits
- The gray switching and the new hotkeys have not been tried inside a game.
- Per-loadout fire key, cadence, gap expansion and opacity pulse are kept in the file but not applied.
- Only grid-shaped crosshairs can be reopened in the creator. Collections cannot be renamed.
- Zoom has no continuous live preview, target-screen choice or mouse-wheel zoom yet.

## 2.0.0

- Full rewrite in Rust with a new interface, a new installer, animated crosshairs and two local AI upscalers.

## 1.5.3 - 2026-10-06

- Redesigned the Games page with clearer runtime status, profile counts, grouped automation and shortcuts, and focused per-game cards with expandable loadout tuning.
- Verified Quality mode performs local ONNX 3× super-resolution inference; on the release host DirectML produced a 672×672 result in 27.5 ms for the test frame. CPU fallback is available where DirectML is unavailable.

## 1.5.2 - 2026-10-06

- Fixed the Zoom and Compatibility pages crashing to a blank screen before any live diagnostics exist; missing diagnostics now use safe defaults.
- Made the updater show Inno Setup's install progress bar after the download, record update/setup logs, and relaunch the existing app if installation fails.

## 1.5.1 - 2026-10-05

- Fixed the blank control window by queuing the first Qt WebEngine load until after the native window is shown, avoiding a Windows WebEngine crash during the window's show event.

## 1.5.0 - 2026-10-05

- Fixed the blank native control window on Windows systems where QtWebEngine loses its D3D compositor context; the lightweight React UI now uses reliable software rendering.
- Fixed creator strokes stopping when WebEngine rejects pointer capture; drawing now continues without capture and interpolates fast drags across skipped cells.
- Clarified that local 3× AI upscaling runs in Zoom's Quality mode, while center-mask reticle cleanup is approximate preview-only processing and cannot change the game's built-in crosshair.
- Added hold/toggle Zoom hotkey activation while preserving hold behavior by default.
- Added configurable press-only or held-fire repeat cadence globally and per game loadout.
- Added a privacy-safe grouped settings-backup preview and guarded restore flow; current settings remain recoverable and restart applies the restored file.
- Added a guided per-display desktop-capture probe and source-linked game crosshair guidance without changing game settings.
- Made Zoom and its local AI upscaler discoverable without enabling a separate beta preference; the page now shows the actual model/provider diagnostics and Quality mode.

### Known limits
- AI super-resolution enhances the Zoom preview only. It cannot remove the game's reticle from the game itself. Preview cleanup remains an approximate center-mask fill, not AI inpainting.
- Real game capture compatibility and gameplay performance remain unverified; see `FEATURE_STATUS.md` for measured results and outstanding checks.

## 1.4.0 - 2026-10-05

### Crosshair Library
- Added 210 original, locally authored pixel designs: 150 practical patterns and 60 novelty/joke crosshairs.
- Added a provenance-rich offline manifest and wired every design through catalog search, preview, serialization, and native overlay drawing.
- Preserved all 100 v1.2.3 catalog entries.

### Creator and Zoom Fixes
- Changed creator saves to return the actual saved style ID and surface filesystem failures so a failed write cannot look successful.
- Set `N` as the default Zoom hotkey and migrate the former shipped `Ctrl+Alt+Z` default to `N`; text entry in the control app suppresses the hotkey.
- Added a Zoom setting to hide the crosshair while the magnifier is visible and restore it afterward.
- Fixed the Qt transform enum used by the Zoom worker, which previously prevented processed frames from being delivered.
- Kept local checksum-verified 3× AI upscaling in the Quality mode, with DirectML/CPU selection and smooth-scaling fallback.
- Fixed the blank control window: register a valid default port and CORS/fetch permissions for the app-local URL scheme, and explicitly allow that scheme in the React bundle's content security policy.

### Verification
- 66 Python unit tests passed, including actual custom-grid rendering/round-trip checks for all 210 new designs, a WebEngine React-mount regression, and local AI inference.
- Frontend TypeScript and production bundle build passed.
- Windows executable and installer build/launch checks are part of the release validation.

## 1.2.3 - 2026-10-05

### Bug Fixes
- Pinned frozen-app Qt DLL and plugin lookup to the bundled PySide6 runtime to prevent import failures when another Qt installation is present.
- Applied the supplied crosshair artwork to the app window, taskbar, and Windows installer icons.
- Moved zoom-frame scaling off the GUI thread and discard queued frames after a zoom session ends.
- Added keyboard zoom steps, reset, common zoom presets, and live frame/drop diagnostics.
- Improved settings migration and preserve valid settings backups during corruption recovery.

## 1.2.2 - 2026-10-05

### Improvements
- Replaced the classic Qt control pages with the React control interface.
- Made creator-canvas drawing and drag-to-paint more reliable with pointer capture.
- Reduced crosshair overlay flashes caused by brief fullscreen detection and game process scan gaps.
- Avoided screen captures when Zoom is inactive.

### Bug Fixes
- Fixed backend creator save behavior, worker cleanup, and startup update preference handling.
- Removed the legacy native-page fallback so the React interface is the only control surface.

## 1.2.0 - 2026-04-21

### UI Changes
- Set the default accent color to `#A923E2`.
- Reworked the Home overlay control into one stateful button:
  - `Deactivate` in gray while overlay is active.
  - `Activate` in accent color while overlay is inactive.
- Improved Crosshairs page structure with cleaner row layout for controls and content.
- Improved rounded corner rendering for preview surfaces and scroll sections.

### Bug Fixes
- Fixed UI text clipping and overflow issues in Crosshairs and Detail views by adding scroll-safe layouts.
- Fixed folder/button restyling refresh issues when switching filters.
- Fixed favorite heart symbol rendering issues by using stable unicode escape sequences.
