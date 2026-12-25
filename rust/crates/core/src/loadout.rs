//! Per-game loadouts, stored as in 1.x under `game_profiles[].loadouts`.
//! A key that is absent means "as everywhere", so only what was chosen for a game overrides.

use crate::api::Profile;
use crate::style::Style;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const MAX_LOADOUTS: usize = 20;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Loadout {
    pub loadout_id: String,
    pub name: String,
    pub style_id: String,
    pub zoom_percent: Option<u32>,
    pub fire_pulse: Option<bool>,
    pub fire_duration_ms: Option<u32>,
    pub fire_amplitude_percent: Option<i32>,
    /// A key that counts like the left button. Empty means as everywhere.
    pub fire_key_sequence: String,
    /// Milliseconds between repeats while firing is held; 0 means on the press only.
    pub fire_cadence_ms: Option<u32>,
    pub gap_expansion: Option<bool>,
    pub opacity_pulse: Option<bool>,
    pub hide_on_ads: Option<bool>,
    pub ads_style_id: String,
    pub color_hex: String,
    pub opacity_percent: Option<u8>,
    pub outline_color_hex: String,
    pub outline_opacity_percent: Option<u8>,
    pub ads_color_hex: String,
    pub ads_opacity_percent: Option<u8>,
    pub ads_outline_color_hex: String,
    pub ads_outline_opacity_percent: Option<u8>,
}

/// What the right mouse button does in one game.
#[derive(Clone, Debug, PartialEq)]
pub enum Aim<'a> {
    /// The setting used everywhere.
    Global,
    Hide,
    Swap(&'a str),
}

/// Changes colour and opacity without touching what was not chosen (1.x `_parse_optional_rgba`).
fn tint(rgba: &mut [u8; 4], hex: &str, opacity: Option<u8>) {
    if let Some(rgb) = crate::parse_hex(hex) {
        rgba[..3].copy_from_slice(&rgb);
    }
    if let Some(percent) = opacity {
        rgba[3] = (rgba[3] as f32 * percent.min(100) as f32 / 100.0).round() as u8;
    }
}

impl Loadout {
    /// Reads one stored entry. A value of the wrong type is treated as absent.
    pub fn from_value(value: &Value) -> Self {
        let text = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_string();
        let flag = |key: &str| value.get(key).and_then(Value::as_bool);
        let number = |key: &str, min: i64, max: i64| value.get(key).and_then(Value::as_i64).map(|n| n.clamp(min, max));
        let percent = |key: &str| number(key, 0, 100).map(|n| n as u8);
        Self {
            loadout_id: text("loadout_id"),
            name: text("name"),
            style_id: text("style_id"),
            zoom_percent: number("zoom_percent", 200, 1600).map(|n| n as u32),
            fire_pulse: flag("fire_pulse"),
            fire_duration_ms: number("fire_duration_ms", 40, 1000).map(|n| n as u32),
            fire_amplitude_percent: number("fire_amplitude_percent", 0, 100).map(|n| n as i32),
            fire_key_sequence: text("fire_key_sequence"),
            fire_cadence_ms: number("fire_cadence_ms", 0, 1000).map(|n| n as u32),
            gap_expansion: flag("gap_expansion"),
            opacity_pulse: flag("opacity_pulse"),
            hide_on_ads: flag("hide_on_ads"),
            ads_style_id: text("ads_style_id"),
            color_hex: text("color_hex"),
            opacity_percent: percent("opacity_percent"),
            outline_color_hex: text("outline_color_hex"),
            outline_opacity_percent: percent("outline_opacity_percent"),
            ads_color_hex: text("ads_color_hex"),
            ads_opacity_percent: percent("ads_opacity_percent"),
            ads_outline_color_hex: text("ads_outline_color_hex"),
            ads_outline_opacity_percent: percent("ads_outline_opacity_percent"),
        }
    }

    /// Writes this entry over a stored one. Keys this version does not know stay as they are.
    pub fn write_into(&self, target: &mut Value) {
        if !target.is_object() {
            *target = json!({});
        }
        let (Some(map), Ok(Value::Object(new))) = (target.as_object_mut(), serde_json::to_value(self)) else { return };
        for (key, value) in new {
            if value.is_null() {
                map.remove(&key);
            } else {
                map.insert(key, value);
            }
        }
    }

    pub fn aim(&self) -> Aim<'_> {
        if !self.ads_style_id.is_empty() {
            Aim::Swap(&self.ads_style_id)
        } else if self.hide_on_ads == Some(true) {
            Aim::Hide
        } else {
            Aim::Global
        }
    }

    /// Whether 1.x data recolours the crosshair only while aiming.
    pub fn recolors_on_aim(&self) -> bool {
        !self.ads_color_hex.is_empty()
            || !self.ads_outline_color_hex.is_empty()
            || self.ads_opacity_percent.is_some_and(|p| p < 100)
            || self.ads_outline_opacity_percent.is_some_and(|p| p < 100)
    }

    pub fn paint(&self, style: &mut Style) {
        tint(&mut style.color_rgba, &self.color_hex, self.opacity_percent);
        tint(&mut style.outline_rgba, &self.outline_color_hex, self.outline_opacity_percent);
    }

    pub fn paint_aiming(&self, style: &mut Style) {
        tint(&mut style.color_rgba, &self.ads_color_hex, self.ads_opacity_percent);
        tint(&mut style.outline_rgba, &self.ads_outline_color_hex, self.ads_outline_opacity_percent);
    }
}

