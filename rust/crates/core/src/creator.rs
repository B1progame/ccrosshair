//! Creator drawings: the `.chgrid` files of 1.x, with their layers.

use crate::style::{Shape, Style};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const MAX_LAYERS: usize = 32;
/// Layer kinds 1.x knows; all but "draw" start with a ready-made shape.
pub const PRIMITIVES: [&str; 5] = ["draw", "cross", "dot", "ring", "bracket"];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Layer {
    pub id: String,
    pub name: String,
    pub primitive: String,
    pub visible: bool,
    pub filled_cells: Vec<[i32; 2]>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Drawing {
    pub format: String,
    pub version: u32,
    pub name: String,
    pub grid_size: i32,
    pub creation_mode: String,
    pub color_hex: String,
    pub filled_cells: Vec<[i32; 2]>,
    pub style_id: String,
    pub created_at: String,
    pub updated_at: String,
    pub layers: Vec<Layer>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

/// Inside the grid, each once, row by row.
fn tidy(cells: &mut Vec<[i32; 2]>, size: i32) {
    cells.retain(|c| (0..size).contains(&c[0]) && (0..size).contains(&c[1]));
    cells.sort_unstable_by_key(|c| (c[1], c[0]));
    cells.dedup();
}

fn cells_of(value: &Value) -> Vec<[i32; 2]> {
    let list = value.get("filled_cells").and_then(Value::as_array);
    list.into_iter()
        .flatten()
        .filter_map(|c| Some([i32::try_from(c.get(0)?.as_i64()?).ok()?, i32::try_from(c.get(1)?.as_i64()?).ok()?]))
        .take(4096)
        .collect()
}

pub fn primitive_cells(kind: &str, size: i32) -> Vec<[i32; 2]> {
    let center = size / 2;
    let part = |factor: f32| (size as f32 * factor).floor() as i32;
    let mut cells = Vec::new();
    match kind {
        "dot" => cells.push([center, center]),
        "cross" => {
            for d in part(0.04).max(1)..=part(0.22).max(2) {
                cells.extend([[center - d, center], [center + d, center], [center, center - d], [center, center + d]]);
            }
        }
        "ring" => {
            let radius = size as f32 * 0.22;
            for i in 0..64 {
                let angle = i as f32 * std::f32::consts::PI / 32.0;
                cells.push([
                    (center as f32 + angle.cos() * radius).round() as i32,
                    (center as f32 + angle.sin() * radius).round() as i32,
                ]);
            }
        }
        "bracket" => {
            let (reach, arm) = (part(0.26).max(3), part(0.08).max(2));
            for x in [-1, 1] {
                for y in [-1, 1] {
                    for d in 0..arm {
                        cells.push([center + x * (reach - d), center + y * reach]);
                        cells.push([center + x * reach, center + y * (reach - d)]);
                    }
                }
            }
        }
        _ => {}
    }
    tidy(&mut cells, size);
    cells
}

impl Drawing {
    pub fn blank() -> Self {
        Self {
            name: "My crosshair".into(),
            grid_size: 32,
            creation_mode: "draw".into(),
            color_hex: "#67D4AE".into(),
            layers: vec![Self::base_layer(Vec::new())],
            ..Self::default()
        }
    }

    fn base_layer(filled_cells: Vec<[i32; 2]>) -> Layer {
        Layer { id: "base".into(), name: "Base".into(), primitive: "draw".into(), visible: true, filled_cells }
    }

    /// Reads a stored drawing. Files without layers (1.x v2) get one "Base" layer.
    pub fn from_value(value: &Value) -> Self {
        let text = |key: &str, or: &str| value.get(key).and_then(Value::as_str).unwrap_or(or).to_string();
        let size = value.get("grid_size").and_then(Value::as_i64).unwrap_or(32).clamp(8, 64) as i32;
        let mut layers: Vec<Layer> = Vec::new();
        for raw in value.get("layers").and_then(Value::as_array).into_iter().flatten().take(MAX_LAYERS) {
            let field = |key: &str| raw.get(key).and_then(Value::as_str).unwrap_or_default();
            let id: String = field("id").chars().take(64).collect();
            if id.is_empty() || layers.iter().any(|l| l.id == id) {
                continue;
            }
            let primitive = PRIMITIVES.iter().find(|p| **p == field("primitive")).unwrap_or(&"draw");
            let mut filled_cells = cells_of(raw);
            tidy(&mut filled_cells, size);
            layers.push(Layer {
                id,
                name: if field("name").trim().is_empty() { "Layer".into() } else { field("name").chars().take(64).collect() },
                primitive: (*primitive).into(),
                visible: raw.get("visible").and_then(Value::as_bool).unwrap_or(true),
                filled_cells,
            });
        }
        if layers.is_empty() {
            let mut cells = cells_of(value);
            tidy(&mut cells, size);
            layers.push(Self::base_layer(cells));
        }
        let mut other = value.as_object().cloned().unwrap_or_default();
        for known in ["format", "version", "name", "grid_size", "creation_mode", "color_hex", "filled_cells",
                      "style_id", "created_at", "updated_at", "layers"] {
            other.remove(known);
        }
        let color = text("color_hex", "#FFFFFF");
        let mut drawing = Self {
            name: text("name", "Custom Crosshair"),
            grid_size: size,
            creation_mode: text("creation_mode", "draw"),
            color_hex: if crate::parse_hex(&color).is_some() { color.to_uppercase() } else { "#FFFFFF".into() },
            style_id: text("style_id", ""),
            created_at: text("created_at", ""),
            updated_at: text("updated_at", ""),
            layers,
            other,
            ..Self::default()
        };
        drawing.normalize();
        drawing
    }

    /// The single-layer drawing behind a grid crosshair that has no `.chgrid` file.
    pub fn from_style(style: &Style) -> Self {
        let [r, g, b, _] = style.color_rgba;
        let size = style.custom_grid_size.clamp(8, 64);
        let mut cells = style.custom_filled_cells.clone();
        tidy(&mut cells, size);
        let mut drawing = Self {
            name: style.display_name.clone(),
            grid_size: size,
            creation_mode: "pixel".into(),
            color_hex: format!("#{r:02X}{g:02X}{b:02X}"),
            layers: vec![Self::base_layer(cells)],
            ..Self::default()
        };
        drawing.normalize();
        drawing
    }

    /// What is on screen: every visible layer together.
    pub fn flatten(&self) -> Vec<[i32; 2]> {
        let mut cells: Vec<[i32; 2]> =
            self.layers.iter().filter(|l| l.visible).flat_map(|l| l.filled_cells.iter().copied()).collect();
        tidy(&mut cells, self.grid_size);
        cells
    }

    /// Brings the stored summary in line with the layers, ready for writing.
    pub fn normalize(&mut self) {
        self.grid_size = self.grid_size.clamp(8, 64);
        self.layers.truncate(MAX_LAYERS);
        for layer in &mut self.layers {
            tidy(&mut layer.filled_cells, self.grid_size);
        }
        self.format = "crosshair-overlay-creator-v3".into();
        self.version = 3;
        self.filled_cells = self.flatten();
    }

    pub fn style(&self) -> Style {
        let [r, g, b] = crate::parse_hex(&self.color_hex).unwrap_or([255; 3]);
        Style {
            style_id: self.style_id.clone(),
            display_name: self.name.clone(),
            shape: Shape::CustomGrid,
            color_rgba: [r, g, b, 255],
            center_dot: false,
            center_dot_size: 1,
            custom_grid_size: self.grid_size,
            custom_filled_cells: self.flatten(),
            custom_cell_size: ((32.0 / self.grid_size.max(16) as f32).round() as i32).clamp(1, 4),
            ..Style::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn layers_survive_and_hidden_ones_are_not_drawn() {
        let source = json!({
            "format": "crosshair-overlay-creator-v3", "name": "Two", "grid_size": 16, "color_hex": "#ff0000",
            "note": "kept",
            "layers": [
                {"id":"a","name":"Base","primitive":"draw","visible":true,"filled_cells":[[1,1],[99,1]]},
                {"id":"b","name":"Dot","primitive":"dot","visible":false,"filled_cells":[[8,8]]}
            ]
        });
        let d = Drawing::from_value(&source);
        assert_eq!((d.layers.len(), d.filled_cells.clone()), (2, vec![[1, 1]]));
        let back = serde_json::to_value(&d).unwrap();
        assert_eq!(back["layers"][1]["filled_cells"][0], json!([8, 8]));
        assert_eq!(back["note"], "kept");
        assert_eq!(Drawing::from_value(&back), d);
        assert_eq!(d.style().color_rgba, [255, 0, 0, 255]);
    }

    #[test]
    fn old_drawings_open_as_one_layer() {
        let d = Drawing::from_value(&json!({"format":"crosshair-overlay-creator-v2","grid_size":8,"filled_cells":[[2,3]]}));
        assert_eq!(d.layers.len(), 1);
        assert_eq!(d.layers[0].filled_cells, vec![[2, 3]]);
    }

    #[test]
    fn primitives_stay_inside_the_grid() {
        for size in [8, 16, 32, 64] {
            for kind in PRIMITIVES {
                let cells = primitive_cells(kind, size);
                assert_eq!(cells.is_empty(), kind == "draw");
                assert!(cells.iter().all(|c| (0..size).contains(&c[0]) && (0..size).contains(&c[1])));
            }
        }
    }
}
