//! Perspective transform: flattens the page quad into a rectangle.

use crate::image::sample_rgba;
use alloc::{vec, vec::Vec};

fn abs(x: f64) -> f64 {
    if x < 0.0 {
        -x
    } else {
        x
    }
}

/// Homography `h` (row-major 3x3, `h[8] == 1`) with `h * from[i] ~ to[i]`.
/// Returns `None` when the points are degenerate (e.g. three of them on a line).
pub fn homography(from: &[(f64, f64); 4], to: &[(f64, f64); 4]) -> Option<[f64; 9]> {
    // 8 equations, 8 unknowns, augmented with the right-hand side.
    let mut a = [[0.0f64; 9]; 8];
    for i in 0..4 {
        let ((x, y), (u, v)) = (from[i], to[i]);
        a[2 * i] = [x, y, 1.0, 0.0, 0.0, 0.0, -x * u, -y * u, u];
        a[2 * i + 1] = [0.0, 0.0, 0.0, x, y, 1.0, -x * v, -y * v, v];
    }
    // Gaussian elimination with partial pivoting.
    for col in 0..8 {
        let pivot = (col..8).max_by(|&i, &j| abs(a[i][col]).total_cmp(&abs(a[j][col])))?;
        if abs(a[pivot][col]) < 1e-12 {
            return None;
        }
        a.swap(col, pivot);
        let pivot_row = a[col];
        for (row, r) in a.iter_mut().enumerate() {
            if row != col {
                let factor = r[col] / pivot_row[col];
                for (v, p) in r[col..].iter_mut().zip(&pivot_row[col..]) {
                    *v -= factor * p;
                }
            }
        }
    }
    let mut h = [0.0f64; 9];
    for i in 0..8 {
        h[i] = a[i][8] / a[i][i];
    }
    h[8] = 1.0;
    Some(h)
}

pub fn warp(
    rgba: &[u8],
    w: usize,
    h: usize,
    quad: &[f32],
    out_w: usize,
    out_h: usize,
) -> Option<Vec<u8>> {
    let src = [
        (quad[0] as f64, quad[1] as f64),
        (quad[2] as f64, quad[3] as f64),
        (quad[4] as f64, quad[5] as f64),
        (quad[6] as f64, quad[7] as f64),
    ];
    let (rw, rh) = ((out_w - 1) as f64, (out_h - 1) as f64);
    let dst = [(0.0, 0.0), (rw, 0.0), (rw, rh), (0.0, rh)];
    // Inverse mapping: for every output pixel, find where it comes from in the photo.
    let m = homography(&dst, &src)?;
    let mut out = vec![0u8; out_w * out_h * 4];
    for y in 0..out_h {
        let yf = y as f64;
        for x in 0..out_w {
            let xf = x as f64;
            let d = m[6] * xf + m[7] * yf + m[8];
            if abs(d) < 1e-12 {
                continue;
            }
            let sx = (m[0] * xf + m[1] * yf + m[2]) / d;
            let sy = (m[3] * xf + m[4] * yf + m[5]) / d;
            let i = (y * out_w + x) * 4;
            sample_rgba(rgba, w, h, sx as f32, sy as f32, &mut out[i..i + 4]);
        }
    }
    Some(out)
}
