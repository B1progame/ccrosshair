use crate::geometry::{layers, Prim};
use crate::style::{Animation, Style};
use std::fmt::Write;

/// Inner SVG markup centred on 0,0. The caller supplies the viewBox.
pub fn body(style: &Style) -> String {
    let mut out = String::new();
    let motion = match style.animation {
        Animation::None => "still-art",
        Animation::Pulse => "anim-pulse",
        Animation::Breathe => "anim-breathe",
        Animation::Spin => "anim-spin",
        Animation::Rainbow => "anim-rainbow",
    };
    let _ = write!(out, "<g class=\"{motion}\"><g transform=\"rotate({})\">", style.rotation_degrees);
    for layer in layers(style) {
        let [r, g, b, a] = layer.color;
        let paint = format!("rgb({r},{g},{b})");
        let _ = write!(out, "<g opacity=\"{:.3}\">", a as f32 / 255.0);
        for prim in layer.prims {
            let _ = match prim {
                Prim::Line { from, to, width } => write!(
                    out,
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{paint}\" stroke-width=\"{width}\" stroke-linecap=\"square\"/>",
                    from.0, from.1, to.0, to.1
                ),
                Prim::Ring { radius, width } => write!(
                    out,
                    "<circle r=\"{radius}\" fill=\"none\" stroke=\"{paint}\" stroke-width=\"{width}\"/>"
                ),
                Prim::Poly { points, width } => {
                    let pts: Vec<String> = points.iter().map(|p| format!("{},{}", p.0, p.1)).collect();
                    write!(
                        out,
                        "<polygon points=\"{}\" fill=\"none\" stroke=\"{paint}\" stroke-width=\"{width}\"/>",
                        pts.join(" ")
                    )
                }
                Prim::Fill { x, y, w, h } => write!(
                    out,
                    "<rect x=\"{x}\" y=\"{y}\" width=\"{w}\" height=\"{h}\" fill=\"{paint}\"/>"
                ),
            };
        }
        out.push_str("</g>");
    }
    out.push_str("</g></g>");
    out
}
