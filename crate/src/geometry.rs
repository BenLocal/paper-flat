//! Flattens the page into a rectangle.
//!
//! The four corners fix a perspective transform (`getPerspectiveTransform`). For curved pages,
//! each side also has a bend (see `detect::Page`): the edge strays from the straight side by
//! `offset(t)`. That displacement is spread over the page Coons-patch style, each side's weight
//! falling off linearly towards the opposite side, so the curved edges land on the straight
//! edges of the output and the inside follows smoothly.
//!
//! The sampling loop is our own: `warp_perspective` in opencv-no-c is a per-pixel, per-channel
//! reference implementation that is about ten times slower.

use cv_core::Result;
use cv_imgproc::get_perspective_transform;

type P = (f64, f64);

/// Maps the page with `corners` `[tl, tr, br, bl]` and `bends` (per side, as in
/// `detect::Page`; zero for straight sides) onto an `out_w` x `out_h` rectangle. Fails when the
/// corners are degenerate (e.g. three on a line).
pub fn warp(
    rgba: &[u8],
    w: usize,
    h: usize,
    corners: [P; 4],
    bends: [P; 4],
    out_w: usize,
    out_h: usize,
) -> Result<Vec<u8>> {
    warp_with(rgba, w, h, corners, bends, out_w, out_h, |_, y| y)
}

/// Like `warp`, but output pixel `(x, y)` shows row `row(x, y)` of the flattened page instead
/// of row `y` (same column), so a correction such as `straighten` is applied in the same pass.
#[allow(clippy::too_many_arguments)]
pub fn warp_with(
    rgba: &[u8],
    w: usize,
    h: usize,
    corners: [P; 4],
    bends: [P; 4],
    out_w: usize,
    out_h: usize,
    row: impl Fn(f64, f64) -> f64,
) -> Result<Vec<u8>> {
    let (rw, rh) = ((out_w - 1) as f64, (out_h - 1) as f64);
    let rect = [(0.0, 0.0), (rw, 0.0), (rw, rh), (0.0, rh)];
    // Inverse mapping: for every output pixel, where it comes from in the photo.
    let m = get_perspective_transform(rect, corners)?.0;
    let sides = [0, 1, 2, 3].map(|i| Side::new(corners[i], corners[(i + 1) % 4], bends[i]));
    let curved = bends.iter().any(|&(a, b)| a != 0.0 || b != 0.0);
    let frac = |i: usize, n: usize| {
        if n > 1 {
            i as f64 / (n - 1) as f64
        } else {
            0.0
        }
    };

    let mut out = vec![0u8; out_w * out_h * 4];
    let v_of = |y: f64| {
        if out_h > 1 {
            y / (out_h - 1) as f64
        } else {
            0.0
        }
    };
    for (y, line) in out.chunks_exact_mut(out_w * 4).enumerate() {
        for (x, px) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let xf = x as f64;
            let yf = row(xf, y as f64);
            let v = v_of(yf);
            let d = m[6] * xf + m[7] * yf + m[8];
            if d.abs() < 1e-12 {
                continue;
            }
            let mut sx = (m[0] * xf + m[1] * yf + m[2]) / d;
            let mut sy = (m[3] * xf + m[4] * yf + m[5]) / d;
            if curved {
                let u = frac(x, out_w);
                let top = sides[0].displacement(u);
                let bottom = sides[2].displacement(1.0 - u);
                let (right, left) = (sides[1].displacement(v), sides[3].displacement(1.0 - v));
                sx += (1.0 - v) * top.0 + v * bottom.0 + u * right.0 + (1.0 - u) * left.0;
                sy += (1.0 - v) * top.1 + v * bottom.1 + u * right.1 + (1.0 - u) * left.1;
            }
            bilinear(rgba, w, h, sx as f32, sy as f32, px);
        }
    }
    Ok(out)
}

/// One side of the page, from `a` to `b` going clockwise, with its bend.
struct Side {
    /// Normal towards the inside of the page, as long as the side.
    normal: P,
    bend: P,
}

impl Side {
    fn new(a: P, b: P, bend: P) -> Self {
        // (b - a) turned a quarter: for corners clockwise on screen, it points inwards.
        Side {
            normal: (-(b.1 - a.1), b.0 - a.0),
            bend,
        }
    }

    /// Displacement of the edge from the straight side at fraction `t` along it.
    #[inline]
    fn displacement(&self, t: f64) -> P {
        let off = t * (1.0 - t) * (self.bend.0 + self.bend.1 * t);
        (self.normal.0 * off, self.normal.1 * off)
    }
}

/// Bilinear sample of an RGBA pixel at `(x, y)`, clamped to the image; alpha is 255.
#[inline]
pub(crate) fn bilinear(rgba: &[u8], w: usize, h: usize, x: f32, y: f32, out: &mut [u8; 4]) {
    let x = x.clamp(0.0, (w - 1) as f32);
    let y = y.clamp(0.0, (h - 1) as f32);
    // Truncation is floor here because x and y are not negative.
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    for c in 0..3 {
        let p = |xx: usize, yy: usize| rgba[(yy * w + xx) * 4 + c] as f32;
        let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
        let bottom = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
        out[c] = (top * (1.0 - fy) + bottom * fy + 0.5) as u8;
    }
    out[3] = 255;
}
