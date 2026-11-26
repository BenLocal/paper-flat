//! Finds the page in a photo.
//!
//! Two segmentations propose a region each, and the more quadrilateral one wins:
//!
//! - light: blur, split the gray image with Otsu's threshold and keep the largest light
//!   region. Fits white paper on a darker desk.
//! - colour: take the median colour at the centre of the photo as the paper's, split by
//!   colour distance to it with Otsu's threshold and keep the region at the centre. Fits
//!   paper that is darker than or differently coloured from what it lies on, such as green
//!   card on a pale table.
//!
//! A region's corners are its extreme points along the two diagonals. It scores by how much of
//! that quad it fills: a page fills nearly all of it, a desk around a page does not. The user
//! can drag the corners in the UI when this gets them wrong.

use crate::image::{box_blur, gray, otsu};
use alloc::{vec, vec::Vec};

/// Corners are pulled this fraction of the way towards the centre. Found on a downscaled
/// copy, they are a few pixels off; erring inwards trims a sliver of page instead of leaving
/// a strip of desk along the edge.
const INSET: f32 = 0.01;

/// The two sides of a split must differ at least this much in mean level.
const MIN_CONTRAST: u32 = 24;

/// Regions smaller than this fraction of the image are not treated as a page.
const MIN_AREA_FRACTION: usize = 20; // 1/20 = 5%

/// A region must fill at least this fraction of the quad through its corners.
const MIN_FILL: f32 = 0.6;

/// Fraction of each side of the image, around the centre, that seeds the paper colour.
const SEED_FRACTION: usize = 5; // 1/5

type Point = (f32, f32);

pub fn detect(rgba: &[u8], w: usize, h: usize) -> Option<[f32; 8]> {
    let candidates = [light_region(rgba, w, h), colour_region(rgba, w, h)];
    let (_, pts) = candidates
        .into_iter()
        .flatten()
        .filter(|(mask, area)| area * MIN_AREA_FRACTION >= w * h && !mask.is_empty())
        .filter_map(|(mask, area)| {
            let pts = corners(&mask, w, h);
            let fill = area as f32 / convex_area(&pts)?;
            (fill >= MIN_FILL).then_some((fill, pts))
        })
        .fold(None, |best: Option<(f32, [Point; 4])>, c| match best {
            Some(b) if b.0 >= c.0 => Some(b),
            _ => Some(c),
        })?;

    let cx = pts.iter().map(|p| p.0).sum::<f32>() / 4.0;
    let cy = pts.iter().map(|p| p.1).sum::<f32>() / 4.0;
    let mut quad = [0.0f32; 8];
    for (i, (x, y)) in pts.into_iter().enumerate() {
        quad[2 * i] = x + (cx - x) * INSET;
        quad[2 * i + 1] = y + (cy - y) * INSET;
    }
    Some(quad)
}

/// Largest region lighter than Otsu's threshold of the gray image.
fn light_region(rgba: &[u8], w: usize, h: usize) -> Option<(Vec<bool>, usize)> {
    let blurred = box_blur(&gray(rgba), w, h, 2);
    let t = otsu(&blurred);
    let light: Vec<bool> = blurred.iter().map(|&v| v > t).collect();
    if contrast(&blurred, &light) < MIN_CONTRAST {
        return None;
    }
    let (labels, areas) = regions(&light, w, h);
    let best = (1..areas.len()).max_by_key(|&l| areas[l])?;
    Some((
        labels.iter().map(|&l| l as usize == best).collect(),
        areas[best],
    ))
}

