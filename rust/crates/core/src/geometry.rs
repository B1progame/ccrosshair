//! One description of every shape, shared by the overlay rasterizer and the UI's SVG preview.

use crate::style::{Shape, Style};

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    /// Stroked line with square caps.
    Line { from: (f32, f32), to: (f32, f32), width: f32 },
    Ring { radius: f32, width: f32 },
    /// Stroked closed polygon.
    Poly { points: Vec<(f32, f32)>, width: f32 },
    Fill { x: f32, y: f32, w: f32, h: f32 },
}

#[derive(Clone, Debug)]
pub struct Layer {
    pub color: [u8; 4],
    pub prims: Vec<Prim>,
}

/// Layers in paint order, in coordinates relative to the crosshair centre.
pub fn layers(style: &Style) -> Vec<Layer> {
    let mut out = Vec::with_capacity(2);
    if style.outline_enabled {
        out.push(Layer { color: style.outline_rgba, prims: prims(style, style.outline_thickness * 2) });
    }
    out.push(Layer { color: style.color_rgba, prims: prims(style, 0) });
    out
}

fn prims(s: &Style, grow: i32) -> Vec<Prim> {
    let width = (s.thickness + grow).max(1) as f32;
    let ring_width = (s.circle_thickness + grow).max(1) as f32;
    let dot = (s.center_dot_size + grow) as f32;
    let arm = s.arm_length as f32;
    let g = s.gap as f32 / 2.0;
    let line = |x1: f32, y1: f32, x2: f32, y2: f32| Prim::Line { from: (x1, y1), to: (x2, y2), width };
    let ring = Prim::Ring { radius: s.circle_radius as f32, width: ring_width };
    let cross = |out: &mut Vec<Prim>, top: bool| {
        out.push(line(-g - arm, 0.0, -g, 0.0));
        out.push(line(g, 0.0, g + arm, 0.0));
        if top {
            out.push(line(0.0, -g - arm, 0.0, -g));
        }
        out.push(line(0.0, g, 0.0, g + arm));
    };

    let mut out = Vec::new();
    match s.shape {
        Shape::ClassicCross => cross(&mut out, !s.t_style),
        Shape::CircleCross => {
            cross(&mut out, !s.t_style);
            out.push(ring);
        }
        Shape::Ring => out.push(ring),
        Shape::Bracket => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let (x, y) = (sx * g, sy * g);
                out.push(line(x, y, x + sx * arm, y));
                out.push(line(x, y, x, y + sy * arm));
            }
        }
        Shape::Square => {
            let h = (g + arm / 2.0).max(2.0);
            out.push(Prim::Poly { points: vec![(-h, -h), (h, -h), (h, h), (-h, h)], width });
        }
        Shape::Diamond => {
            let h = (arm / 2.0 + s.gap as f32 / 3.0).max(2.0);
            out.push(Prim::Poly { points: vec![(0.0, -h), (h, 0.0), (0.0, h), (-h, 0.0)], width });
        }
        Shape::Chevron => {
            out.push(line(-arm, -arm, -g, 0.0));
            out.push(line(-arm, arm, -g, 0.0));
            out.push(line(g, 0.0, arm, -arm));
            out.push(line(g, 0.0, arm, arm));
        }
        Shape::Sniper => {
            let reach = arm + g;
            out.push(line(-reach, 0.0, -g, 0.0));
            out.push(line(g, 0.0, reach, 0.0));
            out.push(line(0.0, -reach, 0.0, -g));
            out.push(line(0.0, g, 0.0, reach));
        }
        Shape::CustomGrid => {
            let cell = s.custom_cell_size.max(1) as f32;
            let start = -(s.custom_grid_size.max(8) as f32 * cell) / 2.0;
            out.extend(s.custom_filled_cells.iter().map(|c| Prim::Fill {
                x: start + c[0] as f32 * cell,
                y: start + c[1] as f32 * cell,
                w: cell,
                h: cell,
            }));
        }
        Shape::Dot => {}
    }
    if s.center_dot || s.shape == Shape::Dot {
        out.push(Prim::Fill { x: -dot / 2.0, y: -dot / 2.0, w: dot, h: dot });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn t_style_drops_the_top_arm() {
        let full = Style { center_dot: false, ..Style::default() };
        let t = Style { t_style: true, ..full.clone() };
        assert_eq!(layers(&full)[0].prims.len(), 4);
        assert_eq!(layers(&t)[0].prims.len(), 3);
    }

    #[test]
    fn animation_changes_the_picture_and_stays_bounded() {
        for d in crate::builtin_catalog().iter().filter(|d| !d.style.animation.is_none()) {
            let quarter = d.style.animation.period_ms() / 3;
            assert_ne!(d.style.frame_at(0), d.style.frame_at(quarter), "{}", d.id());
            assert!(d.style.frame_at(quarter).canvas_size() < 120, "{}", d.id());
        }
    }

    #[test]
    fn every_builtin_has_something_to_draw_and_an_odd_canvas() {
        for d in crate::builtin_catalog() {
            assert!(layers(&d.style).iter().any(|l| !l.prims.is_empty()), "{}", d.id());
            assert_eq!(d.style.canvas_size() % 2, 1, "{}", d.id());
        }
    }
}