impl Profile {
    fn active_index(&self) -> usize {
        self.loadouts.iter().position(|l| l["loadout_id"] == self.active_loadout_id.as_str()).unwrap_or(0)
    }

    /// The loadout in use, if this game has any.
    pub fn loadout(&self) -> Option<Loadout> {
        self.loadouts.get(self.active_index()).map(Loadout::from_value)
    }

    /// The stored loadouts, or the single "Default" one 1.x would create.
    pub fn editable_loadouts(&self, fallback_style: &str) -> Vec<Loadout> {
        let mut list: Vec<Loadout> = self.loadouts.iter().map(Loadout::from_value).collect();
        if list.is_empty() {
            let style = if self.style_id.is_empty() { fallback_style } else { &self.style_id };
            list.push(Loadout { loadout_id: "default".into(), name: "Default".into(), style_id: style.into(), ..Loadout::default() });
        }
        list
    }

    /// Replaces the loadouts, keeping unknown keys of entries with the same ID.
    pub fn set_loadouts(&mut self, list: &[Loadout], active: &str) {
        let old = std::mem::take(&mut self.loadouts);
        let mut seen = Vec::new();
        for (n, loadout) in list.iter().enumerate() {
            let id: String = loadout.loadout_id.trim().chars().take(64).collect();
            if id.is_empty() || seen.contains(&id) || seen.len() == MAX_LOADOUTS {
                continue;
            }
            let mut entry = old.iter().find(|v| v["loadout_id"] == id.as_str()).cloned().unwrap_or_else(|| json!({}));
            let mut clean = loadout.clone();
            clean.loadout_id = id.clone();
            clean.name = clean.name.trim().chars().take(64).collect();
            if clean.name.is_empty() {
                clean.name = format!("Loadout {}", n + 1);
            }
            clean.write_into(&mut entry);
            self.loadouts.push(entry);
            seen.push(id);
        }
        let chosen = seen.iter().find(|id| *id == active).or(seen.first()).cloned().unwrap_or_default();
        self.active_loadout_id = chosen;
        if let Some(loadout) = self.loadout() {
            self.style_id = loadout.style_id;
        }
    }

    /// Moves to the next or previous loadout. False when there is nothing to switch between.
    pub fn cycle_loadout(&mut self, step: isize) -> bool {
        if self.loadouts.len() < 2 {
            return false;
        }
        let next = (self.active_index() as isize + step).rem_euclid(self.loadouts.len() as isize) as usize;
        let loadout = Loadout::from_value(&self.loadouts[next]);
        self.active_loadout_id = loadout.loadout_id;
        self.style_id = loadout.style_id;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> Profile {
        serde_json::from_value(json!({
            "game_id": "steam:1", "style_id": "a", "active_loadout_id": "one",
            "loadouts": [
                {"loadout_id":"one","name":"Rifle","style_id":"a","fire_cadence_ms":90,"gap_expansion":false},
                {"loadout_id":"two","name":"Sniper","style_id":"b","zoom_percent":800,"color_hex":"#FF0000",
                 "opacity_percent":50,"ads_style_id":"c"}
            ]
        }))
        .unwrap()
    }

    #[test]
    fn absent_keys_do_not_override_anything() {
        let loadout = profile().loadout().unwrap();
        assert_eq!(loadout.zoom_percent, None);
        assert_eq!(loadout.aim(), Aim::Global);
        let mut style = Style::default();
        loadout.paint(&mut style);
        assert_eq!(style, Style::default());
    }

    #[test]
    fn fire_choices_are_read_and_written() {
        let mut p = profile();
        let mut list = p.editable_loadouts("x");
        assert_eq!((list[0].fire_cadence_ms, list[0].gap_expansion, list[0].opacity_pulse), (Some(90), Some(false), None));
        list[0].fire_key_sequence = "F".into();
        list[0].opacity_pulse = Some(true);
        list[0].fire_cadence_ms = None;
        p.set_loadouts(&list, "one");
        let saved = p.loadout().unwrap();
        assert_eq!((saved.fire_key_sequence.as_str(), saved.opacity_pulse), ("F", Some(true)));
        assert!(p.loadouts[0].get("fire_cadence_ms").is_none());
    }

    #[test]
    fn cycling_applies_the_other_loadout() {
        let mut p = profile();
        assert!(p.cycle_loadout(-1));
        assert_eq!((p.active_loadout_id.as_str(), p.style_id.as_str()), ("two", "b"));
        let loadout = p.loadout().unwrap();
        assert_eq!(loadout.zoom_percent, Some(800));
        assert_eq!(loadout.aim(), Aim::Swap("c"));
        let mut style = Style::default();
        loadout.paint(&mut style);
        assert_eq!(style.color_rgba, [255, 0, 0, 128]);
        assert!(p.cycle_loadout(1));
        assert_eq!(p.active_loadout_id, "one");
    }

    #[test]
    fn saving_keeps_unknown_keys_and_removes_cleared_choices() {
        let mut p = profile();
        let mut list = p.editable_loadouts("x");
        list[0].name = "  Carbine ".into();
        list[1].zoom_percent = None;
        list.push(list[1].clone()); // Same ID twice.
        p.set_loadouts(&list, "two");
        assert_eq!(p.loadouts.len(), 2);
        assert_eq!(p.loadouts[0]["fire_cadence_ms"], 90);
        assert_eq!(p.loadouts[0]["gap_expansion"], false);
        assert_eq!(p.loadouts[0]["name"], "Carbine");
        assert!(p.loadouts[1].get("zoom_percent").is_none());
        assert_eq!(p.style_id, "b");
    }
}
