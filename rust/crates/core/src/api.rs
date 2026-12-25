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
    /// What this computer can do; the window hides the rest.
    #[serde(default)]
    pub platform: Platform,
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
            notes: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ZoomStatus {
    pub backend: String,
    pub last_frame_ms: f32,
    pub error: Option<String>,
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
    pub pulse: Option<bool>,
    pub pulse_amplitude: Option<i32>,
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
