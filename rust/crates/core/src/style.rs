use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shape {
    #[default]
    ClassicCross,
    Dot,
    CircleCross,
    CustomGrid,
    Bracket,
    Diamond,
    Ring,
    Square,
    Chevron,
    Sniper,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Animation {
    #[default]
    None,
    Pulse,
    Breathe,
    Spin,
    Rainbow,
}

impl Animation {
    pub const ALL: [Animation; 5] = [Self::None, Self::Pulse, Self::Breathe, Self::Spin, Self::Rainbow];

    pub fn is_none(&self) -> bool {
        *self == Self::None
    }

    pub fn period_ms(self) -> u64 {
        match self {
            Self::None => 1,
            Self::Pulse => 1200,
            Self::Breathe => 2000,
            Self::Spin => 2400,
            Self::Rainbow => 3000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Style {
    pub style_id: String,
    pub display_name: String,
    pub shape: Shape,
    pub arm_length: i32,
    pub gap: i32,
    pub thickness: i32,
    pub color_rgba: [u8; 4],
    pub center_dot: bool,
    pub center_dot_size: i32,
    pub circle_radius: i32,
    pub circle_thickness: i32,
    pub custom_grid_size: i32,
    pub custom_filled_cells: Vec<[i32; 2]>,
    pub custom_cell_size: i32,
    pub t_style: bool,
    pub outline_enabled: bool,
    pub outline_thickness: i32,
    pub outline_rgba: [u8; 4],
    pub rotation_degrees: f32,
    #[serde(skip_serializing_if = "Animation::is_none")]
    pub animation: Animation,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            style_id: String::new(),
            display_name: String::new(),
            shape: Shape::ClassicCross,
            arm_length: 10,
            gap: 4,
            thickness: 1,
            color_rgba: [255; 4],
            center_dot: true,
            center_dot_size: 2,
            circle_radius: 8,
            circle_thickness: 1,
            custom_grid_size: 32,
            custom_filled_cells: Vec::new(),
            custom_cell_size: 1,
            t_style: false,
            outline_enabled: false,
            outline_thickness: 1,
            outline_rgba: [0, 0, 0, 220],
            rotation_degrees: 0.0,
            animation: Animation::None,
        }
    }
}

impl Style {
    /// Bounds every number so an imported file cannot request a huge window or allocation.
    pub fn clamped(mut self) -> Self {
        self.arm_length = self.arm_length.clamp(0, 200);
        self.gap = self.gap.clamp(0, 200);
        self.thickness = self.thickness.clamp(1, 60);
        self.center_dot_size = self.center_dot_size.clamp(1, 60);
        self.circle_radius = self.circle_radius.clamp(1, 200);
        self.circle_thickness = self.circle_thickness.clamp(1, 60);
        self.custom_grid_size = self.custom_grid_size.clamp(8, 64);
        self.custom_cell_size = self.custom_cell_size.clamp(1, 12);
        self.outline_thickness = self.outline_thickness.clamp(0, 20);
        if !self.rotation_degrees.is_finite() {
            self.rotation_degrees = 0.0;
        }
        let n = self.custom_grid_size;
        self.custom_filled_cells
            .retain(|c| (0..n).contains(&c[0]) && (0..n).contains(&c[1]));
        self.custom_filled_cells.truncate((n * n) as usize);
        self
    }

    /// The still picture this animated crosshair shows `ms` after it appeared.
    pub fn frame_at(&self, ms: u64) -> Self {
        let period = self.animation.period_ms();
        let t = (ms % period) as f32 / period as f32;
        // 0 -> 1 -> 0 over one period.
        let wave = 0.5 - 0.5 * (t * std::f32::consts::TAU).cos();
        let mut out = self.clone();
        match self.animation {
            Animation::None => {}
            Animation::Pulse => {
                let grow = 1.0 + wave * 0.45;
                out.gap = (self.gap as f32 * grow + wave * 2.0).round() as i32;
                out.circle_radius = (self.circle_radius as f32 * grow).round() as i32;
            }
            Animation::Breathe => {
                let fade = 1.0 - wave * 0.65;
                out.color_rgba[3] = (self.color_rgba[3] as f32 * fade) as u8;
                out.outline_rgba[3] = (self.outline_rgba[3] as f32 * fade) as u8;
            }
            Animation::Spin => out.rotation_degrees = self.rotation_degrees + t * 360.0,
            Animation::Rainbow => {
                let channel = |shift: f32| {
                    let h = (t + shift).fract() * 6.0;
                    (((h - 3.0).abs() - 1.0).clamp(0.0, 1.0) * 255.0) as u8
                };
                out.color_rgba = [channel(0.0), channel(2.0 / 3.0), channel(1.0 / 3.0), self.color_rgba[3]];
            }
        }
        out
    }

    pub fn scaled(&self, percent: i32) -> Self {
        let factor = percent.clamp(20, 400) as f32 / 100.0;
        let s = |v: i32, min: i32| ((v as f32 * factor).round() as i32).max(min);
        Self {
            arm_length: s(self.arm_length, 1),
            gap: s(self.gap, 0),
            thickness: s(self.thickness, 1),
            center_dot_size: s(self.center_dot_size, 1),
            circle_radius: s(self.circle_radius, 1),
            circle_thickness: s(self.circle_thickness, 1),
            custom_cell_size: s(self.custom_cell_size, 1),
            outline_thickness: s(self.outline_thickness, 1),
            ..self.clone()
        }
    }

    /// Odd square size that contains the whole shape, so the centre stays on one pixel.
    pub fn canvas_size(&self) -> u32 {
        let outline = if self.outline_enabled { self.outline_thickness * 2 } else { 0 };
        let line = (self.thickness + outline) as f32;
        let circle = (self.circle_thickness + outline) as f32;
        let (arm, gap) = (self.arm_length as f32, self.gap as f32);
        let mut half = (self.center_dot_size + outline) as f32 / 2.0;
        let extra = match self.shape {
            Shape::ClassicCross | Shape::Bracket => arm + gap / 2.0 + line / 2.0,
            Shape::CircleCross => {
                (arm + gap / 2.0 + line / 2.0).max(self.circle_radius as f32 + circle / 2.0)
            }
            Shape::Ring => self.circle_radius as f32 + circle / 2.0,
            Shape::Square => (gap / 2.0 + arm / 2.0).max(2.0) + line / 2.0,
            Shape::Diamond => (arm / 2.0 + gap / 3.0).max(2.0) + line / 2.0,
            Shape::Chevron | Shape::Sniper => arm + line / 2.0,
            Shape::CustomGrid => {
                (self.custom_grid_size * self.custom_cell_size.max(1)) as f32 / 2.0
            }
            Shape::Dot => 0.0,
        };
        half = half.max(extra);
        if self.shape == Shape::Sniper {
            half = half.max(arm + gap / 2.0 + line / 2.0);
        }
        if self.rotation_degrees.abs() > 0.01 {
            half *= std::f32::consts::SQRT_2;
        }
        let mut size = (half * 2.0 + 4.0).ceil() as u32;
        if size % 2 == 0 {
            size += 1;
        }
        size.max(9)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Definition {
    pub style: Style,
    pub family: String,
    pub description: String,
    pub tags: Vec<String>,
    pub editable_settings: Vec<Value>,
    pub source_type: String,
    pub source_path: Option<String>,
    pub is_favorite: bool,
    pub aliases: Vec<String>,
    pub origin_game: Option<String>,
    pub author: Option<String>,
    pub source_url: Option<String>,
    pub reuse_status: Option<String>,
    pub approximate: bool,
    pub catalog_version: Option<Value>,
}

impl Definition {
    pub fn id(&self) -> &str {
        &self.style.style_id
    }
}
