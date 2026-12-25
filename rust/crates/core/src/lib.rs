pub mod api;
pub mod contrast;
pub mod creator;
pub mod geometry;
pub mod loadout;
pub mod organize;
pub mod settings;
pub mod share;
pub mod style;
pub mod svg;

#[cfg(feature = "raster")]
pub mod raster;

#[cfg(not(target_arch = "wasm32"))]
pub mod storage;

pub use settings::Settings;

/// "#RRGGBB" to its three bytes.
pub fn parse_hex(text: &str) -> Option<[u8; 3]> {
    let h = text.strip_prefix('#').filter(|h| h.len() == 6 && h.is_ascii())?;
    let p = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
    Some([p(0)?, p(2)?, p(4)?])
}
pub use style::{Animation, Definition, Shape, Style};

const CATALOG: &str = include_str!("../assets/catalog.json");

/// The 310 built-in crosshairs exported from the Python catalog with the same IDs, plus animated ones.
pub fn builtin_catalog() -> Vec<Definition> {
    let mut list: Vec<Definition> = serde_json::from_str(CATALOG).expect("embedded catalog is valid");
    list.extend(animated());
    list
}

fn animated() -> impl Iterator<Item = Definition> {
    use Animation::*;
    use Shape::*;
    [
        ("Heartbeat", ClassicCross, Pulse, [255, 82, 110], 9, 4, 2),
        ("Sonar Ring", Ring, Pulse, [103, 212, 174], 8, 4, 2),
        ("Calm Dot", Dot, Breathe, [255, 255, 255], 6, 2, 2),
        ("Ghost Cross", ClassicCross, Breathe, [160, 200, 255], 10, 5, 2),
        ("Rotor", ClassicCross, Spin, [255, 200, 70], 8, 5, 2),
        ("Orbit Diamond", Diamond, Spin, [190, 130, 255], 18, 4, 2),
        ("Prism Cross", ClassicCross, Rainbow, [255, 0, 0], 9, 4, 2),
        ("Prism Circle", CircleCross, Rainbow, [255, 0, 0], 7, 4, 2),
    ]
    .into_iter()
    .map(|(name, shape, animation, [r, g, b], arm, gap, thickness)| Definition {
        style: Style {
            style_id: format!("animated_{}", name.to_lowercase().replace(' ', "_")),
            display_name: name.into(),
            shape,
            animation,
            color_rgba: [r, g, b, 255],
            arm_length: arm,
            gap,
            thickness,
            circle_radius: 10,
            circle_thickness: 2,
            center_dot: shape != Diamond,
            center_dot_size: if shape == Dot { 6 } else { 2 },
            outline_enabled: true,
            ..Style::default()
        },
        family: "Animated".into(),
        description: "Moves while it is on screen.".into(),
        tags: vec!["animated".into()],
        source_type: "builtin".into(),
        ..Definition::default()
    })
}
