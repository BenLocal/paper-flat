//! Finds the page in a photo.
//!
//! 1. Edges: Canny on the three YCrCb channels of the photo, after a small closing that wipes
//!    out text strokes. Brightness goes through a log curve first, so a step from 35 to 55 in
//!    a shadow counts about as much as one from 140 to 220 in the light; Cr and Cb catch paper
//!    that differs from what it lies on by colour rather than brightness.
//! 2. Candidate regions: the largest piece of the edge map, the largest region lighter than
//!    Otsu's threshold, and the region at the centre whose colour is close to the median colour
//!    there.
//! 3. Each region's outer contour gets a quad: the four convex-hull vertices that span the
//!    largest area, then a line fitted through the contour points along each side (refitted
//!    on points ever closer to the side). Corners are where neighbouring lines meet, so a page
//!    running out of the frame gets corners outside the image.
//! 4. A quad scores by its weakest side: the fraction of that side lying on an edge. A real
//!    page has an edge along all four sides; a quad that also takes in part of the desk has at
//!    least one side crossing open desk or paper.
//! 5. Each side of the winner gets a bend: a cubic fitted to how far the contour strays from
//!    the straight side, so curved pages can be flattened along their edges (see `geometry`).
//!
//! The user can drag the corners in the UI when this gets them wrong.

use crate::image::{box_blur, bytes, gray, mat, otsu};
use cv_core::{BorderType, Mat, MatLike, Point, Result, Size};
use cv_imgproc::{
    approx_poly_dp, arc_length, canny, connected_components_with_stats, contour_area, convex_hull,
    dilate, find_contours, fit_line, gaussian_blur, get_structuring_element, is_contour_convex,
    morphology_ex, ContourApproximation, FitDistance, MorphShape, MorphType, RetrievalMode,
};

/// Corners are pulled this fraction of the way towards the centre. Found on a downscaled
/// copy, they are a few pixels off; erring inwards trims a sliver of page instead of leaving
/// a strip of desk along the edge.
const INSET: f64 = 0.01;

/// Canny thresholds for log brightness and for the two colour channels.
const LIGHTNESS_CANNY: (f64, f64) = (30.0, 90.0);
const COLOUR_CANNY: (f64, f64) = (12.0, 36.0);

/// The two sides of a brightness or colour split must differ at least this much in mean level.
const MIN_CONTRAST: u32 = 24;

/// Quads smaller than this fraction of the image are not treated as a page.
const MIN_AREA: f64 = 0.05;

/// Pixels this close to the image border are "frame", not page edge.
const FRAME: i32 = 2;

/// Every side of the winning quad must lie on an edge for at least this fraction of it.
const MIN_SUPPORT: f64 = 0.3;

/// Bends smaller than this fraction of the side are noise and are dropped.
const MIN_BEND: f64 = 0.005;

/// Corners are refined for curved edges (see `refine`) only when some side of the straight
/// fit bends at least this much. Refining has the freedom to slide corners along a noisy
/// edge, so it is kept for pages that are clearly curved.
const CURVED: f64 = 0.04;

/// A side keeps its bend only if the bent side lies on the edge for this much more of its
/// length than the straight one; on a ragged edge the fitted bend is mostly noise.
const BEND_GAIN: f64 = 0.05;

/// The refined fit has to beat the straight one by this much (see `CURVED`).
const REFINE_GAIN: f64 = 0.15;

/// Fraction of each side of the image, around the centre, that seeds the paper colour.
const SEED_FRACTION: usize = 5; // 1/5

type P = (f64, f64);

/// A found page: corners `[tl, tr, br, bl]` and, per side (top, right, bottom, left), the bend
/// `(a, b)` of `offset(t) = t (1 - t) (a + b t)`: how far the edge lies from the straight side
/// towards the inside of the page, as a fraction of the side's length, at fraction `t` along
/// the side going clockwise.
pub struct Page {
    pub corners: [P; 4],
    pub bends: [P; 4],
}

