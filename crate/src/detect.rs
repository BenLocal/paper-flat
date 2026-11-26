//! Finds the page in a photo.
//!
//! The page is assumed to be lighter than what it lies on: blur, split the image with Otsu's
//! threshold, keep the largest light connected region, and take its four extreme points as
//! the corners. This handles the common case (a sheet on a desk); the user can drag the
//! corners in the UI when it gets them wrong.

use crate::image::{box_blur, gray, otsu};
use alloc::{vec, vec::Vec};

/// Corners are pulled this fraction of the way towards the centre. Found on a downscaled
/// copy, they are a few pixels off; erring inwards trims a sliver of page instead of leaving
/// a strip of desk along the edge.
const INSET: f32 = 0.01;

/// Light and dark sides must differ at least this much in mean gray level.
const MIN_CONTRAST: u32 = 24;

/// Regions smaller than this fraction of the image are not treated as a page.
const MIN_AREA_FRACTION: usize = 20; // 1/20 = 5%

pub fn detect(rgba: &[u8], w: usize, h: usize) -> Option<[f32; 8]> {
    let blurred = box_blur(&gray(rgba), w, h, 2);
    let t = otsu(&blurred);
    let light: Vec<bool> = blurred.iter().map(|&v| v > t).collect();
    if contrast(&blurred, &light) < MIN_CONTRAST {
        return None;
    }
    let (label, area) = largest_region(&light, w, h)?;
    if area * MIN_AREA_FRACTION < w * h {
        return None;
    }

    // Corners are the region's extreme points along the two diagonals.
    let (mut tl, mut tr, mut br, mut bl) = ((0, 0), (0, 0), (0, 0), (0, 0));
    let (mut min_sum, mut max_sum) = (i64::MAX, i64::MIN);
    let (mut min_diff, mut max_diff) = (i64::MAX, i64::MIN);
    for y in 0..h {
        for x in 0..w {
            if label[y * w + x] {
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
    let pts = [tl, tr, br, bl].map(|(x, y)| (x as f32, y as f32));
    let cx = pts.iter().map(|p| p.0).sum::<f32>() / 4.0;
    let cy = pts.iter().map(|p| p.1).sum::<f32>() / 4.0;
    let mut quad = [0.0f32; 8];
    for (i, (x, y)) in pts.into_iter().enumerate() {
        quad[2 * i] = x + (cx - x) * INSET;
        quad[2 * i + 1] = y + (cy - y) * INSET;
    }
    Some(quad)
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

/// Largest 4-connected region of `mask`, returned as a membership mask plus its area.
fn largest_region(mask: &[bool], w: usize, h: usize) -> Option<(Vec<bool>, usize)> {
    let mut labels = vec![0u32; w * h];
    let mut stack = Vec::new();
    let (mut best_label, mut best_area, mut next) = (0u32, 0usize, 1u32);
    for start in 0..w * h {
        if !mask[start] || labels[start] != 0 {
            continue;
        }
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
        if area > best_area {
            best_area = area;
            best_label = next;
        }
        next += 1;
    }
    if best_area == 0 {
        return None;
    }
    Some((labels.iter().map(|&l| l == best_label).collect(), best_area))
}
