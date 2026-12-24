use crate::geometry::{layers, Prim};
use crate::style::Style;
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};

/// Premultiplied BGRA pixels, the layout a Windows layered window expects.
pub fn render_bgra(style: &Style) -> (u32, Vec<u8>) {
    let size = style.canvas_size();
    let mut pixmap = Pixmap::new(size, size).expect("canvas size is bounded");
    // An odd canvas has its centre pixel in the middle; drawing on the pixel boundary keeps
    // even-width strokes crisp.
    let c = (size / 2) as f32;
    let transform = Transform::from_rotate(style.rotation_degrees).post_translate(c, c);

    for layer in layers(style) {
        let [r, g, b, a] = layer.color;
        let mut paint = Paint::default();
        paint.set_color(Color::from_rgba8(r, g, b, a));
        paint.anti_alias = true;
        for prim in layer.prims {
            let mut path = PathBuilder::new();
            let mut stroke = Stroke::default();
            let filled = match prim {
                Prim::Line { from, to, width } => {
                    path.move_to(from.0, from.1);
                    path.line_to(to.0, to.1);
                    stroke.width = width;
                    stroke.line_cap = LineCap::Square;
                    false
                }
                Prim::Ring { radius, width } => {
                    path.push_circle(0.0, 0.0, radius);
                    stroke.width = width;
                    false
                }
                Prim::Poly { points, width } => {
                    for (i, p) in points.iter().enumerate() {
                        if i == 0 {
                            path.move_to(p.0, p.1);
                        } else {
                            path.line_to(p.0, p.1);
                        }
                    }
                    path.close();
                    stroke.width = width;
                    false
                }
                Prim::Fill { x, y, w, h } => {
                    if let Some(rect) = Rect::from_xywh(x, y, w, h) {
                        path.push_rect(rect);
                    }
                    true
                }
            };
            let Some(path) = path.finish() else { continue };
            if filled {
                pixmap.fill_path(&path, &paint, FillRule::Winding, transform, None);
            } else {
                pixmap.stroke_path(&path, &paint, &stroke, transform, None);
            }
        }
    }

    let mut data = pixmap.take();
    for px in data.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    (size, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_visible_pixels_for_every_builtin() {
        for d in crate::builtin_catalog() {
            let (size, data) = render_bgra(&d.style);
            assert_eq!(data.len(), (size * size * 4) as usize);
            assert!(data.chunks_exact(4).any(|p| p[3] > 0), "{}", d.id());
        }
    }
}
