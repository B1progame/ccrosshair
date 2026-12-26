#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(windows)]
mod borderless;
mod games;
mod overlay;
mod platform;

use cc_core::api::{BackupPreview, Borderless, DisplayProbe, Platform, Prefs, Profile, Screen, Snapshot, UpdateInfo, ZoomStatus};
use cc_core::creator::Drawing;
use cc_core::loadout::{Aim, Loadout};
use cc_core::organize;
use cc_core::{settings::*, storage, Definition, Settings, Shape, Style};
use overlay::{Event, Fire, Overlay, Scene};
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;

struct Model {
    dir: PathBuf,
    settings: Settings,
    library: Vec<Definition>,
    warnings: Vec<String>,
    /// Executable of the foreground window, lower case.
    foreground: String,
    zooming: bool,
    /// Magnification set with the zoom keys for one game loadout, not stored: (game, loadout, percent).
    zoom_override: Option<(String, String, u32)>,
    platform: Platform,
    admin_game: String,
    exclusive_game: String,
    /// What was already said about a game since the app started.
    told: std::collections::BTreeSet<String>,
    /// Outcome of the last "Borderless fullscreen".
    borderless_message: String,
}

struct App {
    model: Mutex<Model>,
    overlay: Overlay,
    #[cfg(windows)]
    update: Mutex<Option<updater::Update>>,
    /// Started on first use so people who never zoom never load the model.
    #[cfg(windows)]
    zoom: Mutex<Option<zoom::Zoom>>,
}

impl Model {
    fn profiles(&self) -> Vec<Profile> {
        self.settings
            .other
            .get("game_profiles")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    fn set_profiles(&mut self, profiles: Vec<Profile>) {
        if let Ok(value) = serde_json::to_value(profiles) {
            self.settings.other.insert("game_profiles".into(), value);
        }
    }

    fn active_profile(&self) -> Option<Profile> {
        self.profiles().into_iter().find(|p| p.enabled && p.matches(&self.foreground))
    }

    /// Programs to make borderless whenever their game comes to the front.
    fn borderless_games(&self) -> Vec<String> {
        self.settings
            .other
            .get("borderless_games")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    fn definition(&self, id: &str) -> Option<&Definition> {
        self.library.iter().find(|d| d.id() == id)
    }

    fn style(&self, id: &str) -> Style {
        self.definition(id)
            .or_else(|| self.definition("classic_cross"))
            .map(|d| d.style.scaled(self.settings.effective_size_percent()))
            .unwrap_or_default()
    }

    fn active_style_id(&self) -> String {
        self.active_profile()
            .map(|p| p.crosshair())
            .filter(|id| self.definition(id).is_some())
            .unwrap_or_else(|| self.settings.selected_style_id.clone())
    }

    /// The loadout of the game in front, if it has one.
    fn loadout(&self) -> Option<Loadout> {
        self.active_profile().and_then(|p| p.loadout())
    }

    /// Magnification in use: the game's own, else the general one.
    fn zoom_percent(&self) -> u32 {
        let active = self.active_profile().and_then(|p| Some((p.loadout()?, p.game_id)));
        if let Some((loadout, game)) = &active {
            if let Some(own) = loadout.zoom_percent {
                return match &self.zoom_override {
                    Some((g, l, percent)) if g == game && *l == loadout.loadout_id => *percent,
                    _ => own,
                };
            }
        }
        self.settings.zoom().zoom_percent
    }

    /// A zoom key was pressed. A loadout with its own magnification only changes until the app restarts.
    fn set_zoom_percent(&mut self, next: u32) {
        let own = self.active_profile().and_then(|p| Some((p.loadout()?, p.game_id)));
        match own {
            Some((loadout, game)) if loadout.zoom_percent.is_some() => {
                self.zoom_override = Some((game, loadout.loadout_id, next));
            }
            _ => {
                let mut zoom = self.settings.zoom();
                zoom.zoom_percent = next;
                self.settings.set_zoom(&zoom);
            }
        }
    }

    /// What the magnifier needs to know.
    fn zoom_config(&self) -> serde_json::Value {
        let zoom = self.settings.zoom();
        // The crosshair cover is for games, so it needs a game profile in front (as in 1.x).
        let cleanup = zoom.cleanup_enabled && self.active_profile().is_some();
        serde_json::json!({
            "target": platform::screen_area(&zoom.target_monitor_id),
            "zoom_percent": self.zoom_percent(),
            "quality": zoom.runtime_mode,
            "position_x_percent": zoom.position_x_percent,
            "position_y_percent": zoom.position_y_percent,
            "cleanup_radius": if cleanup { zoom.cleanup_radius.clamp(1, 24) } else { 0 },
            "cleanup_strength": zoom.cleanup_strength.min(100),
            "cleanup_preview": zoom.cleanup_preview,
            "animation_ms": if zoom.animation_enabled && !self.settings.accessibility.reduced_motion {
                zoom.animation_duration_ms.min(5000)
            } else {
                0
            },
        })
    }

    fn scene(&self) -> Scene {
        let reactive = &self.settings.reactive;
        let zoom = self.settings.zoom();
        let swap = reactive.ads_action == AdsAction::Swap && self.definition(&reactive.ads_style_id).is_some();
        let loadout = self.loadout();
        let mut style = self.style(&self.active_style_id());
        let mut ads_on = reactive.ads_on();
        let mut ads_style = swap.then(|| self.style(&reactive.ads_style_id));
        let mut fire = (reactive.pulse_on(), reactive.fire_amplitude_percent, reactive.fire_duration_ms);
        let mut shot = Fire {
            gap_expansion: reactive.gap_expansion(),
            opacity_pulse: reactive.opacity_pulse(),
            cadence_ms: reactive.fire_cadence_ms(),
            key: reactive.fire_key(),
        };
        if let Some(l) = &loadout {
            // Aiming starts from the crosshair's own colours, not from the hip-fire ones.
            let plain = style.clone();
            l.paint(&mut style);
            match l.aim() {
                Aim::Swap(id) if self.definition(id).is_some() => {
                    ads_on = true;
                    ads_style = Some(self.style(id));
                }
                Aim::Hide => {
                    ads_on = true;
                    ads_style = None;
                }
                _ if l.recolors_on_aim() && !ads_on => {
                    ads_on = true;
                    ads_style = Some(plain);
                }
                _ => {}
            }
            if let Some(aiming) = ads_style.as_mut() {
                l.paint_aiming(aiming);
            }
            fire = (
                reactive.enabled && l.fire_pulse.unwrap_or(reactive.fire_pulse),
                l.fire_amplitude_percent.unwrap_or(fire.1),
                l.fire_duration_ms.map_or(fire.2, |ms| ms as i32),
            );
            shot.gap_expansion = l.gap_expansion.unwrap_or(shot.gap_expansion);
            shot.opacity_pulse = l.opacity_pulse.unwrap_or(shot.opacity_pulse);
            shot.cadence_ms = l.fire_cadence_ms.unwrap_or(shot.cadence_ms);
            if !l.fire_key_sequence.is_empty() {
                shot.key = l.fire_key_sequence.clone();
            }
        }
        // No crosshair, no zoom: hiding the overlay switches both off.
        let magnifier = self.platform.zoom && zoom.zoom_enabled && self.settings.overlay_enabled;
        Scene {
            visible: self.settings.overlay_enabled && !(self.zooming && zoom.hide_crosshair_when_zoomed),
            zoom_key: magnifier.then(|| (zoom.hotkey_sequence.clone(), zoom.activation_mode == "toggle")),
            zoom_live: zoom.live_enabled,
            // As in 1.x the wheel only counts in a game with a profile.
            zoom_wheel: (magnifier && self.active_profile().is_some()).then_some(zoom.consume_mouse_wheel),
            fire: shot,
            zoom_adjust: [zoom.zoom_in_hotkey_sequence, zoom.zoom_out_hotkey_sequence, zoom.zoom_reset_hotkey_sequence],
            style,
            ads_on,
            ads_mode: reactive.ads_mode,
            ads_style,
            offset: (self.settings.offset_x, self.settings.offset_y),
            monitor_offsets: self.settings.monitor_offsets(),
            fullscreen_only: self.platform.fullscreen_only && self.settings.fullscreen_only(),
            gray_on_bright: self.platform.gray_on_bright && self.settings.gray_on_bright(),
            game_in_front: self.active_profile().is_some(),
            hotkeys: self.settings.hotkeys(),
            pulse: fire.0.then(|| (fire.1.clamp(0, 100), fire.2.clamp(40, 1000) as u32)),
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            settings: self.settings.clone(),
            profiles: self.profiles(),
            active_style_id: self.active_style_id(),
            active_game: self
                .active_profile()
                .map(|p| match p.loadout() {
                    Some(l) if p.loadouts.len() > 1 => format!("{} · {}", p.title, l.name),
                    _ => p.title,
                })
                .unwrap_or_default(),
            warnings: self.warnings.clone(),
            admin_game: self.admin_game.clone(),
            exclusive_game: self.exclusive_game.clone(),
            platform: self.platform.clone(),
        }
    }

    fn reload(&mut self) {
        let root = PathBuf::from(&self.settings.crosshair_storage_path);
        let (library, problems) = storage::load_library(&root);
        self.library = library;
        self.warnings = problems;
        self.warnings.extend(self.platform.notes.iter().cloned());
    }
}

fn lock<'a>(app: &'a App) -> MutexGuard<'a, Model> {
    app.model.lock().unwrap_or_else(|e| e.into_inner())
}

