//! Straightens the text lines of a flattened page, which removes waves and creases that the
//! page's outline does not show.
//!
//! The page is cut into narrow vertical strips. In each strip, the darkness of each row (text
//! makes it dark, the gaps between lines light) gives a profile with one bump per text line.
//! A line that runs uphill shows up in the next strip a little higher, so matching short
//! windows of neighbouring profiles (normalised cross-correlation) gives the slope of the
//! lines at that spot. The slopes go on a grid, gaps and outliers are smoothed over, and
//! summing the slopes along each row gives how far every point sits above or below the
//! straight line through the page's centre column. Each pixel is then taken from there.
//!
//! One round leaves part of a strong wave, so the estimate runs twice, the second time on the
//! result of the first. Pages without enough text lines (photos, drawings) are left alone.
//! Only vertical displacement is corrected.

use crate::geometry::bilinear;
use crate::image::{box_blur, bytes, gray, mat, resize};
use cv_core::{BorderType, Point, Result, Size};
use cv_imgproc::{dilate, get_structuring_element, MorphShape};

/// Long side of the image the lines are measured on, in pixels.
const WORK_SIDE: usize = 600;

/// Number of vertical strips across the page.
const STRIPS: usize = 24;

/// Height of a correlation window, as a fraction of the page height. A window should hold a
/// few text lines.
const WINDOW: f64 = 0.1;

/// Largest shift searched between neighbouring strips, in strip widths: a slope of 0.35.
/// Must stay under half a line spacing, or a line can match its neighbour.
const MAX_SLOPE: f64 = 0.35;

/// Correlation a window match needs to count.
const MIN_CORRELATION: f64 = 0.5;

/// Fraction of the slope grid that must have a match; fewer means there is not enough text.
const MIN_COVERAGE: f64 = 0.25;

/// Smoothing of the slope grid down the page and across it, relative to one measurement.
const SMOOTH_DOWN: f64 = 1.0;
const SMOOTH_ACROSS: f64 = 0.3;

/// A correction larger than this, as a fraction of the page height, is taken as a failure.
const MAX_SHIFT: f64 = 0.08;

/// Spacing of the displacement field's grid, in working-image pixels.
const CELL: usize = 4;

/// Long side of the working copy for a page of `w` x `h`, and its scale.
pub fn work_size(w: usize, h: usize) -> (usize, usize, f64) {
    let scale = (WORK_SIDE as f64 / w.max(h) as f64).min(1.0);
    (
        ((w as f64 * scale).round() as usize).max(1),
        ((h as f64 * scale).round() as usize).max(1),
        scale,
    )
}

/// How to straighten a page, measured on its working copy (see `work_size`).
pub struct Correction {
    first: Field,
    second: Option<Field>,
    scale: f64,
}

impl Correction {
    /// Measures the text lines of the working copy `small`; `None` with too little text.
    pub fn measure(small: &[u8], sw: usize, sh: usize, scale: f64) -> Result<Option<Self>> {
        let Some(first) = estimate(small, sw, sh)? else {
            return Ok(None);
        };
        let once = remap(small, sw, sh, |x, y| y + first.at(x, y), 1.0);
        let second = estimate(&once, sw, sh)?;
        Ok(Some(Correction {
            first,
            second,
            scale,
        }))
    }

    /// Row of the uncorrected page that output pixel `(x, y)` comes from, in the page's own
    /// pixels.
    pub fn row(&self, x: f64, y: f64) -> f64 {
        let (x, y) = (x * self.scale, y * self.scale);
        let y = self.second.as_ref().map_or(y, |f| y + f.at(x, y));
        (y + self.first.at(x, y)) / self.scale
    }
}

/// Returns the page with its text lines straightened, or a copy if it has too little text.
pub fn straighten(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    let (sw, sh, scale) = work_size(w, h);
    let small = if scale < 1.0 {
        bytes(&resize(&mat(rgba, w, h, 4)?, sw, sh)?)?
    } else {
        rgba.to_vec()
    };
    Ok(match Correction::measure(&small, sw, sh, scale)? {
        Some(c) => remap(rgba, w, h, |x, y| c.row(x, y), 1.0),
        None => rgba.to_vec(),
    })
}