pub fn detect(rgba: &[u8], w: usize, h: usize) -> Result<Option<Page>> {
    let img = mat(rgba, w, h, 4)?;
    let e = edges(&img)?;
    let near_edge = bytes(&dilate_by(&e, 5)?)?;
    let candidates = [
        Some(bytes(&dilate_by(&e, 3)?)?),
        light_region(&img)?,
        colour_region(&img, w, h)?,
    ];

    let image_area = (w * h) as f64;
    let mut best: Option<(f64, Fit, [P; 4])> = None;
    for mask in candidates.into_iter().flatten() {
        let Some(fit) = fit_quad(&mask, w, h)? else {
            continue;
        };
        // Straight sides through the middle of each edge and, for a clearly curved page, sides
        // refined to end where a curved edge ends; whichever lies on the edges better wins.
        let curved = (0..4).any(|i| peak(bend(&fit, i)) >= CURVED);
        let refined = if curved { refined(&fit) } else { None };
        for (fit, gain) in [(Some(fit), 0.0), (refined, REFINE_GAIN)] {
            let Some(fit) = fit else { continue };
            let q = fit
                .corners
                .map(|(x, y)| Point::new(x.round() as i32, y.round() as i32));
            let area = contour_area(&q, false);
            if !is_contour_convex(&q) || area < MIN_AREA * image_area || area > 4.0 * image_area {
                continue;
            }
            let mut bends = [(0.0, 0.0); 4];
            let mut score = f64::MAX;
            for (i, b) in bends.iter_mut().enumerate() {
                let side = (fit.corners[i], fit.corners[(i + 1) % 4]);
                let straight = support(&near_edge, w, h, side, (0.0, 0.0));
                let bent = bend(&fit, i);
                let along_bend = support(&near_edge, w, h, side, bent);
                let s = if along_bend > straight + BEND_GAIN {
                    *b = bent;
                    along_bend
                } else {
                    straight
                };
                score = score.min(s);
            }
            let score = score - gain;
            if score >= MIN_SUPPORT && best.as_ref().is_none_or(|(s, ..)| score > *s) {
                best = Some((score, fit, bends));
            }
        }
    }
    let Some((_, fit, bends)) = best else {
        return Ok(None);
    };

    let cx = fit.corners.iter().map(|p| p.0).sum::<f64>() / 4.0;
    let cy = fit.corners.iter().map(|p| p.1).sum::<f64>() / 4.0;
    let corners = fit
        .corners
        .map(|(x, y)| (x + (cx - x) * INSET, y + (cy - y) * INSET));
    Ok(Some(Page { corners, bends }))
}

/// Edge map (255 on edges) of an RGBA image.
fn edges(img: &Mat) -> Result<Mat> {
    let (w, h) = (img.cols() as usize, img.rows() as usize);
    let rgba = bytes(img)?;
    let luma = bytes(&gray(img)?)?;
    let log: [u8; 256] =
        std::array::from_fn(|v| (255.0 * (v as f64).ln_1p() / 256f64.ln()).round() as u8);
    // YCrCb's two colour channels (COLOR_RGB2YCrCb), computed here: opencv-no-c converts
    // colour spaces pixel by pixel through generic code, ten times slower than this loop.
    let chroma = |c: usize, k: f32| -> Vec<u8> {
        rgba.as_chunks::<4>()
            .0
            .iter()
            .zip(&luma)
            .map(|(p, &y)| (128.0 + k * (p[c] as f32 - y as f32)).clamp(0.0, 255.0) as u8)
            .collect()
    };
    let channels = [
        luma.iter().map(|&v| log[v as usize]).collect(),
        chroma(0, 0.713),
        chroma(2, 0.564),
    ];
    let kernel = get_structuring_element(MorphShape::Rect, Size::new(5, 5), Point::new(-1, -1))?;
    let mut out = vec![0u8; w * h];
    for (c, ch) in channels.iter().enumerate() {
        // Closing (max, then min) removes dark strokes thinner than the kernel: text.
        let closed = morphology_ex(
            &mat(ch, w, h, 1)?,
            MorphType::Close,
            &kernel,
            Point::new(-1, -1),
            1,
            BorderType::Replicate,
        )?;
        let blurred = gaussian_blur(&closed, Size::new(5, 5), 0.0, 0.0, BorderType::Replicate)?;
        let (lo, hi) = if c == 0 {
            LIGHTNESS_CANNY
        } else {
            COLOUR_CANNY
        };
        for (o, v) in out
            .iter_mut()
            .zip(bytes(&canny(&blurred, lo, hi, 3, false)?)?)
        {
            *o |= v;
        }
    }
    mat(&out, w, h, 1)
}