/// Applies a change, saves it, redraws the overlay and tells the window.
fn commit(handle: &AppHandle, change: impl FnOnce(&mut Model)) -> Result<Snapshot, String> {
    let app = handle.state::<App>();
    let (snapshot, saved) = {
        let mut model = lock(&app);
        change(&mut model);
        let saved = storage::save_settings(&model.dir, &model.settings).map_err(|e| e.to_string());
        app.overlay.set(model.scene());
        (model.snapshot(), saved)
    };
    apply_zoom(handle);
    let _ = handle.emit("state", &snapshot);
    saved.map(|()| snapshot)
}

/// Hands the stored settings to the magnifier, starting it if it was just switched on.
#[cfg(windows)]
fn apply_zoom(handle: &AppHandle) {
    let app = handle.state::<App>();
    let (enabled, config) = {
        let model = lock(&app);
        (model.settings.zoom().zoom_enabled, model.zoom_config())
    };
    let mut slot = app.zoom.lock().unwrap_or_else(|e| e.into_inner());
    if !enabled {
        // Dropping it joins the thread and frees the model.
        *slot = None;
        return;
    }
    if let Ok(config) = serde_json::from_value(config) {
        let magnifier = slot.get_or_insert_with(zoom::Zoom::start);
        magnifier.set_config(config);
        // A magnifier started just now must learn that it is already wanted.
        magnifier.set_active(lock(&app).zooming);
    }
}

/// The magnifier is Windows only.
#[cfg(not(windows))]
fn apply_zoom(_: &AppHandle) {}

fn set_zooming(handle: &AppHandle, on: bool) {
    let app = handle.state::<App>();
    {
        let mut model = lock(&app);
        model.zooming = on;
        app.overlay.set(model.scene());
    }
    #[cfg(windows)]
    if let Some(zoom) = app.zoom.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
        zoom.set_active(on);
    };
}

