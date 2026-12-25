//! Separable fixed-point resampling and the full-range BT.601 YCbCr transform.

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Filter {
    Nearest,
    Bilinear,
    Bicubic,
}

const SHIFT: i32 = 14;

/// Per output index: first source index plus `taps` weights summing to 1 << SHIFT.
struct Weights {
    taps: usize,
    start: Vec<usize>,
    values: Vec<i32>,
}

fn weights(src: usize, dst: usize, filter: Filter) -> Weights {
    let ratio = src as f32 / dst as f32;
    let (radius, scale) = match filter {
        Filter::Nearest => (0.0, 1.0),
        // Widen the kernel when shrinking so it does not alias.
        Filter::Bilinear => (1.0, ratio.max(1.0)),
        Filter::Bicubic => (2.0, ratio.max(1.0)),
    };
    let support = radius * scale;
    let taps = if filter == Filter::Nearest {
        1
    } else {
        ((support * 2.0).ceil() as usize + 1).min(src)
    };
    let mut start = Vec::with_capacity(dst);
    let mut values = vec![0; dst * taps];
    let mut raw = vec![0.0f32; taps];
    for i in 0..dst {
        let centre = (i as f32 + 0.5) * ratio - 0.5;
        if filter == Filter::Nearest {
            start.push(
                ((i as f32 + 0.5) * ratio)
                    .floor()
                    .clamp(0.0, (src - 1) as f32) as usize,
            );
            values[i] = 1 << SHIFT;
            continue;
        }
        let first = ((centre - support).ceil().max(0.0) as usize).min(src - taps);
        start.push(first);
        for (k, value) in raw.iter_mut().enumerate() {
            let x = (((first + k) as f32 - centre) / scale).abs();
            *value = match filter {
                Filter::Bilinear => (1.0 - x).max(0.0),
                _ if x < 1.0 => (1.5 * x - 2.5) * x * x + 1.0,
                _ if x < 2.0 => ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0,
                _ => 0.0,
            };
        }
        let sum: f32 = raw.iter().sum();
        let slot = &mut values[i * taps..(i + 1) * taps];
        for (w, v) in slot.iter_mut().zip(&raw) {
            *w = (v / sum * (1 << SHIFT) as f32).round() as i32;
        }
        let error = (1 << SHIFT) - slot.iter().sum::<i32>();
        if let Some(largest) = slot.iter_mut().max() {
            *largest += error;
        }
    }
    Weights {
        taps,
        start,
        values,
    }
}

/// Resizes an interleaved image with `C` channels. `out` is reused between frames.
pub fn resize<const C: usize>(
    src: &[u8],
    (sw, sh): (usize, usize),
    (dw, dh): (usize, usize),
    filter: Filter,
    out: &mut Vec<u8>,
) {
    assert_eq!(src.len(), sw * sh * C);
    assert!(sw > 0 && sh > 0 && dw > 0 && dh > 0);
    out.clear();
    out.resize(dw * dh * C, 0);
    let horizontal = weights(sw, dw, filter);
    let vertical = weights(sh, dh, filter);
    let round = 1 << (SHIFT - 1);
    let clamp = |v: i32| ((v + round) >> SHIFT).clamp(0, 255) as u8;

    let mut middle = vec![0u8; dw * sh * C];
    for (row, out_row) in src
        .chunks_exact(sw * C)
        .zip(middle.chunks_exact_mut(dw * C))
    {
        for (x, pixel) in out_row.chunks_exact_mut(C).enumerate() {
            let first = horizontal.start[x] * C;
            let w = &horizontal.values[x * horizontal.taps..(x + 1) * horizontal.taps];
            let mut sum = [0i32; C];
            for (source, &weight) in row[first..first + w.len() * C].chunks_exact(C).zip(w) {
                for c in 0..C {
                    sum[c] += source[c] as i32 * weight;
                }
            }
            for c in 0..C {
                pixel[c] = clamp(sum[c]);
            }
        }
    }
    let mut sum = vec![0i32; dw * C];
    for (y, out_row) in out.chunks_exact_mut(dw * C).enumerate() {
        sum.fill(0);
        let w = &vertical.values[y * vertical.taps..(y + 1) * vertical.taps];
        for (k, &weight) in w.iter().enumerate() {
            let from = (vertical.start[y] + k) * dw * C;
            for (s, &v) in sum.iter_mut().zip(&middle[from..from + dw * C]) {
                *s += v as i32 * weight;
            }
        }
        for (o, &s) in out_row.iter_mut().zip(&sum) {
            *o = clamp(s);
        }
    }
}

