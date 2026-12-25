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

pub const MAX_BRUSH: i32 = 8;

/// The cells a square brush covers around one cell (1.x `_brush_cells`).
pub fn brush_cells(at: [i32; 2], brush: i32, size: i32) -> Vec<[i32; 2]> {
    let brush = brush.clamp(1, MAX_BRUSH);
    let start = -(brush / 2);
    let mut cells = Vec::new();
    for x in start..start + brush {
        for y in start..start + brush {
            cells.push([at[0] + x, at[1] + y]);
        }
    }
    tidy(&mut cells, size);
    cells
}

/// A straight line of brush stamps from one cell to another.
pub fn line_cells(from: [i32; 2], to: [i32; 2], brush: i32, size: i32) -> Vec<[i32; 2]> {
    let ([mut x, mut y], [tx, ty]) = (from, to);
    let (dx, dy) = ((tx - x).abs(), -(ty - y).abs());
    let (sx, sy) = (if x < tx { 1 } else { -1 }, if y < ty { 1 } else { -1 });
    let mut error = dx + dy;
    let mut cells = Vec::new();
    loop {
        cells.extend(brush_cells([x, y], brush, size));
        if (x, y) == (tx, ty) {
            break;
        }
        let twice = 2 * error;
        if twice >= dy {
            error += dy;
            x += sx;
        }
        if twice <= dx {
            error += dx;
            y += sy;
        }
    }
    tidy(&mut cells, size);
    cells
}

/// The same cells in all four corners.
pub fn mirrored(cells: &[[i32; 2]], size: i32) -> Vec<[i32; 2]> {
    let m = size - 1;
    let mut all: Vec<[i32; 2]> = cells.iter().flat_map(|&[x, y]| [[x, y], [m - x, y], [x, m - y], [m - x, m - y]]).collect();
    tidy(&mut all, size);
    all
}

/// Stretches cells to another grid, so the drawing keeps its shape. A larger grid fills the gaps.
pub fn scaled_cells(cells: &[[i32; 2]], from: i32, to: i32) -> Vec<[i32; 2]> {
    let (from, to) = (from.max(1), to.max(1));
    let span = |v: i32| {
        let start = v * to / from;
        start..((v + 1) * to / from).max(start + 1)
    };
    let mut out: Vec<[i32; 2]> = cells.iter().flat_map(|&[x, y]| span(y).flat_map(move |ny| span(x).map(move |nx| [nx, ny]))).collect();
    tidy(&mut out, to);
    out
}

/// Turns any crosshair into an editable drawing. Up to 64 pixels across, one cell is one pixel.
#[cfg(feature = "raster")]
pub fn converted(style: &Style) -> Drawing {
    if style.shape == Shape::CustomGrid {
        return Drawing::from_style(style);
    }
    let mut plain = style.clone();
    // Only the shape counts: the outline would merge into the single color of a drawing.
    plain.outline_enabled = false;
    plain.animation = crate::Animation::default();
    plain.color_rgba[3] = 255;
    let (side, pixels) = crate::raster::render_bgra(&plain);
    let (side, center) = (side as i32, side as i32 / 2);
    // A very thin line can be faint all over; then anything drawn counts.
    let least = if pixels.chunks_exact(4).any(|p| p[3] >= 120) { 120 } else { 1 };
    let lit: Vec<[i32; 2]> = pixels
        .chunks_exact(4)
        .enumerate()
        .filter(|(_, p)| p[3] >= least)
        .map(|(i, _)| [i as i32 % side - center, i as i32 / side - center])
        .collect();
    let reach = lit.iter().flatten().map(|&d| if d < 0 { -d } else { d + 1 }).max().unwrap_or(0);
    let grid = if reach <= 16 { 32 } else if reach <= 24 { 48 } else { 64 };
    let shrink = (reach as f32 / (grid / 2) as f32).max(1.0);
    let place = |d: i32| grid / 2 + (d as f32 / shrink).floor() as i32;
    let cells = lit.iter().map(|&[x, y]| [place(x), place(y)]).collect();

    let mut drawing = Drawing::from_style(&Style {
        custom_grid_size: grid,
        custom_filled_cells: cells,
        ..style.clone()
    });
    drawing.name = format!("{} drawing", style.display_name).chars().take(48).collect();
    drawing
}

impl Drawing {
    /// Changes the grid size, stretching every layer with it.
    pub fn resize(&mut self, size: i32) {
        let size = size.clamp(8, 64);
        for layer in &mut self.layers {
            layer.filled_cells = scaled_cells(&layer.filled_cells, self.grid_size, size);
        }
        self.grid_size = size;
        self.filled_cells = self.flatten();
    }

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
    fn brush_and_line_cover_the_expected_cells() {
        assert_eq!(brush_cells([3, 3], 1, 16), vec![[3, 3]]);
        assert_eq!(brush_cells([3, 3], 2, 16), vec![[2, 2], [3, 2], [2, 3], [3, 3]]);
        assert_eq!(brush_cells([0, 0], 3, 16).len(), 4, "cut off at the edge");
        assert_eq!(line_cells([1, 1], [4, 4], 1, 16), vec![[1, 1], [2, 2], [3, 3], [4, 4]]);
        assert_eq!(line_cells([5, 2], [1, 2], 1, 16).len(), 5, "backwards too");
        assert_eq!(line_cells([2, 2], [2, 2], 1, 16), vec![[2, 2]]);
        assert_eq!(mirrored(&[[0, 1]], 8), vec![[0, 1], [7, 1], [0, 6], [7, 6]]);
    }

    #[test]
    fn changing_the_grid_keeps_the_shape() {
        assert_eq!(scaled_cells(&[[1, 1]], 16, 32), vec![[2, 2], [3, 2], [2, 3], [3, 3]]);
        assert_eq!(scaled_cells(&[[2, 2], [3, 3]], 32, 16), vec![[1, 1]]);
        let mut d = Drawing::blank();
        d.layers[0].filled_cells = vec![[31, 31]];
        d.resize(64);
        assert_eq!((d.grid_size, d.filled_cells.len()), (64, 4));
        d.resize(500);
        assert_eq!(d.grid_size, 64);
    }

    #[cfg(feature = "raster")]
    #[test]
    fn every_builtin_becomes_a_drawing() {
        for d in crate::builtin_catalog() {
            let drawing = converted(&d.style);
            assert!(!drawing.filled_cells.is_empty(), "{}", d.id());
            assert!((16..=64).contains(&drawing.grid_size), "{}", d.id());
        }
        let cross = Style { arm_length: 6, gap: 3, thickness: 2, ..Style::default() };
        let drawing = converted(&cross);
        let size = drawing.grid_size;
        let cells = &drawing.filled_cells;
        assert!(cells.iter().all(|&[x, y]| cells.contains(&[size - 1 - x, y])), "stays symmetric");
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