/// Rescans the crosshair folder and tells the window the library changed.
fn reload_library(handle: &AppHandle) -> Result<Snapshot, String> {
    let snapshot = commit(handle, Model::reload)?;
    let _ = handle.emit("library", ());
    Ok(snapshot)
}

impl Model {
    fn cycle_loadout(&mut self, step: isize) -> bool {
        let Some(active) = self.active_profile() else { return false };
        let mut all = self.profiles();
        let switched = all.iter_mut().find(|p| p.game_id == active.game_id).is_some_and(|p| p.cycle_loadout(step));
        if switched {
            self.set_profiles(all);
        }
        switched
    }
}

fn cycle(model: &mut Model, step: isize, favorites: bool) {
    let ids: Vec<&str> = model
        .library
        .iter()
        .map(Definition::id)
        .filter(|id| !favorites || model.settings.favorite_style_ids.iter().any(|f| f == id))
        .collect();
    if ids.is_empty() {
        return;
    }
    let current = ids.iter().position(|id| *id == model.settings.selected_style_id);
    let next = match current {
        Some(i) => (i as isize + step).rem_euclid(ids.len() as isize) as usize,
        None => 0,
    };
    let id = ids[next].to_string();
    model.settings.selected_style_id = id;
}

fn on_overlay_event(handle: &AppHandle, event: Event, exe: &str) {
    if matches!(event, Event::ZoomOn | Event::ZoomOff) {
        set_zooming(handle, event == Event::ZoomOn);
        return;
    }
    if event == Event::Foreground {
        // Switching windows changes what is shown, not what is saved.
        let app = handle.state::<App>();
        let (snapshot, rezoom) = {
            let mut model = lock(&app);
            let before = (model.active_style_id(), model.active_profile().map(|p| p.game_id));
            let zoom = model.zoom_config();
            model.foreground = exe.to_string();
            app.overlay.set(model.scene());
            let changed = before != (model.active_style_id(), model.active_profile().map(|p| p.game_id));
            (changed.then(|| model.snapshot()), zoom != model.zoom_config())
        };
        if rezoom {
            apply_zoom(handle);
        }
        remembered_borderless(handle, exe);
        if let Some(snapshot) = snapshot {
            let _ = handle.emit("state", &snapshot);
        }
        return;
    }
    if matches!(event, Event::AdminGame | Event::ExclusiveGame) {
        game_notice(handle, event, exe);
        return;
    }
    let _ = commit(handle, |m| match event {
        Event::HotkeyTaken => {
            let text = format!("{exe} is already used by another program.");
            m.warnings.retain(|w| *w != text);
            m.warnings.insert(0, text);
        }
        Event::Unavailable => {
            m.platform.overlay = false;
            m.platform.hotkeys = false;
            m.platform.mouse = false;
            m.warnings.insert(0, exe.to_string());
        }
        Event::ToggleOverlay => m.settings.overlay_enabled = !m.settings.overlay_enabled,
        // In a game with several loadouts these keys switch between them.
        Event::NextStyle => if !m.cycle_loadout(1) { cycle(m, 1, false) },
        Event::PreviousStyle => if !m.cycle_loadout(-1) { cycle(m, -1, false) },
        Event::NextFavorite => cycle(m, 1, true),
        Event::ZoomStep(direction) => m.set_zoom_percent(Settings::stepped_zoom(m.zoom_percent(), direction)),
        Event::ZoomWheel(direction) => m.set_zoom_percent(Settings::wheel_zoom(m.zoom_percent(), direction)),
        Event::Foreground | Event::ZoomOn | Event::ZoomOff | Event::AdminGame | Event::ExclusiveGame => {}
    });
}

/// Keeps a note about the game in front for the window, once per game. Nothing is saved.
fn game_notice(handle: &AppHandle, event: Event, exe: &str) {
    let snapshot = {
        let app = handle.state::<App>();
        let mut model = lock(&app);
        let admin = event == Event::AdminGame;
        let declined = admin && model.settings.other.get("ask_admin").and_then(|v| v.as_bool()) == Some(false);
        if declined || !model.told.insert(format!("{admin} {exe}")) {
            return;
        }
        if admin {
            model.admin_game = exe.to_string();
        } else {
            model.exclusive_game = exe.to_string();
        }
        model.snapshot()
    };
    let _ = handle.emit("state", &snapshot);
    if event == Event::AdminGame {
        ask_quietly(handle);
    }
}

/// Puts the window on the taskbar and lets it flash, without taking focus from the game.
fn ask_quietly(handle: &AppHandle) {
    let window = handle.get_webview_window("main").or_else(|| window_builder(handle).visible(false).focused(false).build().ok());
    let Some(window) = window else { return };
    #[cfg(windows)]
    if !window.is_visible().unwrap_or(false) {
        if let Ok(hwnd) = window.hwnd() {
            use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, SW_SHOWMINNOACTIVE};
            unsafe { ShowWindow(hwnd.0 as _, SW_SHOWMINNOACTIVE) };
        }
    }
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
}

/// Closes the note about a game; `never` stops the administrator question for good.
#[tauri::command]
fn close_notice(handle: AppHandle, never: bool) -> Result<Snapshot, String> {
    commit(&handle, |m| {
        m.admin_game.clear();
        m.exclusive_game.clear();
        if never {
            m.settings.other.insert("ask_admin".into(), false.into());
        }
    })
}

/// Only ever called from the user's click; Windows then asks for consent itself.
#[tauri::command]
fn restart_as_admin(handle: AppHandle) -> Result<(), String> {
    #[cfg(windows)]
    {
        platform::restart_as_admin()?;
        handle.exit(0);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = handle;
        Err("This is only needed on Windows.".into())
    }
}

