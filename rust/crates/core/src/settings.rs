//! The same `settings.json` the Python app writes. Anything this version does not use yet is kept
//! in `other` and written back unchanged, so switching between the two loses nothing.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Accessibility {
    pub reduced_motion: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Accessibility {
    fn default() -> Self {
        Self { reduced_motion: false, other: Map::new() }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdsMode {
    #[default]
    Hold,
    Toggle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AdsAction {
    #[default]
    Hide,
    Swap,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Reactive {
    /// Master switch for fire effects, as in 1.x.
    pub enabled: bool,
    pub fire_pulse: bool,
    pub fire_amplitude_percent: i32,
    pub fire_duration_ms: i32,
    /// Right mouse aiming. Absent in files from 1.x, where `hide_on_ads` carried the meaning.
    pub ads_enabled: Option<bool>,
    pub ads_mode: AdsMode,
    pub ads_action: AdsAction,
    pub ads_style_id: String,
    pub hide_on_ads: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Reactive {
    fn default() -> Self {
        Self {
            enabled: false,
            fire_pulse: true,
            fire_amplitude_percent: 18,
            fire_duration_ms: 120,
            ads_enabled: None,
            ads_mode: AdsMode::default(),
            ads_action: AdsAction::default(),
            ads_style_id: String::new(),
            hide_on_ads: false,
            other: Map::new(),
        }
    }
}

impl Reactive {
    pub fn pulse_on(&self) -> bool {
        self.enabled && self.fire_pulse
    }

    pub fn ads_on(&self) -> bool {
        self.ads_enabled.unwrap_or(self.hide_on_ads)
    }

    /// The optional key that counts like the left button (1.x `fire_key_sequence`).
    pub fn fire_key(&self) -> String {
        self.other.get("fire_key_sequence").and_then(Value::as_str).unwrap_or_default().to_string()
    }

    /// Repeat while firing is held; 0 means on the press only.
    pub fn fire_cadence_ms(&self) -> u32 {
        self.other.get("fire_cadence_ms").and_then(Value::as_i64).unwrap_or(0).clamp(0, 1000) as u32
    }

    pub fn gap_expansion(&self) -> bool {
        self.other.get("gap_expansion").and_then(Value::as_bool).unwrap_or(true)
    }

    pub fn opacity_pulse(&self) -> bool {
        self.other.get("opacity_pulse").and_then(Value::as_bool).unwrap_or(false)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub schema_version: u32,
    pub theme_mode: String,
    pub accent_color: String,
    pub selected_style_id: String,
    pub overlay_enabled: bool,
    pub selected_size_percent: i32,
    pub global_size_percent: i32,
    pub crosshair_storage_path: String,
    pub favorite_style_ids: Vec<String>,
    pub recent_style_ids: Vec<String>,
    pub run_on_startup_tray: bool,
    pub accessibility: Accessibility,
    pub reactive: Reactive,
    /// Moves the crosshair away from the screen centre, in pixels.
    pub offset_x: i32,
    pub offset_y: i32,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            schema_version: 8,
            theme_mode: "system".into(),
            accent_color: "#A923E2".into(),
            selected_style_id: "classic_cross".into(),
            overlay_enabled: true,
            selected_size_percent: 100,
            global_size_percent: 100,
            crosshair_storage_path: String::new(),
            favorite_style_ids: Vec::new(),
            recent_style_ids: Vec::new(),
            run_on_startup_tray: false,
            accessibility: Accessibility::default(),
            reactive: Reactive::default(),
            offset_x: 0,
            offset_y: 0,
            other: Map::new(),
        }
    }
}

/// The magnifier, stored under `beta_zoom` with the names 1.x uses.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoomSettings {
    pub zoom_enabled: bool,
    pub hotkey_sequence: String,
    pub activation_mode: String,
    pub zoom_percent: u32,
    pub runtime_mode: String,
    pub position_x_percent: u8,
    pub position_y_percent: u8,
    pub hide_crosshair_when_zoomed: bool,
    pub zoom_in_hotkey_sequence: String,
    pub zoom_out_hotkey_sequence: String,
    pub zoom_reset_hotkey_sequence: String,
    pub animation_enabled: bool,
    pub animation_duration_ms: u32,
    /// Covers the game's own crosshair in the zoom picture, while a game profile is active.
    pub cleanup_enabled: bool,
    pub cleanup_radius: u32,
    pub cleanup_strength: u32,
    pub cleanup_preview: bool,
    /// The zoom window stays on screen without holding the key.
    pub live_enabled: bool,
    /// "same_as_game" or `screen:<number>`, the main screen first.
    pub target_monitor_id: String,
    /// Keeps the mouse wheel from the game while it changes the magnification.
    pub consume_mouse_wheel: bool,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for ZoomSettings {
    fn default() -> Self {
        Self {
            zoom_enabled: false,
            hotkey_sequence: "N".into(),
            activation_mode: "hold".into(),
            zoom_percent: 200,
            runtime_mode: "balanced".into(),
            position_x_percent: 50,
            position_y_percent: 50,
            hide_crosshair_when_zoomed: false,
            zoom_in_hotkey_sequence: "CTRL+ALT+RIGHT".into(),
            zoom_out_hotkey_sequence: "CTRL+ALT+LEFT".into(),
            zoom_reset_hotkey_sequence: "CTRL+ALT+HOME".into(),
            animation_enabled: false,
            animation_duration_ms: 180,
            cleanup_enabled: false,
            cleanup_radius: 5,
            cleanup_strength: 100,
            cleanup_preview: false,
            live_enabled: false,
            target_monitor_id: "same_as_game".into(),
            consume_mouse_wheel: false,
            other: Map::new(),
        }
    }
}

/// Show/hide, next, previous, next favorite: (stored under `reactive`, key, default).
pub const HOTKEYS: [(bool, &str, &str); 4] = [
    (true, "emergency_hotkey", "CTRL+ALT+H"),
    (false, "quick_switch_next_hotkey", "CTRL+ALT+UP"),
    (false, "quick_switch_previous_hotkey", "CTRL+ALT+DOWN"),
    (false, "quick_switch_favorite_hotkey", "CTRL+ALT+F"),
];

impl Settings {
    pub fn hotkeys(&self) -> [String; 4] {
        HOTKEYS.map(|(reactive, key, fallback)| {
            let map = if reactive { &self.reactive.other } else { &self.other };
            map.get(key).and_then(Value::as_str).unwrap_or(fallback).to_string()
        })
    }

    pub fn set_hotkeys(&mut self, keys: &[String; 4]) {
        for ((reactive, key, _), text) in HOTKEYS.iter().zip(keys) {
            let map = if *reactive { &mut self.reactive.other } else { &mut self.other };
            map.insert((*key).into(), text.as_str().into());
        }
    }

    /// Offsets of single screens, keyed `screen:<number>` with the main screen first, as in 1.x.
    pub fn monitor_offsets(&self) -> BTreeMap<String, (i32, i32)> {
        let axis = |v: &Value| v.as_i64().filter(|n| (-128..=128).contains(n)).map(|n| n as i32);
        let map = self.other.get("monitor_offsets").and_then(Value::as_object);
        map.into_iter()
            .flatten()
            .filter_map(|(id, v)| Some((id.clone(), (axis(&v["x"])?, axis(&v["y"])?))))
            .collect()
    }

    /// The screen's own offset, else the shared one.
    pub fn offset_for(&self, screen: &str) -> (i32, i32) {
        self.monitor_offsets().get(screen).copied().unwrap_or((self.offset_x, self.offset_y))
    }

    /// `None` returns the screen to the shared offset.
    pub fn set_monitor_offset(&mut self, screen: &str, offset: Option<(i32, i32)>) {
        let slot = self.other.entry("monitor_offsets").or_insert_with(|| Value::Object(Map::new()));
        if !slot.is_object() {
            *slot = Value::Object(Map::new());
        }
        let Some(map) = slot.as_object_mut() else { return };
        match offset {
            Some((x, y)) => {
                map.insert(screen.into(), serde_json::json!({ "x": x.clamp(-128, 128), "y": y.clamp(-128, 128) }));
            }
            None => {
                map.remove(screen);
            }
        }
    }

    /// 1.x calls this `auto_enable_on_fullscreen`.
    pub fn fullscreen_only(&self) -> bool {
        self.other.get("auto_enable_on_fullscreen").and_then(Value::as_bool).unwrap_or(false)
    }

    /// Turn a light crosshair gray over a bright background. On unless switched off.
    pub fn gray_on_bright(&self) -> bool {
        self.other.get("gray_on_bright").and_then(Value::as_bool).unwrap_or(true)
    }

    pub fn zoom(&self) -> ZoomSettings {
        self.other
            .get("beta_zoom")
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default()
    }

    pub fn set_zoom(&mut self, zoom: &ZoomSettings) {
        if let Ok(value) = serde_json::to_value(zoom) {
            self.other.insert("beta_zoom".into(), value);
        }
    }

    /// Magnification after one press of the zoom in (1), zoom out (-1) or reset (0) key.
    pub fn stepped_zoom(current: u32, direction: i8) -> u32 {
        match direction {
            0 => 200,
            d => (current as i64 + 100 * d.signum() as i64).clamp(200, 1600) as u32,
        }
    }

    /// Magnification after one notch of the mouse wheel: 25% steps, as in 1.x.
    pub fn wheel_zoom(current: u32, direction: i8) -> u32 {
        (current as i64 + 25 * direction.signum() as i64).clamp(200, 1600) as u32
    }

    pub fn effective_size_percent(&self) -> i32 {
        let combined =
            (self.selected_size_percent as f32 * self.global_size_percent as f32 / 100.0).round();
        (combined as i32).clamp(50, 220)
    }

    pub fn touch_recent(&mut self, id: &str) {
        self.recent_style_ids.retain(|x| x != id);
        self.recent_style_ids.insert(0, id.to_string());
        self.recent_style_ids.truncate(50);
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        match self.favorite_style_ids.iter().position(|x| x == id) {
            Some(i) => {
                self.favorite_style_ids.remove(i);
            }
            None => self.favorite_style_ids.push(id.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_without_its_own_offset_uses_the_shared_one() {
        let mut s: Settings = serde_json::from_str(
            r#"{"offset_x":3,"offset_y":4,"monitor_offsets":{"screen:1":{"x":-9,"y":2},"screen:2":{"x":999,"y":0}}}"#,
        )
        .unwrap();
        assert_eq!(s.offset_for("screen:0"), (3, 4));
        assert_eq!(s.offset_for("screen:1"), (-9, 2));
        assert_eq!(s.offset_for("screen:2"), (3, 4), "out of range entries are ignored");
        s.set_monitor_offset("screen:0", Some((500, 1)));
        assert_eq!(s.offset_for("screen:0"), (128, 1));
        s.set_monitor_offset("screen:1", None);
        assert_eq!(s.offset_for("screen:1"), (3, 4));
        assert_eq!(s.other["monitor_offsets"]["screen:2"]["x"], 999);
    }

    #[test]
    fn zoom_keys_step_and_stay_in_range() {
        assert_eq!(Settings::stepped_zoom(200, 1), 300);
        assert_eq!(Settings::stepped_zoom(250, -1), 200);
        assert_eq!(Settings::stepped_zoom(1550, 1), 1600);
        assert_eq!(Settings::stepped_zoom(900, 0), 200);
        let s: Settings = serde_json::from_str(r#"{"beta_zoom":{"cleanup_radius":9,"auto_adapt_enabled":true}}"#).unwrap();
        let zoom = s.zoom();
        assert_eq!((zoom.cleanup_radius, zoom.animation_duration_ms), (9, 180));
        assert_eq!(zoom.other["auto_adapt_enabled"], true);
    }

    #[test]
    fn the_wheel_steps_by_25_and_stays_in_range() {
        assert_eq!(Settings::wheel_zoom(200, 1), 225);
        assert_eq!(Settings::wheel_zoom(200, -1), 200);
        assert_eq!(Settings::wheel_zoom(1590, 1), 1600);
    }

    #[test]
    fn values_of_1x_are_read_for_zoom_and_firing() {
        let s: Settings = serde_json::from_str(
            r#"{"beta_zoom":{"live_enabled":true,"target_monitor_id":"screen:1","consume_mouse_wheel":true},
                "reactive":{"fire_key_sequence":"F","fire_cadence_ms":5000,"gap_expansion":false,"opacity_pulse":true}}"#,
        )
        .unwrap();
        let zoom = s.zoom();
        assert!(zoom.live_enabled && zoom.consume_mouse_wheel);
        assert_eq!(zoom.target_monitor_id, "screen:1");
        let r = &s.reactive;
        assert_eq!((r.fire_key().as_str(), r.fire_cadence_ms(), r.gap_expansion(), r.opacity_pulse()), ("F", 1000, false, true));
        let plain = Settings::default().reactive;
        assert_eq!((plain.fire_key().as_str(), plain.fire_cadence_ms(), plain.gap_expansion(), plain.opacity_pulse()), ("", 0, true, false));
    }

    #[test]
    fn unknown_fields_survive_a_round_trip() {
        let json = r#"{"schema_version":8,"game_profiles":[{"game_id":"steam:1"}],
            "reactive":{"hide_on_ads":true,"ads_mode":"toggle","fire_pulse":false}}"#;
        let s: Settings = serde_json::from_str(json).unwrap();
        assert!(s.reactive.ads_on());
        assert_eq!(s.reactive.ads_mode, AdsMode::Toggle);
        let back: Value = serde_json::to_value(&s).unwrap();
        assert_eq!(back["game_profiles"][0]["game_id"], "steam:1");
        assert_eq!(back["reactive"]["fire_pulse"], false);
        let mut s2 = s.clone();
        let keys = ["F6", "F7", "F8", "F9"].map(String::from);
        s2.set_hotkeys(&keys);
        assert_eq!(s2.hotkeys(), keys);
    }
}
