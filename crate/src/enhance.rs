//! Filters for the flattened page.
//!
//! "Enhance" and "black and white" divide each pixel by an estimate of the paper's brightness
//! at that spot, which removes shadows and uneven lighting. The estimate is computed on a
//! small copy of the image: block maximum (drops thin dark text), one more 3x3 max, then a
//! box blur.

use crate::image::{box_blur, gray, gray_to_rgba, max3, sample};
use alloc::{vec, vec::Vec};

pub const GRAY: u8 = 1;
pub const DOCUMENT: u8 = 2;
pub const BLACK_WHITE: u8 = 3;

/// Small side of the background estimate's working image, in pixels.
const BACKGROUND_SIDE: usize = 256;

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

fn document(rgba: &[u8], w: usize, h: usize) -> Vec<u8> {
    let bg = background(&gray(rgba), w, h);
    let mut out = Vec::with_capacity(rgba.len());
    for (p, &b) in rgba.as_chunks::<4>().0.iter().zip(&bg) {
        for &c in &p[..3] {
            out.push(stretch(normalize(c, b), 50, 235));
        }
        out.push(255);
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