/// A game the user asked to keep borderless gets it again when it comes to the front.
fn remembered_borderless(handle: &AppHandle, exe: &str) {
    #[cfg(windows)]
    {
        let wanted = {
            let app = handle.state::<App>();
            let model = lock(&app);
            model.active_profile().is_some() && model.borderless_games().iter().any(|name| name == exe)
        };
        if wanted && borderless::apply_front(Some(exe)).is_ok() {
            emit_borderless(handle);
        }
    }
    #[cfg(not(windows))]
    let _ = (handle, exe);
}

fn borderless_now(handle: &AppHandle) -> Borderless {
    let app = handle.state::<App>();
    let model = lock(&app);
    #[allow(unused_mut)]
    let mut state = Borderless {
        message: model.borderless_message.clone(),
        remembered: model.borderless_games(),
        ..Borderless::default()
    };
    #[cfg(windows)]
    {
        let profiles = model.profiles();
        state.counting = borderless::counting();
        state.windows = borderless::changed()
            .into_iter()
            .map(|w| cc_core::api::BorderlessWindow {
                id: w.id as i64,
                game: profiles.iter().any(|p| p.enabled && p.matches(&w.exe)),
                title: w.title,
                exe: w.exe,
            })
            .collect();
    }
    state
}

fn emit_borderless(handle: &AppHandle) {
    let _ = handle.emit("borderless", &borderless_now(handle));
}

#[tauri::command]
fn borderless_state(handle: AppHandle) -> Borderless {
    borderless_now(&handle)
}