fn dilate_by(m: &Mat, k: i32) -> Result<Mat> {
    let kernel = get_structuring_element(MorphShape::Rect, Size::new(k, k), Point::new(-1, -1))?;
    dilate(m, &kernel, Point::new(-1, -1), 1, BorderType::Constant)
}

/// Largest region lighter than Otsu's threshold of the gray image.
fn light_region(img: &Mat) -> Result<Option<Vec<u8>>> {
    let blurred = box_blur(&gray(img)?, 2)?;
    let light = otsu(&blurred)?;
    if contrast(&bytes(&blurred)?, &light) < MIN_CONTRAST {
        return Ok(None);
    }
    let (labels, areas) = regions(&light, img.cols() as usize, img.rows() as usize)?;
    Ok((1..areas.len())
        .max_by_key(|&l| areas[l])
        .map(|l| select(&labels, l)))
}

/// Region at the centre whose colour is close to the median colour there.
fn colour_region(img: &Mat, w: usize, h: usize) -> Result<Option<Vec<u8>>> {
    let blurred = bytes(&box_blur(img, 2)?)?;
    let (sx0, sx1) = (
        w / 2 - w / SEED_FRACTION / 2,
        w / 2 + w / SEED_FRACTION / 2 + 1,
    );
    let (sy0, sy1) = (
        h / 2 - h / SEED_FRACTION / 2,
        h / 2 + h / SEED_FRACTION / 2 + 1,
    );
    let seed = [0, 1, 2].map(|c| {
        let mut hist = [0u32; 256];
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                hist[blurred[(y * w + x) * 4 + c] as usize] += 1;
            }
        }
        median(&hist)
    });
    // Distance from the paper colour; the far side of the split is "not paper".
    let dist: Vec<u8> = blurred
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let d: u32 = (0..3)
                .map(|c| (p[c] as i32 - seed[c] as i32).unsigned_abs())
                .sum();
            d.min(255) as u8
        })
        .collect();
    let far = otsu(&mat(&dist, w, h, 1)?)?;
    if contrast(&dist, &far) < MIN_CONTRAST {
        return Ok(None);
    }
    let near: Vec<u8> = far.iter().map(|&f| 255 - f).collect();
    let (labels, areas) = regions(&near, w, h)?;
    // The region covering most of the seed box (text there belongs to no region).
    let mut votes = vec![0usize; areas.len()];
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            votes[labels[y * w + x] as usize] += 1;
        }
    }
    Ok((1..areas.len())
        .max_by_key(|&l| votes[l])
        .filter(|&l| votes[l] > 0)
        .map(|l| select(&labels, l)))
}

fn median(hist: &[u32; 256]) -> u8 {
    let half = hist.iter().sum::<u32>() / 2;
    let mut seen = 0;
    for (v, &c) in hist.iter().enumerate() {
        seen += c;
        if seen > half {
            return v as u8;
        }
    }
    255
}

