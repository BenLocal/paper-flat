//! Pixel helpers shared by the other modules.

use alloc::{vec, vec::Vec};

/// Luma of each RGBA pixel (BT.601 weights, integer).
pub fn gray(rgba: &[u8]) -> Vec<u8> {
    rgba.as_chunks::<4>()
        .0
        .iter()
        .map(|p| ((77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8) as u8)
        .collect()
}

/// Expands a single-channel image back to opaque RGBA.
pub fn gray_to_rgba(g: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(g.len() * 4);
    for &v in g {
        out.extend_from_slice(&[v, v, v, 255]);
    }
    out
}

/// Bilinear sample of one channel at `(x, y)`; coordinates are clamped to the image.
#[inline]
pub fn sample(data: &[u8], w: usize, h: usize, channels: usize, c: usize, x: f32, y: f32) -> f32 {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    // Truncation is floor here because x and y are not negative.
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let p = |xx: usize, yy: usize| data[(yy * w + xx) * channels + c] as f32;
    let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
    let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Bilinear sample of an RGBA pixel into `out` (alpha is always 255).
#[inline]
pub fn sample_rgba(rgba: &[u8], w: usize, h: usize, x: f32, y: f32, out: &mut [u8]) {
    for (c, o) in out.iter_mut().take(3).enumerate() {
        *o = (sample(rgba, w, h, 4, c, x, y) + 0.5) as u8;
    }
    out[3] = 255;
}

pub fn resize(rgba: &[u8], w: usize, h: usize, out_w: usize, out_h: usize) -> Vec<u8> {
    let mut out = vec![0u8; out_w * out_h * 4];
    let (sx, sy) = (w as f32 / out_w as f32, h as f32 / out_h as f32);
    for y in 0..out_h {
        let src_y = (y as f32 + 0.5) * sy - 0.5;
        for x in 0..out_w {
            let src_x = (x as f32 + 0.5) * sx - 0.5;
            let i = (y * out_w + x) * 4;
            sample_rgba(rgba, w, h, src_x, src_y, &mut out[i..i + 4]);
        }
    }
    out
}

/// Box blur of a single-channel image with radius `r`, using a summed-area table.
pub fn box_blur(g: &[u8], w: usize, h: usize, r: usize) -> Vec<u8> {
    let stride = w + 1;
    let mut sat = vec![0u32; stride * (h + 1)];
    for y in 0..h {
        let mut row = 0u32;
        for x in 0..w {
            row += g[y * w + x] as u32;
            sat[(y + 1) * stride + x + 1] = sat[y * stride + x + 1] + row;
        }
    }
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        let (y0, y1) = (y.saturating_sub(r), (y + r + 1).min(h));
        for x in 0..w {
            let (x0, x1) = (x.saturating_sub(r), (x + r + 1).min(w));
            let sum = sat[y1 * stride + x1] + sat[y0 * stride + x0]
                - sat[y0 * stride + x1]
                - sat[y1 * stride + x0];
            out[y * w + x] = (sum / ((x1 - x0) * (y1 - y0)) as u32) as u8;
        }
    }
    out
}

/// 3x3 max filter (grayscale dilation).
pub fn max3(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let mut out = vec![0u8; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut m = 0u8;
            for yy in y.saturating_sub(1)..(y + 2).min(h) {
                for xx in x.saturating_sub(1)..(x + 2).min(w) {
                    m = m.max(g[yy * w + xx]);
                }
            }
            out[y * w + x] = m;
        }
    }
    out
}

/// Otsu's threshold of a single-channel image.
pub fn otsu(g: &[u8]) -> u8 {
    let mut hist = [0u64; 256];
    for &v in g {
        hist[v as usize] += 1;
    }
    let total = g.len() as f64;
    let sum_all: f64 = hist
        .iter()
        .enumerate()
        .map(|(i, &c)| i as f64 * c as f64)
        .sum();
    let (mut w_bg, mut sum_bg, mut best, mut best_t) = (0.0f64, 0.0f64, -1.0f64, 0u8);
    for (t, &c) in hist.iter().enumerate() {
        w_bg += c as f64;
        if w_bg == 0.0 {
            continue;
        }
        let w_fg = total - w_bg;
        if w_fg == 0.0 {
            break;
        }
        sum_bg += t as f64 * c as f64;
        let mean_bg = sum_bg / w_bg;
        let mean_fg = (sum_all - sum_bg) / w_fg;
        let between = w_bg * w_fg * (mean_bg - mean_fg) * (mean_bg - mean_fg);
        if between > best {
            best = between;
            best_t = t as u8;
        }
    }
    best_t
}
