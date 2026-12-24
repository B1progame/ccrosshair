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