/// Region at the centre whose colour is close to the median colour there.
fn colour_region(rgba: &[u8], w: usize, h: usize) -> Option<(Vec<bool>, usize)> {
    let blurred: [Vec<u8>; 3] = [0, 1, 2].map(|c| {
        let ch: Vec<u8> = rgba.as_chunks::<4>().0.iter().map(|p| p[c]).collect();
        box_blur(&ch, w, h, 2)
    });
    let (sx0, sx1) = (
        w / 2 - w / SEED_FRACTION / 2,
        w / 2 + w / SEED_FRACTION / 2 + 1,
    );
    let (sy0, sy1) = (
        h / 2 - h / SEED_FRACTION / 2,
        h / 2 + h / SEED_FRACTION / 2 + 1,
    );
    let seed = blurred.each_ref().map(|ch| {
        let mut hist = [0u32; 256];
        for y in sy0..sy1 {
            for x in sx0..sx1 {
                hist[ch[y * w + x] as usize] += 1;
            }
        }
        median(&hist)
    });
    // Distance from the paper colour; the far side of the split is "not paper".
    let dist: Vec<u8> = (0..w * h)
        .map(|i| {
            let d: u32 = (0..3)
                .map(|c| (blurred[c][i] as i32 - seed[c] as i32).unsigned_abs())
                .sum();
            d.min(255) as u8
        })
        .collect();
    let t = otsu(&dist);
    let far: Vec<bool> = dist.iter().map(|&d| d > t).collect();
    if contrast(&dist, &far) < MIN_CONTRAST {
        return None;
    }
    let near: Vec<bool> = far.iter().map(|&f| !f).collect();
    let (labels, areas) = regions(&near, w, h);
    // The region covering most of the seed box (text there belongs to no region).
    let mut votes = vec![0usize; areas.len()];
    for y in sy0..sy1 {
        for x in sx0..sx1 {
            votes[labels[y * w + x] as usize] += 1;
        }
    }
    let best = (1..areas.len())
        .max_by_key(|&l| votes[l])
        .filter(|&l| votes[l] > 0)?;
    Some((
        labels.iter().map(|&l| l as usize == best).collect(),
        areas[best],
    ))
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

/// The region's extreme points along the two diagonals: `[tl, tr, br, bl]`.
fn corners(mask: &[bool], w: usize, h: usize) -> [Point; 4] {
    let (mut tl, mut tr, mut br, mut bl) = ((0, 0), (0, 0), (0, 0), (0, 0));
    let (mut min_sum, mut max_sum) = (i64::MAX, i64::MIN);
    let (mut min_diff, mut max_diff) = (i64::MAX, i64::MIN);
    for y in 0..h {
        for x in 0..w {
            if mask[y * w + x] {
                let (xi, yi) = (x as i64, y as i64);
                if xi + yi < min_sum {
                    min_sum = xi + yi;
                    tl = (x, y);
                }
                if xi + yi > max_sum {
                    max_sum = xi + yi;
                    br = (x, y);
                }
                if xi - yi > max_diff {
                    max_diff = xi - yi;
                    tr = (x, y);
                }
                if xi - yi < min_diff {
                    min_diff = xi - yi;
                    bl = (x, y);
                }
            }
        }
    }
    [tl, tr, br, bl].map(|(x, y)| (x as f32, y as f32))
}

/// Area of the quad `[tl, tr, br, bl]`, or `None` unless it is convex and clockwise on screen
/// (so not twisted or folded in on itself).
fn convex_area(p: &[Point; 4]) -> Option<f32> {
    let mut area = 0.0;
    for i in 0..4 {
        let (a, b, c) = (p[i], p[(i + 1) % 4], p[(i + 2) % 4]);
        let turn = (b.0 - a.0) * (c.1 - b.1) - (b.1 - a.1) * (c.0 - b.0);
        if turn <= 0.0 {
            return None;
        }
        area += a.0 * b.1 - b.0 * a.1;
    }
    Some(area / 2.0)
}

/// Difference between the mean gray level of the light and the dark pixels.
fn contrast(g: &[u8], light: &[bool]) -> u32 {
    let (mut sum, mut count) = ([0u64; 2], [0u64; 2]);
    for (&v, &l) in g.iter().zip(light) {
        sum[l as usize] += v as u64;
        count[l as usize] += 1;
    }
    if count[0] == 0 || count[1] == 0 {
        return 0;
    }
    (sum[1] / count[1]).saturating_sub(sum[0] / count[0]) as u32
}

/// Labels the 4-connected regions of `mask`: label per pixel (0 outside the mask) and the
/// area of each label (index 0 unused).
fn regions(mask: &[bool], w: usize, h: usize) -> (Vec<u32>, Vec<usize>) {
    let mut labels = vec![0u32; w * h];
    let mut areas = vec![0usize];
    let mut stack = Vec::new();
    for start in 0..w * h {
        if !mask[start] || labels[start] != 0 {
            continue;
        }
        let next = areas.len() as u32;
        labels[start] = next;
        stack.push(start);
        let mut area = 0;
        while let Some(i) = stack.pop() {
            area += 1;
            let (x, y) = (i % w, i / w);
            let mut visit = |j: usize| {
                if mask[j] && labels[j] == 0 {
                    labels[j] = next;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        areas.push(area);
    }
    (labels, areas)
}
