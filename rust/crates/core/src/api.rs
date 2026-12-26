//! Types that cross between the app and its window.

use crate::settings::{AdsAction, AdsMode, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    pub settings: Settings,
    pub profiles: Vec<Profile>,
    pub active_style_id: String,
    pub active_game: String,
    pub warnings: Vec<String>,
    /// A game that runs as administrator while the app does not; asks whether to restart.
    #[serde(default)]
    pub admin_game: String,
    /// A game that took exclusive full screen; shows the Borderless hint.
    #[serde(default)]
    pub exclusive_game: String,
    /// What this computer can do; the window hides the rest.
    #[serde(default)]
    pub platform: Platform,
}

/// State of "Borderless fullscreen".
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Borderless {
    /// The countdown is running.
    pub counting: bool,
    /// Outcome of the last try.
    pub message: String,
    /// Windows that can be put back.
    pub windows: Vec<BorderlessWindow>,
    /// Programs that are made borderless whenever they come to the front.
    pub remembered: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BorderlessWindow {
    pub id: i64,
    pub title: String,
    pub exe: String,
    /// It has a game profile, so it can be remembered.
    pub game: bool,
}

/// Feature support of the running system. The default is a system that can do everything (Windows).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Platform {
    /// "windows", "linux" or "macos".
    pub os: String,
    /// The crosshair can be drawn on screen.
    pub overlay: bool,
    pub hotkeys: bool,
    /// Right-button aiming and the left-button fire pulse.
    pub mouse: bool,
    pub zoom: bool,
    /// Checking for and installing updates from inside the app.
    pub update: bool,
    pub startup: bool,
    /// Finding installed Steam and Epic games.
    pub game_scan: bool,
    /// Switching the crosshair by the game in front.
    pub game_profiles: bool,
    /// A separate offset for each screen.
    pub monitor_offsets: bool,
    /// Showing the crosshair only while something fills the screen.
    pub fullscreen_only: bool,
    /// Turning the crosshair gray over a bright background.
    pub gray_on_bright: bool,
    /// Limits worth telling the user, in plain words.
    pub notes: Vec<String>,
}

impl Default for Platform {
    fn default() -> Self {
        Self {
            os: "windows".into(),
            overlay: true,
            hotkeys: true,
            mouse: true,
            zoom: true,
            update: true,
            startup: true,
            game_scan: true,
            game_profiles: true,
            monitor_offsets: true,
            fullscreen_only: true,
            gray_on_bright: true,
            notes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Screen {
    /// `screen:<number>`, the key in `monitor_offsets`.
    pub id: String,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

/// What restoring the settings backup would change. No file contents or paths.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupPreview {
    /// Why there is nothing to restore; empty when there is.
    pub unavailable: String,
    /// Identifies the previewed file, so only that one is restored.
    pub fingerprint: String,
    pub modified_ms: u64,
    /// Parts of the settings that differ from the current ones.
    pub changed: Vec<String>,
    pub games: usize,
    pub collections: usize,
    pub favorites: usize,
    pub zoom_quality: String,
    pub overlay_enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ZoomStatus {
    pub backend: String,
    pub last_frame_ms: f32,
    pub error: Option<String>,
    /// Local AI model in use; empty when scaling without one.
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub capture_side: u32,
    #[serde(default)]
    pub output_side: u32,
    #[serde(default)]
    pub fps: f32,
    #[serde(default)]
    pub frame_p50_ms: f32,
    #[serde(default)]
    pub frame_p95_ms: f32,
    #[serde(default)]
    pub frames: u64,
}

/// Whether a tiny test picture of one screen could be taken.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DisplayProbe {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
    pub scale_percent: u32,
    pub capture_ok: bool,
    pub status: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct UpdateInfo {
    pub version: String,
    pub notes: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub size: Option<i32>,
    pub accent: Option<String>,
    pub theme: Option<String>,
    pub reduced_motion: Option<bool>,
    pub ads_enabled: Option<bool>,
    pub ads_mode: Option<AdsMode>,
    pub ads_action: Option<AdsAction>,
    pub ads_style_id: Option<String>,
    pub startup: Option<bool>,
    pub offset_x: Option<i32>,
    pub offset_y: Option<i32>,
    pub fullscreen_only: Option<bool>,
    pub gray_on_bright: Option<bool>,
    pub pulse: Option<bool>,
    pub pulse_amplitude: Option<i32>,
    pub fire_key: Option<String>,
    pub fire_cadence_ms: Option<u32>,
    pub gap_expansion: Option<bool>,
    pub opacity_pulse: Option<bool>,
    pub hotkeys: Option<[String; 4]>,
    pub auto_update: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub game_id: String,
    pub title: String,
    pub source: String,
    pub executable_names: Vec<String>,
    pub executable_path: String,
    pub style_id: String,
    pub enabled: bool,
    pub loadouts: Vec<Value>,
    pub active_loadout_id: String,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Profile {
    fn active_loadout(&mut self) -> Option<&mut Value> {
        let active = self.active_loadout_id.clone();
        let index = self
            .loadouts
            .iter()
            .position(|l| l["loadout_id"] == active.as_str())
            .unwrap_or(0);
        self.loadouts.get_mut(index)
    }

    /// 1.x keeps the crosshair on the active loadout; fall back to the profile's own.
    pub fn crosshair(&self) -> String {
        let mut copy = self.clone();
        copy.active_loadout()
            .and_then(|l| l["style_id"].as_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(&self.style_id)
            .to_string()
    }

    pub fn set_crosshair(&mut self, id: &str) {
        self.style_id = id.to_string();
        if let Some(loadout) = self.active_loadout() {
            loadout["style_id"] = id.into();
        }
    }

    pub fn matches(&self, exe: &str) -> bool {
        !exe.is_empty() && self.executable_names.iter().any(|n| n.eq_ignore_ascii_case(exe))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_active_loadout_decides_the_crosshair() {
        let mut p: Profile = serde_json::from_value(serde_json::json!({
            "style_id": "a", "active_loadout_id": "two",
            "loadouts": [{"loadout_id":"one","style_id":"b"},{"loadout_id":"two","style_id":"c"}],
            "executable_names": ["game.exe"]
        }))
        .unwrap();
        assert_eq!(p.crosshair(), "c");
        p.set_crosshair("d");
        assert_eq!(p.crosshair(), "d");
        assert!(p.matches("GAME.EXE"));
    }
}