/// Covers the game's own crosshair in the middle of an RGB image by blending, row by row, between
/// the pixels just left and right of a circle. Pixels outside the circle are not touched. When the
/// two sides of the middle row differ too much it does nothing and returns false. It cannot bring
/// back what the game's crosshair hides. `preview` draws the circle. Ported from 1.x.
pub fn clean_center(rgb: &mut [u8], width: usize, height: usize, radius: u32, strength: u8, preview: bool) -> bool {
    let radius = radius as usize;
    if radius == 0 || width < radius * 2 + 2 || height < radius * 2 + 2 || rgb.len() != width * height * 3 {
        return false;
    }
    let (cx, cy) = (width / 2, height / 2);
    let r = radius.min(cx.saturating_sub(1)).min(cy.saturating_sub(1)).min(width - 2 - cx).min(height - 1 - cy);
    if r == 0 {
        return false;
    }
    let at = |x: usize, y: usize| (y * width + x) * 3;
    let (left, right) = (at(cx - r - 1, cy), at(cx + r + 1, cy));
    let delta = (0..3).map(|c| rgb[left + c].abs_diff(rgb[right + c])).max().unwrap_or(0);
    // 1.x gives up below a confidence of 0.15, a difference of 136.
    let applied = 1.0 - delta as f32 / 160.0 >= 0.15;
    if applied {
        let opacity = strength.min(100) as f32 / 100.0;
        let limit = (r as f32 + 0.5) * (r as f32 + 0.5);
        for y in cy - r..=cy + r {
            let dy = y as i64 - cy as i64;
            let half = ((r * r).saturating_sub((dy * dy) as usize) as f64).sqrt() as usize;
            let a = at(cx - half - 1, y);
            let b = at(cx + half + 1, y);
            let from = [rgb[a], rgb[a + 1], rgb[a + 2]];
            let to = [rgb[b], rgb[b + 1], rgb[b + 2]];
            for x in cx - half..=cx + half {
                let dx = x as f32 - cx as f32;
                if dx * dx + (dy * dy) as f32 > limit {
                    continue;
                }
                let t = ((x + half - cx) as f32 + 0.5) / (2 * half + 1) as f32;
                let pixel = at(x, y);
                for c in 0..3 {
                    let fill = from[c] as f32 + (to[c] as f32 - from[c] as f32) * t;
                    rgb[pixel + c] = byte(rgb[pixel + c] as f32 + (fill - rgb[pixel + c] as f32) * opacity);
                }
            }
        }
    }
    if preview {
        for y in 0..height {
            for x in 0..width {
                let d = (x as f32 - cx as f32).hypot(y as f32 - cy as f32);
                if (d - r as f32).abs() < 0.5 {
                    rgb[at(x, y)..at(x, y) + 3].copy_from_slice(&[255, 70, 210]);
                }
            }
        }
    }
    applied
}

fn byte(v: f32) -> u8 {
    v.round().clamp(0.0, 255.0) as u8
}

/// Same matrix as the Python implementation; Cb/Cr are offset by 128.
pub fn rgb_to_ycbcr([r, g, b]: [u8; 3]) -> [f32; 3] {
    let (r, g, b) = (r as f32, g as f32, b as f32);
    [
        0.299 * r + 0.587 * g + 0.114 * b,
        -0.168736 * r - 0.331264 * g + 0.5 * b + 128.0,
        0.5 * r - 0.418688 * g - 0.081312 * b + 128.0,
    ]
}

pub fn ycbcr_to_rgb(y: u8, cb: u8, cr: u8) -> [u8; 3] {
    let (y, cb, cr) = (y as f32, cb as f32 - 128.0, cr as f32 - 128.0);
    [
        byte(y + 1.402 * cr),
        byte(y - 0.344136 * cb - 0.714136 * cr),
        byte(y + 1.772 * cb),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaling_keeps_size_flat_colour_and_edges() {
        for filter in [Filter::Nearest, Filter::Bilinear, Filter::Bicubic] {
            for (from, to) in [(5, 17), (40, 13), (122, 224), (3, 3), (1, 8)] {
                let flat: Vec<u8> = [10u8, 130, 250].repeat(from * from);
                let mut out = Vec::new();
                resize::<3>(&flat, (from, from), (to, to), filter, &mut out);
                assert_eq!(out.len(), to * to * 3);
                assert!(
                    out.chunks_exact(3).all(|p| p == [10, 130, 250]),
                    "{filter:?} {from}->{to}"
                );
            }
        }
    }

    #[test]
    fn nearest_repeats_and_bilinear_ramps() {
        let mut out = Vec::new();
        resize::<1>(&[0, 200], (2, 1), (4, 1), Filter::Nearest, &mut out);
        assert_eq!(out, [0, 0, 200, 200]);
        resize::<1>(&[0, 200], (2, 1), (4, 1), Filter::Bilinear, &mut out);
        assert_eq!(out, [0, 50, 150, 200]);
    }

    /// A grey field with a white block in the middle, standing in for a game crosshair.
    fn marked(side: usize, left: u8, right: u8) -> Vec<u8> {
        let mut rgb = Vec::new();
        for y in 0..side {
            for x in 0..side {
                let base = if x < side / 2 { left } else { right };
                let mark = x.abs_diff(side / 2) <= 1 && y.abs_diff(side / 2) <= 1;
                rgb.extend([if mark { 255 } else { base }; 3]);
            }
        }
        rgb
    }

    #[test]
    fn cleanup_covers_only_the_circle_and_abstains_on_a_hard_edge() {
        let side = 21;
        let mut rgb = marked(side, 80, 80);
        assert!(clean_center(&mut rgb, side, side, 4, 100, false));
        assert!(rgb.iter().all(|&v| v == 80));

        let mut half = marked(side, 80, 80);
        assert!(clean_center(&mut half, side, side, 4, 50, false));
        assert!((166..=169).contains(&half[(10 * side + 10) * 3]));

        let source = marked(side, 0, 200);
        let mut kept = source.clone();
        assert!(!clean_center(&mut kept, side, side, 4, 100, false));
        assert_eq!(kept, source);
        assert!(!clean_center(&mut kept, side, side, 4, 100, true));
        assert_ne!(kept, source, "the preview circle is still drawn");

        let mut small = marked(9, 80, 80);
        assert!(!clean_center(&mut small, 9, 9, 24, 100, false), "too small for the circle");
    }

    #[test]
    fn ycbcr_round_trip() {
        for r in (0..=255).step_by(15) {
            for g in (0..=255).step_by(15) {
                for b in (0..=255).step_by(15) {
                    let [y, cb, cr] = rgb_to_ycbcr([r, g, b]);
                    let back = ycbcr_to_rgb(byte(y), byte(cb), byte(cr));
                    for (a, b) in [r, g, b].into_iter().zip(back) {
                        assert!(a.abs_diff(b) <= 2, "{a} {b}");
                    }
                }
            }
        }
    }
}