/// Samples every output pixel from the same column at the row `source(x, y)`, both in
/// working-image coordinates (`scale` times the image's own).
fn remap(rgba: &[u8], w: usize, h: usize, source: impl Fn(f64, f64) -> f64, scale: f64) -> Vec<u8> {
    let mut out = vec![0u8; w * h * 4];
    for (y, row) in out.chunks_exact_mut(w * 4).enumerate() {
        for (x, px) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let sy = source(x as f64 * scale, y as f64 * scale) / scale;
            bilinear(rgba, w, h, x as f32, sy as f32, px);
        }
    }
    out
}

/// Vertical displacement on a regular grid: the text line through a point sits `at(x, y)`
/// pixels lower than it does at the page's centre column.
struct Field {
    cols: usize,
    rows: usize,
    values: Vec<f64>,
}

impl Field {
    fn at(&self, x: f64, y: f64) -> f64 {
        sample(
            &self.values,
            self.cols,
            self.rows,
            x / CELL as f64,
            y / CELL as f64,
        )
    }
}

/// Bilinear sample of a `cols` x `rows` grid at grid coordinates `(x, y)`, clamped.
fn sample(grid: &[f64], cols: usize, rows: usize, x: f64, y: f64) -> f64 {
    let x = x.clamp(0.0, (cols - 1) as f64);
    let y = y.clamp(0.0, (rows - 1) as f64);
    let (x0, y0) = (x as usize, y as usize);
    let (x1, y1) = ((x0 + 1).min(cols - 1), (y0 + 1).min(rows - 1));
    let (fx, fy) = (x - x0 as f64, y - y0 as f64);
    let g = |c: usize, r: usize| grid[r * cols + c];
    let top = g(x0, y0) * (1.0 - fx) + g(x1, y0) * fx;
    let bottom = g(x0, y1) * (1.0 - fx) + g(x1, y1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// Slopes of the text lines between neighbouring strips, on a grid of `cols` strip boundaries
/// by `rows` window centres, with weights (mean 1; 0 where nothing matched).
struct Slopes {
    slopes: Vec<f64>,
    weights: Vec<f64>,
    cols: usize,
    rows: usize,
    /// Strip width, and the first window centre and the spacing between centres, in pixels.
    strip: f64,
    first: usize,
    step: usize,
}

/// Measures the text lines' slopes; `None` without enough text.
fn measure(rgba: &[u8], w: usize, h: usize) -> Result<Option<Slopes>> {
    let strip = w as f64 / STRIPS as f64;
    let win = (h as f64 * WINDOW) as usize;
    let max_shift = (strip * MAX_SLOPE) as usize;
    let step = (win / 2).max(1);
    let first = win / 2 + max_shift;
    if win < 8 || max_shift < 2 || h < 2 * first + 1 {
        return Ok(None);
    }
    let centres: Vec<usize> = (first..h - first).step_by(step).collect();
    let profiles = profiles(rgba, w, h, strip)?;

    // Slope between strips j and j + 1 at each window centre, with a weight.
    let (cols, rows) = (STRIPS - 1, centres.len());
    let mut slopes = vec![0.0; cols * rows];
    let mut weights = vec![0.0; cols * rows];
    for j in 0..cols {
        for (k, &c) in centres.iter().enumerate() {
            if let Some((shift, weight)) =
                matched(&profiles[j], &profiles[j + 1], c, win, max_shift)
            {
                slopes[k * cols + j] = shift / strip;
                weights[k * cols + j] = weight;
            }
        }
    }
    let found = weights.iter().filter(|&&v| v > 0.0).count();
    if (found as f64) < MIN_COVERAGE * (cols * rows) as f64 {
        return Ok(None);
    }
    let mean = weights.iter().sum::<f64>() / found as f64;
    weights.iter_mut().for_each(|v| *v /= mean);
    Ok(Some(Slopes {
        slopes,
        weights,
        cols,
        rows,
        strip,
        first,
        step,
    }))
}

/// Root mean square of the measured text line slopes: about 0 for straight, level lines.
/// `None` without enough text.
#[cfg(test)]
pub fn waviness(rgba: &[u8], w: usize, h: usize) -> Result<Option<f64>> {
    Ok(measure(rgba, w, h)?.map(|m| {
        let total: f64 = m.weights.iter().sum();
        let sum: f64 = m
            .slopes
            .iter()
            .zip(&m.weights)
            .map(|(s, wt)| s * s * wt)
            .sum();
        (sum / total).sqrt()
    }))
}

/// Measures the text lines' slopes and turns them into a displacement field.
fn estimate(rgba: &[u8], w: usize, h: usize) -> Result<Option<Field>> {
    let Some(Slopes {
        slopes,
        mut weights,
        cols,
        rows,
        strip,
        first,
        step,
    }) = measure(rgba, w, h)?
    else {
        return Ok(None);
    };

    // Smooth, then drop the weight of measurements far from the smooth result and redo it.
    let grid = smooth(&slopes, &weights, cols, rows);
    let mut residuals: Vec<f64> = (0..slopes.len())
        .filter(|&i| weights[i] > 0.0)
        .map(|i| (slopes[i] - grid[i]).abs())
        .collect();
    residuals.sort_by(f64::total_cmp);
    let spread = 1.4826 * residuals[residuals.len() / 2] + 1e-6;
    for (i, v) in weights.iter_mut().enumerate() {
        *v *= (2.0 * spread / (slopes[i] - grid[i]).abs().max(1e-9)).min(1.0);
    }
    let grid = smooth(&slopes, &weights, cols, rows);

    // Slope at a point of the page: the grid's columns sit on the strip boundaries.
    let slope = |x: f64, y: f64| {
        sample(
            &grid,
            cols,
            rows,
            x / strip - 1.0,
            (y - first as f64) / step as f64,
        )
    };
    // Sum the slopes along each row, then measure from the centre column.
    let (fc, fr) = (w.div_ceil(CELL) + 1, h.div_ceil(CELL) + 1);
    let mut values = vec![0.0; fc * fr];
    let mid = fc / 2;
    for (r, row) in values.chunks_exact_mut(fc).enumerate() {
        let y = (r * CELL) as f64;
        for c in 1..fc {
            let x = ((c as f64) - 0.5) * CELL as f64;
            row[c] = row[c - 1] + slope(x, y) * CELL as f64;
        }
        let centre = row[mid];
        row.iter_mut().for_each(|v| *v -= centre);
    }
    let largest = values.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    if largest > MAX_SHIFT * h as f64 {
        return Ok(None);
    }
    Ok(Some(Field {
        cols: fc,
        rows: fr,
        values,
    }))
}

/// Darkness of each row in each strip, lightly smoothed. Darkness is how much a pixel falls
/// below the local paper brightness; strongly coloured strokes (pen scribbles, pictures) are
/// left out, since text is close to grey.
fn profiles(rgba: &[u8], w: usize, h: usize, strip: f64) -> Result<Vec<Vec<f64>>> {
    let img = mat(rgba, w, h, 4)?;
    let g = gray(&img)?;
    // Paper brightness: the brightest pixel nearby, then blurred, on a quarter-size copy
    // (dilating at full size is slow in opencv-no-c).
    let (qw, qh) = (w.div_ceil(4), h.div_ceil(4));
    let k = ((qw / 70) | 1).max(3) as i32;
    let kernel = get_structuring_element(MorphShape::Rect, Size::new(k, k), Point::new(-1, -1))?;
    let paper = dilate(
        &resize(&g, qw, qh)?,
        &kernel,
        Point::new(-1, -1),
        1,
        BorderType::Replicate,
    )?;
    let paper = bytes(&resize(&box_blur(&paper, (qw / 66).max(2))?, w, h)?)?;
    let g = bytes(&g)?;
    let dark: Vec<f64> = rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(g.iter().zip(&paper))
        .map(|(p, (&v, &bg))| {
            let chroma = p[..3].iter().max().unwrap() - p[..3].iter().min().unwrap();
            if chroma >= 70 {
                return 0.0;
            }
            let ratio = v as f64 / bg.max(1) as f64;
            ((0.85 - ratio) / 0.4).clamp(0.0, 1.0)
        })
        .collect();

    let kernel = [1.0, 4.0, 6.0, 4.0, 1.0].map(|v| v / 16.0);
    Ok((0..STRIPS)
        .map(|j| {
            let (a, b) = (
                (j as f64 * strip) as usize,
                ((j + 1) as f64 * strip) as usize,
            );
            let n = (b - a).max(1) as f64;
            let raw: Vec<f64> = dark
                .chunks_exact(w)
                .map(|row| row[a..b.min(w)].iter().sum::<f64>() / n)
                .collect();
            (0..h)
                .map(|y| {
                    kernel
                        .iter()
                        .enumerate()
                        .map(|(i, k)| k * raw[(y + i).saturating_sub(2).min(h - 1)])
                        .sum()
                })
                .collect()
        })
        .collect())
}

/// Shift of profile `b` against `a` in the window of `win` rows around `centre`, to a fraction
/// of a pixel, and the match's weight; `None` without text there or a clear match.
fn matched(
    a: &[f64],
    b: &[f64],
    centre: usize,
    win: usize,
    max_shift: usize,
) -> Option<(f64, f64)> {
    let start = centre - win / 2;
    let za = centred(&a[start..start + win]);
    let spread = (za.iter().map(|v| v * v).sum::<f64>() / win as f64).sqrt();
    if spread < 0.02 {
        return None;
    }
    let scores: Vec<f64> = (0..=2 * max_shift)
        .map(|s| {
            let zb = centred(&b[start + s - max_shift..start + s - max_shift + win]);
            let num: f64 = za.iter().zip(&zb).map(|(x, y)| x * y).sum();
            let den = za.iter().map(|v| v * v).sum::<f64>() * zb.iter().map(|v| v * v).sum::<f64>();
            num / (den.sqrt() + 1e-9)
        })
        .collect();
    let (k, &best) = scores
        .iter()
        .enumerate()
        .max_by(|x, y| x.1.total_cmp(y.1))?;
    if best < MIN_CORRELATION || k == 0 || k == scores.len() - 1 {
        return None;
    }
    // Parabola through the peak and its neighbours.
    let (l, r) = (scores[k - 1], scores[k + 1]);
    let curve = l - 2.0 * best + r;
    let frac = if curve < 0.0 {
        (l - r) / (2.0 * curve)
    } else {
        0.0
    };
    Some((k as f64 - max_shift as f64 + frac, best * best * spread))
}

fn centred(v: &[f64]) -> Vec<f64> {
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    v.iter().map(|x| x - mean).collect()
}

/// Least-squares fit of a grid to weighted measurements, pulled towards its neighbours down
/// (`SMOOTH_DOWN`) and across (`SMOOTH_ACROSS`) the page; Gauss-Seidel iterations.
fn smooth(values: &[f64], weights: &[f64], cols: usize, rows: usize) -> Vec<f64> {
    let mut g = vec![0.0; cols * rows];
    for _ in 0..600 {
        for r in 0..rows {
            for c in 0..cols {
                let i = r * cols + c;
                let (mut num, mut den) = (weights[i] * values[i], weights[i]);
                let mut pull = |j: usize, s: f64| {
                    num += s * g[j];
                    den += s;
                };
                if r > 0 {
                    pull(i - cols, SMOOTH_DOWN);
                }
                if r + 1 < rows {
                    pull(i + cols, SMOOTH_DOWN);
                }
                if c > 0 {
                    pull(i - 1, SMOOTH_ACROSS);
                }
                if c + 1 < cols {
                    pull(i + 1, SMOOTH_ACROSS);
                }
                g[i] = num / den;
            }
        }
    }
    g
}