/// Starts the countdown; the window in front when it ends is changed.
#[tauri::command]
fn borderless_start(handle: AppHandle) -> Borderless {
    lock(&handle.state::<App>()).borderless_message.clear();
    #[cfg(windows)]
    {
        let done = handle.clone();
        borderless::countdown(move |message| {
            lock(&done.state::<App>()).borderless_message = message;
            emit_borderless(&done);
        });
        // The countdown thread needs a moment to open its window.
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    borderless_now(&handle)
}

#[tauri::command]
fn borderless_cancel() {
    #[cfg(windows)]
    borderless::cancel();
}

#[tauri::command]
fn borderless_restore(handle: AppHandle, id: i64) -> Result<Borderless, String> {
    #[cfg(windows)]
    borderless::restore(id as isize)?;
    #[cfg(not(windows))]
    let _ = id;
    lock(&handle.state::<App>()).borderless_message.clear();
    Ok(borderless_now(&handle))
}

#[tauri::command]
fn borderless_remember(handle: AppHandle, exe: String, on: bool) -> Result<Borderless, String> {
    commit(&handle, |m| {
        let mut all = m.borderless_games();
        all.retain(|name| *name != exe);
        if on {
            all.push(exe.clone());
        }
        m.settings.other.insert("borderless_games".into(), all.into());
    })?;
    Ok(borderless_now(&handle))
}

#[tauri::command]
fn get_snapshot(app: State<App>) -> Snapshot {
    lock(&app).snapshot()
}

#[tauri::command]
fn get_library(app: State<App>) -> Vec<Definition> {
    lock(&app).library.clone()
}

#[tauri::command]
fn set_overlay(handle: AppHandle, on: bool) -> Result<Snapshot, String> {
    commit(&handle, |m| m.settings.overlay_enabled = on)
}

#[tauri::command]
fn select_style(handle: AppHandle, id: String) -> Result<Snapshot, String> {
    commit(&handle, |m| {
        if m.definition(&id).is_some() {
            m.settings.selected_style_id = id.clone();
            m.settings.touch_recent(&id);
        }
    })
}

#[tauri::command]
fn toggle_favorite(handle: AppHandle, id: String) -> Result<Snapshot, String> {
    commit(&handle, |m| m.settings.toggle_favorite(&id))
}

#[tauri::command]
fn set_prefs(handle: AppHandle, prefs: Prefs) -> Result<Snapshot, String> {
    if let Some(on) = prefs.startup {
        platform::set_startup(on)?;
    }
    commit(&handle, |m| {
        let s = &mut m.settings;
        if let Some(v) = prefs.size {
            s.global_size_percent = v.clamp(50, 200);
        }
        if let Some(v) = prefs.accent.filter(|v| storage::parse_hex(v).is_some()) {
            s.accent_color = v;
        }
        if let Some(v) = prefs.theme.filter(|v| ["light", "dark", "system"].contains(&v.as_str())) {
            s.theme_mode = v;
        }
        if let Some(v) = prefs.reduced_motion {
            s.accessibility.reduced_motion = v;
        }
        if let Some(v) = prefs.ads_enabled {
            s.reactive.ads_enabled = Some(v);
            // 1.x reads this one.
            s.reactive.hide_on_ads = v && s.reactive.ads_action == AdsAction::Hide;
        }
        if let Some(v) = prefs.ads_mode {
            s.reactive.ads_mode = v;
        }
        if let Some(v) = prefs.ads_action {
            s.reactive.ads_action = v;
            s.reactive.hide_on_ads = s.reactive.ads_on() && v == AdsAction::Hide;
        }
        if let Some(v) = prefs.ads_style_id {
            s.reactive.ads_style_id = v;
        }
        if let Some(v) = prefs.startup {
            s.run_on_startup_tray = v;
        }
        if let Some(v) = prefs.offset_x {
            s.offset_x = v.clamp(-128, 128);
        }
        if let Some(v) = prefs.offset_y {
            s.offset_y = v.clamp(-128, 128);
        }
        if let Some(v) = prefs.gray_on_bright {
            s.other.insert("gray_on_bright".into(), v.into());
        }
        if let Some(v) = prefs.fullscreen_only {
            s.other.insert("auto_enable_on_fullscreen".into(), v.into());
        }
        if let Some(v) = prefs.pulse {
            s.reactive.enabled = v;
            s.reactive.fire_pulse = v;
        }
        if let Some(v) = prefs.pulse_amplitude {
            s.reactive.fire_amplitude_percent = v.clamp(0, 100);
        }
        if let Some(v) = prefs.fire_key {
            s.reactive.other.insert("fire_key_sequence".into(), v.trim().into());
        }
        if let Some(v) = prefs.fire_cadence_ms {
            s.reactive.other.insert("fire_cadence_ms".into(), v.min(1000).into());
        }
        if let Some(v) = prefs.gap_expansion {
            s.reactive.other.insert("gap_expansion".into(), v.into());
        }
        if let Some(v) = prefs.opacity_pulse {
            s.reactive.other.insert("opacity_pulse".into(), v.into());
        }
        if let Some(v) = prefs.auto_update {
            s.other.insert("auto_update_on_startup".into(), v.into());
        }
        if let Some(v) = prefs.hotkeys {
            s.set_hotkeys(&v);
        }
    })
}

/// Applies a change to collections or tags, passing its refusal on to the window.
fn organizing(handle: &AppHandle, change: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<Snapshot, String> {
    let mut outcome = Ok(());
    let snapshot = commit(handle, |m| outcome = change(&mut m.settings))?;
    outcome.map(|()| snapshot)
}

#[tauri::command]
fn create_collection(handle: AppHandle, name: String, styles: Vec<String>) -> Result<Snapshot, String> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
    organizing(&handle, |s| organize::create_collection(s, &name, &styles, stamp).map(drop))
}

#[tauri::command]
fn delete_collection(handle: AppHandle, id: String) -> Result<Snapshot, String> {
    commit(&handle, |m| organize::delete_collection(&mut m.settings, &id))
}

#[tauri::command]
fn rename_collection(handle: AppHandle, id: String, name: String) -> Result<Snapshot, String> {
    organizing(&handle, |s| organize::rename_collection(s, &id, &name))
}

#[tauri::command]
fn collection_members(handle: AppHandle, id: String, styles: Vec<String>, add: bool) -> Result<Snapshot, String> {
    organizing(&handle, |s| organize::set_members(s, &id, &styles, add))
}

#[tauri::command]
fn set_tags(handle: AppHandle, id: String, tags: Vec<String>) -> Result<Snapshot, String> {
    commit(&handle, |m| organize::set_tags(&mut m.settings, &id, &tags))
}

#[tauri::command]
fn get_screens() -> Vec<Screen> {
    platform::screens()
}

/// An offset for one screen; without one the screen follows the shared offset again.
#[tauri::command]
fn set_monitor_offset(handle: AppHandle, screen: String, offset: Option<(i32, i32)>) -> Result<Snapshot, String> {
    if !screen.strip_prefix("screen:").is_some_and(|n| n.parse::<u8>().is_ok()) {
        return Err("Unknown screen".into());
    }
    commit(&handle, |m| m.settings.set_monitor_offset(&screen, offset))
}

#[tauri::command]
fn preview_backup(app: State<App>) -> BackupPreview {
    let model = lock(&app);
    storage::preview_backup(&model.dir, &model.settings)
}

/// The settings in use become the new backup, so a restore can be taken back.
#[tauri::command]
fn restore_backup(handle: AppHandle, fingerprint: String) -> Result<Snapshot, String> {
    let (restored, startup) = {
        let app = handle.state::<App>();
        let model = lock(&app);
        let restored = storage::read_backup(&model.dir, &fingerprint).map_err(|e| e.to_string())?;
        (restored, model.settings.run_on_startup_tray)
    };
    if restored.run_on_startup_tray != startup {
        platform::set_startup(restored.run_on_startup_tray)?;
    }
    let snapshot = commit(&handle, |m| {
        m.settings = restored;
        m.zoom_override = None;
        m.reload();
    })?;
    let _ = handle.emit("library", ());
    Ok(snapshot)
}

#[tauri::command]
fn reset_settings(handle: AppHandle) -> Result<Snapshot, String> {
    commit(&handle, |m| {
        // Keep the user's library location, favourites and game profiles.
        let old = std::mem::take(&mut m.settings);
        m.settings.crosshair_storage_path = old.crosshair_storage_path;
        m.settings.favorite_style_ids = old.favorite_style_ids;
        m.settings.other = old.other;
    })
}

#[tauri::command]
fn save_variant(handle: AppHandle, definition: Definition) -> Result<String, String> {
    let root = PathBuf::from(&lock(&handle.state::<App>()).settings.crosshair_storage_path);
    let id = storage::save_custom(&root, definition).map_err(|e| e.to_string())?;
    reload_library(&handle)?;
    select_style(handle, id.clone())?;
    Ok(id)
}

/// The drawing behind a crosshair: a grid one opens with its layers, any other shape is traced.
#[tauri::command]
fn load_drawing(app: State<App>, id: String) -> Result<Drawing, String> {
    let model = lock(&app);
    let def = model.definition(&id).ok_or("Unknown crosshair")?;
    if def.style.shape != Shape::CustomGrid {
        // Saving this one makes a new drawing and leaves the original alone.
        return Ok(cc_core::creator::converted(&def.style));
    }
    let file = def.source_path.as_deref().map(PathBuf::from).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("chgrid")));
    match file {
        Some(path) => {
            let mut drawing = storage::read_drawing(&path).map_err(|e| e.to_string())?;
            drawing.style_id = id.clone();
            Ok(drawing)
        }
        // Saving this one makes a new drawing and leaves the original alone.
        None => Ok(Drawing::from_style(&def.style)),
    }
}