/// Difference between the mean level of the pixels inside `light` (non-zero) and outside.
fn contrast(g: &[u8], light: &[u8]) -> u32 {
    let (mut sum, mut count) = ([0u64; 2], [0u64; 2]);
    for (&v, &l) in g.iter().zip(light) {
        let i = (l != 0) as usize;
        sum[i] += v as u64;
        count[i] += 1;
    }
    if count[0] == 0 || count[1] == 0 {
        return 0;
    }
    (sum[1] / count[1]).saturating_sub(sum[0] / count[0]) as u32
}

/// Labels the 4-connected regions of `mask` (non-zero pixels): label per pixel (0 outside the
/// mask) and the area of each label (index 0 is the background).
fn regions(mask: &[u8], w: usize, h: usize) -> Result<(Vec<i32>, Vec<usize>)> {
    let cc = connected_components_with_stats(&mat(mask, w, h, 1)?, 4)?;
    let areas = cc.stats.iter().map(|s| s.area as usize).collect();
    Ok((cc.labels.to_vec()?, areas))
}

/// Mask of the pixels labelled `label`.
fn select(labels: &[i32], label: usize) -> Vec<u8> {
    labels
        .iter()
        .map(|&l| if l as usize == label { 255 } else { 0 })
        .collect()
}

/// A quad fitted to a region's outer contour.
struct Fit {
    corners: [P; 4],
    /// The contour points that are not on the frame.
    points: Vec<P>,
}

fn fit_quad(mask: &[u8], w: usize, h: usize) -> Result<Option<Fit>> {
    let (contours, _) = find_contours(
        &mat(mask, w, h, 1)?,
        RetrievalMode::External,
        ContourApproximation::None,
    )?;
    let Some(contour) = contours
        .into_iter()
        .max_by(|a, b| hull_area(a).total_cmp(&hull_area(b)))
    else {
        return Ok(None);
    };
    let Some(mut corners) = largest_quad(&contour)? else {
        return Ok(None);
    };
    let pts: Vec<(Point, bool)> = contour
        .iter()
        .map(|&p| {
            let frame =
                p.x < FRAME || p.y < FRAME || p.x >= w as i32 - FRAME || p.y >= h as i32 - FRAME;
            (p, frame)
        })
        .collect();
    let size = w.max(h) as f64;
    // Fit, then refit on the points that lie ever closer to the fitted sides.
    for band in [0.05, 0.02, 0.01] {
        let side_of = |p: Point| {
            let (i, d) = nearest_side(&corners, (p.x as f64, p.y as f64));
            (d < band * size).then_some(i)
        };
        let mut lines = [((0.0, 0.0), (0.0, 0.0)); 4];
        for (i, line) in lines.iter_mut().enumerate() {
            let on_side = |include_frame: bool| -> Vec<Point> {
                pts.iter()
                    .filter(|(p, f)| (include_frame || !f) && side_of(*p) == Some(i))
                    .map(|(p, _)| *p)
                    .collect()
            };
            // A side that runs along the frame has no other points; fit it to the frame then.
            let mut sel = on_side(false);
            if sel.len() < 10 {
                sel = on_side(true);
            }
            *line = if sel.len() >= 2 {
                let (vx, vy, x0, y0) = fit_line(&sel, FitDistance::Huber)?;
                ((x0, y0), (vx, vy))
            } else {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                (a, (b.0 - a.0, b.1 - a.1))
            };
        }
        for i in 0..4 {
            let Some(p) = intersect(lines[(i + 3) % 4], lines[i]) else {
                return Ok(None);
            };
            corners[i] = p;
        }
    }
    let points = pts
        .into_iter()
        .filter(|(_, f)| !f)
        .map(|(p, _)| (p.x as f64, p.y as f64))
        .collect();
    Ok(Some(Fit { corners, points }))
}

/// `fit` with its corners refined (see `refine`), or `None` if that fails.
fn refined(fit: &Fit) -> Option<Fit> {
    let mut f = Fit {
        corners: fit.corners,
        points: fit.points.clone(),
    };
    for _ in 0..3 {
        if !refine(&mut f) {
            return None;
        }
    }
    Some(f)
}

