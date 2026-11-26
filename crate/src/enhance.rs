//! Filters for the flattened page.
//!
//! "Enhance" and "black and white" divide each pixel by an estimate of the paper's brightness
//! at that spot, which removes shadows and uneven lighting. The estimate is computed on a
//! small copy of the image: block maximum (drops thin dark text), one more 3x3 max, then a
//! box blur.
//!
//! "Enhance" estimates the paper per colour channel, so the paper's own colour is divided out
//! too and it turns white. On strongly coloured paper the weak channels carry too little
//! signal to recover ink colour from (green card has almost no red), so the page comes out
//! in grey levels there; on white or slightly tinted paper ink keeps its colour.

use crate::image::{box_blur, gray, gray_to_rgba, max3, sample};
use alloc::{vec, vec::Vec};

pub const GRAY: u8 = 1;
pub const DOCUMENT: u8 = 2;
pub const BLACK_WHITE: u8 = 3;

/// Small side of the background estimate's working image, in pixels.
const BACKGROUND_SIDE: usize = 256;

/// Paper whose (max - min) / max over its mean RGB exceeds this is treated as coloured.
const COLOURED_PAPER: f32 = 0.35;

pub fn enhance(rgba: &[u8], w: usize, h: usize, mode: u8) -> Vec<u8> {
    match mode {
        GRAY => gray_to_rgba(&gray(rgba)),
        DOCUMENT => document(rgba, w, h),
        BLACK_WHITE => black_white(rgba, w, h),
        // 0 (original) and unknown modes.
        _ => rgba.to_vec(),
    }
}

/// Paper brightness at every pixel, at full resolution.
fn background(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let k = (w.max(h) / BACKGROUND_SIDE).max(1);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let mut small = vec![0u8; sw * sh];
    for y in 0..h {
        for x in 0..w {
            let s = &mut small[(y / k) * sw + x / k];
            *s = (*s).max(g[y * w + x]);
        }
    }
    let small = max3(&small, sw, sh);
    let small = box_blur(&small, sw, sh, (sw.max(sh) / 24).max(2));
    let mut out = vec![0u8; w * h];
    let inv = 1.0 / k as f32;
    for y in 0..h {
        let sy = (y as f32 + 0.5) * inv - 0.5;
        for x in 0..w {
            let sx = (x as f32 + 0.5) * inv - 0.5;
            out[y * w + x] = (sample(&small, sw, sh, 1, 0, sx, sy) + 0.5) as u8;
        }
    }
    out
}

/// `v / bg` scaled so that paper maps to 255.
#[inline]
fn normalize(v: u8, bg: u8) -> u32 {
    (v as u32 * 255 / (bg as u32).max(16)).min(255)
}

/// Linear stretch of `[lo, hi]` to `[0, 255]`.
#[inline]
fn stretch(v: u32, lo: u32, hi: u32) -> u8 {
    (v.saturating_sub(lo) * 255 / (hi - lo)).min(255) as u8
}

fn channel(rgba: &[u8], c: usize) -> Vec<u8> {
    rgba.as_chunks::<4>().0.iter().map(|p| p[c]).collect()
}

/// Whether the paper colour `bg` (one estimate per channel) is far from grey.
fn coloured(bg: &[Vec<u8>; 3]) -> bool {
    let mean = bg
        .each_ref()
        .map(|b| b.iter().map(|&v| v as u64).sum::<u64>() as f32 / b.len().max(1) as f32);
    let (lo, hi) = (
        mean.iter().copied().fold(f32::MAX, f32::min),
        mean.iter().copied().fold(0.0, f32::max),
    );
    hi > 0.0 && (hi - lo) / hi > COLOURED_PAPER
}

fn document(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bg = [0, 1, 2].map(|c| background(&channel(rgba, c), w, h));
    let px = rgba.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(rgba.len());
    if coloured(&bg) {
        // Grey levels of the page divided by the grey level of the paper. Ink on coloured
        // paper is closer to the paper in grey level than on white, so the stretch is steeper.
        for (i, p) in px.iter().enumerate() {
            let luma =
                |r: u8, g: u8, b: u8| ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
            let v = stretch(
                normalize(luma(p[0], p[1], p[2]), luma(bg[0][i], bg[1][i], bg[2][i])),
                110,
                225,
            );
            out.extend_from_slice(&[v, v, v, 255]);
        }
    } else {
        for (i, p) in px.iter().enumerate() {
            for c in 0..3 {
                out.push(stretch(normalize(p[c], bg[c][i]), 50, 235));
            }
            out.push(255);
        }
    }
    out
}

fn black_white(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let g = gray(rgba);
    let bg = background(&g, w, h);
    // Short ramp instead of a hard threshold keeps stroke edges smooth.
    let bw: Vec<u8> = g
        .iter()
        .zip(&bg)
        .map(|(&v, &b)| stretch(normalize(v, b), 170, 215))
        .collect();
    gray_to_rgba(&bw)
}