#[tauri::command]
fn save_drawing(handle: AppHandle, drawing: Drawing) -> Result<String, String> {
    let id = {
        let app = handle.state::<App>();
        let model = lock(&app);
        let root = PathBuf::from(&model.settings.crosshair_storage_path);
        let existing = model
            .definition(&drawing.style_id)
            .filter(|d| d.source_type == "creator")
            .and_then(|d| d.source_path.as_deref())
            .map(PathBuf::from);
        let taken: Vec<&str> = model.library.iter().map(Definition::id).collect();
        storage::save_drawing(&root, drawing, existing.as_deref(), &taken).map_err(|e| e.to_string())?
    };
    reload_library(&handle)?;
    select_style(handle, id.clone())?;
    Ok(id)
}

/// Only files the user created can be removed, and they are moved aside so Undo works.
#[tauri::command]
fn delete_style(handle: AppHandle, id: String) -> Result<String, String> {
    let (root, path) = {
        let app = handle.state::<App>();
        let model = lock(&app);
        let def = model.definition(&id).ok_or("Unknown crosshair")?;
        let path = def.source_path.clone().ok_or("Built-in crosshairs cannot be deleted")?;
        if !["custom", "creator"].contains(&def.source_type.as_str()) {
            return Err("Only your own saved crosshairs can be deleted here".into());
        }
        (PathBuf::from(&model.settings.crosshair_storage_path), PathBuf::from(path))
    };
    let trash = root.join(".trash");
    std::fs::create_dir_all(&trash).map_err(|e| e.to_string())?;
    let relative = path.strip_prefix(&root).map_err(|_| "File is outside the library")?;
    let token = relative.to_string_lossy().replace(['\\', '/'], "~");
    std::fs::rename(&path, trash.join(&token)).map_err(|e| e.to_string())?;
    reload_library(&handle)?;
    Ok(token)
}

#[tauri::command]
fn restore_style(handle: AppHandle, token: String) -> Result<Snapshot, String> {
    if token.contains(['\\', '/']) || token.split('~').any(|part| part == ".." || part.contains(':')) {
        return Err("Invalid undo token".into());
    }
    let root = PathBuf::from(&lock(&handle.state::<App>()).settings.crosshair_storage_path);
    let target = token.split('~').fold(root.clone(), |p, part| p.join(part));
    std::fs::rename(root.join(".trash").join(&token), target).map_err(|e| e.to_string())?;
    reload_library(&handle)
}

#[tauri::command]
async fn import_files(handle: AppHandle) -> Result<usize, String> {
    let Some(files) = handle
        .dialog()
        .file()
        .add_filter("Crosshairs", &["xhair", "xpack", "chgrid", "chpack"])
        .blocking_pick_files()
    else {
        return Ok(0);
    };
    let root = PathBuf::from(&lock(&handle.state::<App>()).settings.crosshair_storage_path);
    let mut count = 0;
    let mut errors = Vec::new();
    for file in files {
        let path = file.into_path().map_err(|e| e.to_string())?;
        match storage::import_file(&root, &path) {
            Ok(n) => count += n,
            Err(e) => errors.push(format!("{}: {e}", path.file_name().unwrap_or_default().to_string_lossy())),
        }
    }
    reload_library(&handle)?;
    if errors.is_empty() { Ok(count) } else { Err(errors.join("\n")) }
}

#[tauri::command]
async fn export_styles(handle: AppHandle, ids: Vec<String>) -> Result<bool, String> {
    let defs: Vec<Definition> = {
        let app = handle.state::<App>();
        let model = lock(&app);
        ids.iter().filter_map(|id| model.definition(id).cloned()).collect()
    };
    let first = defs.first().ok_or("Nothing selected")?;
    let (ext, name) = if defs.len() == 1 {
        ("xhair", storage::slug(first.id()))
    } else {
        ("xpack", "crosshairs".to_string())
    };
    let Some(file) = handle
        .dialog()
        .file()
        .add_filter("Crosshair", &[ext])
        .set_file_name(format!("{name}.{ext}"))
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let refs: Vec<&Definition> = defs.iter().collect();
    storage::export_file(&path, &refs).map_err(|e| e.to_string())?;
    Ok(true)
}

#[tauri::command]
async fn scan_games() -> Vec<Profile> {
    games::scan()
}

#[tauri::command]
fn set_game(handle: AppHandle, profile: Profile, style_id: String, enabled: bool) -> Result<Snapshot, String> {
    commit(&handle, |m| {
        let mut all = m.profiles();
        let index = all.iter().position(|p| p.game_id == profile.game_id).unwrap_or_else(|| {
            all.push(profile.clone());
            all.len() - 1
        });
        all[index].set_crosshair(&style_id);
        all[index].enabled = enabled;
        m.set_profiles(all);
    })
}

#[tauri::command]
fn set_loadouts(handle: AppHandle, profile: Profile, loadouts: Vec<Loadout>, active: String) -> Result<Snapshot, String> {
    commit(&handle, |m| {
        let mut all = m.profiles();
        let index = all.iter().position(|p| p.game_id == profile.game_id).unwrap_or_else(|| {
            all.push(profile.clone());
            all.len() - 1
        });
        all[index].set_loadouts(&loadouts, &active);
        m.zoom_override = None;
        m.set_profiles(all);
    })
}