/// Moves the corners so that each side's ends sit on its edge even when the edge is curved.
///
/// The straight lines above go through the middle of a curved edge, which puts the corners
/// off its ends. Here each side is fitted with a line and a bend together, `offset(t) =
/// c0 + c1 t + t (1 - t) (a + b t)` from the current side; the line part says where the ends
/// are. Sides with too few points (along the frame) stay put. Returns false when neighbouring
/// sides end up parallel.
fn refine(fit: &mut Fit) -> bool {
    let c = fit.corners;
    let mut lines = [((0.0, 0.0), (0.0, 0.0)); 4];
    for (i, line) in lines.iter_mut().enumerate() {
        let (a, b) = (c[i], c[(i + 1) % 4]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        *line = (a, (dx, dy));
        if len < 1.0 {
            continue;
        }
        let (u, normal) = ((dx / len, dy / len), (-dy / len, dx / len));
        let along: Vec<P> = fit
            .points
            .iter()
            .filter(|&&p| nearest_side(&c, p).0 == i)
            .map(|&p| {
                let (px, py) = (p.0 - a.0, p.1 - a.1);
                (
                    (px * u.0 + py * u.1) / len,
                    (px * normal.0 + py * normal.1) / len,
                )
            })
            .filter(|(t, _)| (0.0..=1.0).contains(t))
            .collect();
        let mut model = [0.0; 4];
        let eval = |m: &[f64; 4], t: f64| m[0] + m[1] * t + offset((m[2], m[3]), t);
        let mut ok = true;
        for band in [0.1, 0.02] {
            let near: Vec<P> = along
                .iter()
                .copied()
                .filter(|&(t, y)| (y - eval(&model, t)).abs() < band)
                .collect();
            match fit_line_and_bend(&near) {
                Some(m) => model = m,
                None => {
                    ok = false;
                    break;
                }
            }
        }
        if ok {
            let start = (
                a.0 + normal.0 * model[0] * len,
                a.1 + normal.1 * model[0] * len,
            );
            let end_off = (model[0] + model[1]) * len;
            let end = (b.0 + normal.0 * end_off, b.1 + normal.1 * end_off);
            *line = (start, (end.0 - start.0, end.1 - start.1));
        }
    }
    for i in 0..4 {
        match intersect(lines[(i + 3) % 4], lines[i]) {
            Some(p) => fit.corners[i] = p,
            None => return false,
        }
    }
    true
}

/// Least-squares `[c0, c1, a, b]` of `y = c0 + c1 t + t (1 - t) (a + b t)` through `(t, y)`
/// points, unless they are too few or cover too little of the side.
fn fit_line_and_bend(points: &[P]) -> Option<[f64; 4]> {
    let (t_min, t_max) = points
        .iter()
        .fold((1.0f64, 0.0f64), |(lo, hi), &(t, _)| (lo.min(t), hi.max(t)));
    if points.len() < 20 || t_max - t_min < 0.5 {
        return None;
    }
    // Normal equations, solved by Gaussian elimination with partial pivoting.
    let mut m = [[0.0f64; 5]; 4];
    for &(t, y) in points {
        let f = [1.0, t, t * (1.0 - t), t * t * (1.0 - t)];
        for r in 0..4 {
            for k in 0..4 {
                m[r][k] += f[r] * f[k];
            }
            m[r][4] += f[r] * y;
        }
    }
    for col in 0..4 {
        let pivot = (col..4).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(col, pivot);
        let pivot_row = m[col];
        for (r, row) in m.iter_mut().enumerate() {
            if r != col {
                let f = row[col] / pivot_row[col];
                for (v, p) in row[col..].iter_mut().zip(&pivot_row[col..]) {
                    *v -= f * p;
                }
            }
        }
    }
    Some([0, 1, 2, 3].map(|r| m[r][4] / m[r][r]))
}

fn hull_area(contour: &[Point]) -> f64 {
    contour_area(&convex_hull(contour, false), false)
}

/// The four vertices of the contour's convex hull that span the largest quad, `[tl, tr, br, bl]`.
fn largest_quad(contour: &[Point]) -> Result<Option<[P; 4]>> {
    let hull = convex_hull(contour, false);
    let mut eps = 0.005 * arc_length(&hull, true);
    let mut poly = approx_poly_dp(&hull, eps, true)?;
    // Keep the search below ~30k quads.
    while poly.len() > 30 {
        eps *= 1.5;
        poly = approx_poly_dp(&hull, eps, true)?;
    }
    if poly.len() < 4 {
        return Ok(None);
    }
    let p: Vec<P> = poly.iter().map(|p| (p.x as f64, p.y as f64)).collect();
    let n = p.len();
    let mut best = (0.0, [0usize; 4]);
    for a in 0..n {
        for b in a + 1..n {
            for c in b + 1..n {
                for d in c + 1..n {
                    let area = shoelace(&[p[a], p[b], p[c], p[d]]);
                    if area > best.0 {
                        best = (area, [a, b, c, d]);
                    }
                }
            }
        }
    }
    Ok(Some(order(best.1.map(|i| p[i]))))
}

/// Area of a quad whose corners are in order around it.
fn shoelace(q: &[P; 4]) -> f64 {
    let mut s = 0.0;
    for i in 0..4 {
        let (a, b) = (q[i], q[(i + 1) % 4]);
        s += a.0 * b.1 - b.0 * a.1;
    }
    s.abs() / 2.0
}

/// Orders four points `[tl, tr, br, bl]`: by angle around their centre (clockwise on screen),
/// starting from the one with the smallest `x + y`.
fn order(mut q: [P; 4]) -> [P; 4] {
    let cx = q.iter().map(|p| p.0).sum::<f64>() / 4.0;
    let cy = q.iter().map(|p| p.1).sum::<f64>() / 4.0;
    q.sort_by(|a, b| {
        (a.1 - cy)
            .atan2(a.0 - cx)
            .total_cmp(&(b.1 - cy).atan2(b.0 - cx))
    });
    let first = (0..4)
        .min_by(|&i, &j| (q[i].0 + q[i].1).total_cmp(&(q[j].0 + q[j].1)))
        .unwrap_or(0);
    q.rotate_left(first);
    q
}

/// The side of the quad nearest to `p`, and the distance to it.
fn nearest_side(q: &[P; 4], p: P) -> (usize, f64) {
    (0..4)
        .map(|i| (i, seg_dist(p, q[i], q[(i + 1) % 4])))
        .fold((0, f64::MAX), |best, c| if c.1 < best.1 { c } else { best })
}

/// Distance from `p` to the segment `a`-`b`.
fn seg_dist(p: P, a: P, b: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = (dx * dx + dy * dy).max(1e-9);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// Where the lines `(point, direction)` meet, unless they are (nearly) parallel.
fn intersect((p1, d1): (P, P), (p2, d2): (P, P)) -> Option<P> {
    let det = d2.0 * d1.1 - d1.0 * d2.1;
    if det.abs() < 1e-6 * d1.0.hypot(d1.1) * d2.0.hypot(d2.1) {
        return None;
    }
    let (rx, ry) = (p2.0 - p1.0, p2.1 - p1.1);
    let s = (d2.0 * ry - rx * d2.1) / det;
    Some((p1.0 + s * d1.0, p1.1 + s * d1.1))
}

/// Offset of a bent side at fraction `t` along it, as a fraction of its length (see `Page`).
fn offset((ca, cb): P, t: f64) -> f64 {
    t * (1.0 - t) * (ca + cb * t)
}

/// Fraction of the side `a`-`b`, bent by `bend`, that lies on an edge. Parts outside the image
/// are skipped; a side that is mostly outside or along the frame counts as half supported.
fn support(near_edge: &[u8], w: usize, h: usize, (a, b): (P, P), bend: P) -> f64 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx.hypot(dy).max(2.0) as usize;
    let (mut inside, mut hits) = (0, 0);
    for k in 0..n {
        let t = k as f64 / (n - 1) as f64;
        // (-dy, dx) is the side's inward normal, as long as the side.
        let off = offset(bend, t);
        let x = (a.0 + dx * t - dy * off).round() as i32;
        let y = (a.1 + dy * t + dx * off).round() as i32;
        if x >= FRAME && y >= FRAME && x < w as i32 - FRAME && y < h as i32 - FRAME {
            inside += 1;
            hits += (near_edge[y as usize * w + x as usize] != 0) as usize;
        }
    }
    if inside * 10 <= n * 3 {
        0.5
    } else {
        hits as f64 / inside as f64
    }
}

/// Bend of side `i`: least-squares fit of `offset(t) = t (1 - t) (a + b t)` to the contour
/// points along it (see `Page`). A first fit takes every point within a tenth of the side's
/// length, the second only those near the first curve, which drops strays such as lines
/// inside the page. Zero when there are too few points or the bend is tiny.
fn bend(fit: &Fit, i: usize) -> P {
    let (a, b) = (fit.corners[i], fit.corners[(i + 1) % 4]);
    let len = (b.0 - a.0).hypot(b.1 - a.1);
    if len < 1.0 {
        return (0.0, 0.0);
    }
    let u = ((b.0 - a.0) / len, (b.1 - a.1) / len);
    let normal = (-u.1, u.0); // towards the inside of a clockwise quad
                              // (t, offset / len) of the points along this side.
    let along: Vec<P> = fit
        .points
        .iter()
        .filter(|&&p| nearest_side(&fit.corners, p).0 == i)
        .map(|&p| {
            let (dx, dy) = (p.0 - a.0, p.1 - a.1);
            (
                (dx * u.0 + dy * u.1) / len,
                (dx * normal.0 + dy * normal.1) / len,
            )
        })
        .filter(|(t, _)| (0.02..=0.98).contains(t))
        .collect();
    let mut curve = (0.0, 0.0);
    for band in [0.1, 0.02] {
        let near: Vec<P> = along
            .iter()
            .copied()
            .filter(|&(t, y)| (y - offset(curve, t)).abs() < band)
            .collect();
        let Some(c) = fit_bend(&near) else {
            return (0.0, 0.0);
        };
        curve = c;
    }
    if peak(curve) < MIN_BEND {
        (0.0, 0.0)
    } else {
        curve
    }
}

/// Largest offset of a bent side, as a fraction of its length.
fn peak(bend: P) -> f64 {
    (0..=20)
        .map(|k| offset(bend, k as f64 / 20.0).abs())
        .fold(0.0, f64::max)
}

/// Least-squares `(a, b)` of `y = t (1 - t) (a + b t)` through `(t, y)` points, unless they
/// are too few or cover too little of the side.
fn fit_bend(points: &[P]) -> Option<P> {
    let (mut s11, mut s12, mut s22, mut r1, mut r2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    let (mut t_min, mut t_max) = (1.0f64, 0.0f64);
    for &(t, y) in points {
        let (f1, f2) = (t * (1.0 - t), t * t * (1.0 - t));
        s11 += f1 * f1;
        s12 += f1 * f2;
        s22 += f2 * f2;
        r1 += f1 * y;
        r2 += f2 * y;
        t_min = t_min.min(t);
        t_max = t_max.max(t);
    }
    let det = s11 * s22 - s12 * s12;
    if points.len() < 20 || t_max - t_min < 0.5 || det.abs() < 1e-12 {
        return None;
    }
    Some(((r1 * s22 - r2 * s12) / det, (s11 * r2 - s12 * r1) / det))
}