#[tauri::command]
async fn add_game(handle: AppHandle) -> Result<Snapshot, String> {
    let dialog = handle.dialog().file();
    #[cfg(windows)]
    let dialog = dialog.add_filter("Game", &["exe"]);
    let Some(file) = dialog.blocking_pick_file() else {
        return Ok(lock(&handle.state::<App>()).snapshot());
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    // A macOS bundle is picked as `Name.app`, while the running program is called `Name`.
    let exe = if cfg!(target_os = "macos") && path.extension().is_some_and(|e| e == "app") {
        stem.to_lowercase()
    } else {
        path.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
    };
    commit(&handle, |m| {
        let mut all = m.profiles();
        let game_id = format!("manual:{}", stem.to_lowercase());
        if !all.iter().any(|p| p.game_id == game_id) {
            all.push(Profile {
                game_id,
                title: stem,
                source: "manual".into(),
                executable_names: vec![exe],
                executable_path: path.to_string_lossy().into_owned(),
                style_id: m.settings.selected_style_id.clone(),
                enabled: true,
                ..Profile::default()
            });
        }
        m.set_profiles(all);
    })
}

#[tauri::command]
fn open_library_folder(app: State<App>) -> Result<(), String> {
    let path = lock(&app).settings.crosshair_storage_path.clone();
    std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    platform::open_folder(&path)
}

/// Looks for a newer release. Nothing is downloaded until the user asks.
#[cfg(windows)]
#[tauri::command]
async fn check_update(handle: AppHandle) -> Result<Option<UpdateInfo>, String> {
    let found = tauri::async_runtime::spawn_blocking(|| updater::check(env!("CARGO_PKG_VERSION")))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    let info = found.as_ref().map(|u| UpdateInfo { version: u.version.clone(), notes: u.notes.clone() });
    *handle.state::<App>().update.lock().unwrap_or_else(|e| e.into_inner()) = found;
    Ok(info)
}

#[cfg(windows)]
#[tauri::command]
async fn install_update(handle: AppHandle) -> Result<(), String> {
    let update = handle
        .state::<App>()
        .update
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .ok_or("Check for updates first")?;
    let progress = handle.clone();
    let installer = tauri::async_runtime::spawn_blocking(move || {
        let mut shown = 101;
        updater::download(&update, |done, total| {
            let percent = done * 100 / total.max(1);
            if percent != shown {
                shown = percent;
                let _ = progress.emit("update-progress", percent);
            }
        })
    })
    .await
    .map_err(|e| e.to_string())?
    .map_err(|e| e.to_string())?;
    updater::launch(&installer).map_err(|e| e.to_string())?;
    handle.exit(0);
    Ok(())
}

#[cfg(not(windows))]
const NO_UPDATES: &str = "In-app updates are Windows only. Get new versions from the project's releases page.";

#[cfg(not(windows))]
#[tauri::command]
async fn check_update() -> Result<Option<UpdateInfo>, String> {
    Err(NO_UPDATES.into())
}

#[cfg(not(windows))]
#[tauri::command]
async fn install_update() -> Result<(), String> {
    Err(NO_UPDATES.into())
}

/// Takes and drops a 2 by 2 pixel picture of every screen; nothing is kept.
#[tauri::command]
fn probe_displays() -> Vec<DisplayProbe> {
    platform::probe_displays()
}

/// The report as text, so it can be read before it is saved anywhere.
#[tauri::command]
fn diagnostics_report(app: State<App>) -> String {
    let (zoom, overlay, platform) = {
        let model = lock(&app);
        (model.settings.zoom(), model.settings.overlay_enabled, model.platform.clone())
    };
    #[cfg(windows)]
    let status = app.zoom.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|z| z.status());
    #[cfg(windows)]
    let live = status.map(|s| {
        serde_json::json!({
            "backend": s.backend, "model": s.model, "captureSide": s.capture_side, "outputSide": s.output_side,
            "outputFps": s.fps, "frameP50Ms": s.frame_p50_ms, "frameP95Ms": s.frame_p95_ms,
            "lastFrameMs": s.last_frame_ms, "frames": s.frames, "error": s.error,
        })
    });
    #[cfg(not(windows))]
    let live: Option<serde_json::Value> = None;
    // Only settings of the magnifier and the screens: no names, paths, games or screen content.
    let report = serde_json::json!({
        "format": "crosshair-overlay-diagnostics-v1",
        "appVersion": env!("CARGO_PKG_VERSION"),
        "system": platform.os,
        "crosshairEnabled": overlay,
        "zoom": {
            "enabled": zoom.zoom_enabled, "livePreview": zoom.live_enabled, "mode": zoom.runtime_mode,
            "percent": zoom.zoom_percent, "live": live,
        },
        "displays": platform::probe_displays(),
    });
    serde_json::to_string_pretty(&report).unwrap_or_default()
}

#[tauri::command]
async fn save_report(handle: AppHandle, text: String) -> Result<bool, String> {
    let Some(file) = handle
        .dialog()
        .file()
        .add_filter("Report", &["json"])
        .set_file_name("crosshair-diagnostics.json")
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Opens one of the two sources of the guidance in the browser; no other address can be asked for.
#[tauri::command]
fn open_guide(game: String) -> Result<(), String> {
    let url = match game.as_str() {
        "cs2" => "https://www.counter-strike.net/news/updates?l=english",
        "valorant" => "https://playvalorant.com/en-us/news/game-updates/valorant-patch-notes-1-07/",
        _ => return Err("Unknown page".into()),
    };
    platform::open_folder(url)
}

#[cfg(windows)]
#[tauri::command]
fn set_zoom(handle: AppHandle, zoom: ZoomSettings) -> Result<Snapshot, String> {
    let mut zoom = zoom;
    zoom.zoom_percent = zoom.zoom_percent.clamp(200, 1600);
    zoom.position_x_percent = zoom.position_x_percent.min(100);
    zoom.position_y_percent = zoom.position_y_percent.min(100);
    zoom.animation_duration_ms = zoom.animation_duration_ms.min(5000);
    zoom.cleanup_radius = zoom.cleanup_radius.clamp(1, 24);
    zoom.cleanup_strength = zoom.cleanup_strength.min(100);
    commit(&handle, |m| m.settings.set_zoom(&zoom))
}

#[cfg(not(windows))]
#[tauri::command]
fn set_zoom(_zoom: ZoomSettings) -> Result<Snapshot, String> {
    Err("The zoom magnifier is only available on Windows.".into())
}

#[cfg(windows)]
#[tauri::command]
fn zoom_status(app: State<App>) -> Option<ZoomStatus> {
    app.zoom.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|z| {
        let s = z.status();
        ZoomStatus {
            backend: s.backend.into(),
            last_frame_ms: s.last_frame_ms,
            error: s.error,
            model: s.model.into(),
            capture_side: s.capture_side,
            output_side: s.output_side,
            fps: s.fps,
            frame_p50_ms: s.frame_p50_ms,
            frame_p95_ms: s.frame_p95_ms,
            frames: s.frames,
        }
    })
}

#[cfg(not(windows))]
#[tauri::command]
fn zoom_status() -> Option<ZoomStatus> {
    None
}

fn show_window(handle: &AppHandle) {
    if let Some(window) = handle.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        return;
    }
    let _ = window_builder(handle).build();
}

fn window_builder(handle: &AppHandle) -> WebviewWindowBuilder<'_, tauri::Wry, AppHandle> {
    WebviewWindowBuilder::new(handle, "main", WebviewUrl::default())
        .title("ccrosshair")
        .inner_size(1180.0, 780.0)
        .min_inner_size(900.0, 600.0)
        .background_color(tauri::window::Color(12, 15, 14, 255))
}

fn main() {
    let data_dir = std::env::var_os("CROSSHAIR_DATA_DIR").map(PathBuf::from).unwrap_or_else(storage::app_dir);
    let start_hidden = std::env::args().any(|a| a == "--tray-start");

    platform::wait_for_previous();

    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|handle, _, _| show_window(handle)))
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            get_snapshot, get_library, set_overlay, select_style, toggle_favorite, set_prefs,
            reset_settings, preview_backup, restore_backup, get_screens, set_monitor_offset, create_collection, rename_collection, delete_collection, collection_members, set_tags, save_variant, load_drawing, save_drawing, delete_style, restore_style, import_files, export_styles,
            scan_games, set_game, set_loadouts, add_game, open_library_folder, check_update, install_update, set_zoom, zoom_status,
            probe_displays, diagnostics_report, save_report, open_guide, close_notice, restart_as_admin,
            borderless_state, borderless_start, borderless_cancel, borderless_restore, borderless_remember,
        ])
        .setup(move |app| {
            // A menu bar app: no Dock icon, and the crosshair may float over full screen apps.
            #[cfg(target_os = "macos")]
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            let handle = app.handle().clone();
            let (settings, warning) = storage::load_settings(&data_dir);
            let mut model = Model {
                dir: data_dir.clone(),
                settings,
                library: Vec::new(),
                warnings: Vec::new(),
                foreground: String::new(),
                zooming: false,
                zoom_override: None,
                platform: platform::detect(),
                admin_game: String::new(),
                exclusive_game: String::new(),
                told: Default::default(),
                borderless_message: String::new(),
            };
            model.reload();
            model.warnings.extend(warning);

            let events = handle.clone();
            let overlay = Overlay::start(Box::new(move |event, exe| {
                // The overlay thread must never wait on the app, so hand the work off.
                let (handle, exe) = (events.clone(), exe.to_string());
                let _ = events.run_on_main_thread(move || on_overlay_event(&handle, event, &exe));
            }));
            overlay.set(model.scene());
            // The host must be able to read the tray icon, which a Flatpak's /tmp does not allow.
            #[cfg(target_os = "linux")]
            let tray_dir = model.dir.join("tray");
            app.manage(App {
                model: Mutex::new(model),
                overlay,
                #[cfg(windows)]
                update: Mutex::default(),
                #[cfg(windows)]
                zoom: Mutex::default(),
            });
            apply_zoom(&handle);

            let open = MenuItem::with_id(app, "open", "Open", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", "Toggle crosshair", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            #[cfg(windows)]
            let restore = MenuItem::with_id(app, "restore", "Restore borderless windows", true, None::<&str>)?;
            #[cfg(windows)]
            let menu = Menu::with_items(app, &[&open, &toggle, &restore, &quit])?;
            #[cfg(not(windows))]
            let menu = Menu::with_items(app, &[&open, &toggle, &quit])?;
            let mut tray = TrayIconBuilder::new()
                .tooltip("ccrosshair")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|handle, event| match event.id().as_ref() {
                    "open" => show_window(handle),
                    "toggle" => on_overlay_event(handle, Event::ToggleOverlay, ""),
                    "quit" => handle.exit(0),
                    #[cfg(windows)]
                    "restore" => {
                        borderless::restore_all();
                        emit_borderless(handle);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        show_window(tray.app_handle());
                    }
                });
            #[cfg(target_os = "linux")]
            {
                tray = tray.temp_dir_path(tray_dir);
            }
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            if !start_hidden {
                show_window(&handle);
            }
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("failed to start Crosshair Overlay")
        .run(|_handle, event| {
            // Games keep nothing of ours after the app is gone.
            #[cfg(windows)]
            if let tauri::RunEvent::Exit = event {
                borderless::restore_all();
            }
            // Opening the app again from Finder asks the running copy for its window.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { .. } = event {
                show_window(_handle);
                return;
            }
            // Closing the window frees the webview; the overlay and tray keep running.
            if let tauri::RunEvent::ExitRequested { code: None, api, .. } = event {
                api.prevent_exit();
            }
        });
}
