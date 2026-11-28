//! Filters for the flattened page.
//!
//! "Enhance" and "black and white" divide each pixel by an estimate of the paper's brightness
//! at that spot, which removes shadows and uneven lighting. The estimate is computed on a
//! small copy of the image: shrink by pixel-area averaging, dilate (the brightest neighbour
//! wins, which drops dark text), box blur, then scale back up.
//!
//! "Enhance" estimates the paper per colour channel, so the paper's own colour is divided out
//! too and it turns white. On strongly coloured paper the weak channels carry too little
//! signal to recover ink colour from (green card has almost no red), so the page comes out
//! in grey levels there; on white or slightly tinted paper ink keeps its colour.

use crate::image::{box_blur, bytes, gray, gray_to_rgba, mat, resize};
use cv_core::{BorderType, Mat, MatLike, Point, Result, Size};
use cv_imgproc::{dilate, get_structuring_element, MorphShape};

pub const GRAY: u8 = 1;
pub const DOCUMENT: u8 = 2;
pub const BLACK_WHITE: u8 = 3;

/// Small side of the background estimate's working image, in pixels.
const BACKGROUND_SIDE: usize = 256;

/// Paper whose (max - min) / max over its mean RGB exceeds this is treated as coloured.
const COLOURED_PAPER: f32 = 0.35;

pub fn enhance(rgba: &[u8], w: usize, h: usize, mode: u8) -> Result<Vec<u8>> {
    match mode {
        GRAY => Ok(gray_to_rgba(&bytes(&gray(&mat(rgba, w, h, 4)?)?)?)),
        DOCUMENT => document(rgba, w, h),
        BLACK_WHITE => black_white(rgba, w, h),
        // 0 (original) and unknown modes.
        _ => Ok(rgba.to_vec()),
    }
}

/// Paper brightness at every pixel, per channel, at full resolution.
fn background(img: &Mat) -> Result<Vec<u8>> {
    let (w, h) = (img.cols() as usize, img.rows() as usize);
    let k = (w.max(h) / BACKGROUND_SIDE).max(1);
    let (sw, sh) = (w.div_ceil(k), h.div_ceil(k));
    let small = resize(img, sw, sh)?;
    let kernel = get_structuring_element(MorphShape::Rect, Size::new(5, 5), Point::new(-1, -1))?;
    let small = dilate(
        &small,
        &kernel,
        Point::new(-1, -1),
        1,
        BorderType::Replicate,
    )?;
    let small = box_blur(&small, (sw.max(sh) / 24).max(2))?;
    bytes(&resize(&small, w, h)?)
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

/// Whether the paper colour `bg` (RGBA, one estimate per channel) is far from grey.
fn coloured(bg: &[u8]) -> bool {
    let px = bg.as_chunks::<4>().0;
    let mean = [0, 1, 2]
        .map(|c| px.iter().map(|p| p[c] as u64).sum::<u64>() as f32 / px.len().max(1) as f32);
    let (lo, hi) = (
        mean.iter().copied().fold(f32::MAX, f32::min),
        mean.iter().copied().fold(0.0, f32::max),
    );
    hi > 0.0 && (hi - lo) / hi > COLOURED_PAPER
}

fn document(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    let bg = background(&mat(rgba, w, h, 4)?)?;
    let px = rgba.as_chunks::<4>().0;
    let bgp = bg.as_chunks::<4>().0;
    let mut out = Vec::with_capacity(rgba.len());
    if coloured(&bg) {
        // Grey levels of the page divided by the grey level of the paper. Ink on coloured
        // paper is closer to the paper in grey level than on white, so the stretch is steeper.
        for (i, p) in px.iter().enumerate() {
            let luma =
                |r: u8, g: u8, b: u8| ((77 * r as u32 + 150 * g as u32 + 29 * b as u32) >> 8) as u8;
            let v = stretch(
                normalize(
                    luma(p[0], p[1], p[2]),
                    luma(bgp[i][0], bgp[i][1], bgp[i][2]),
                ),
                110,
                225,
            );
            out.extend_from_slice(&[v, v, v, 255]);
        }
    } else {
        for (i, p) in px.iter().enumerate() {
            for c in 0..3 {
                out.push(stretch(normalize(p[c], bgp[i][c]), 50, 235));
            }
            out.push(255);
        }
    }
    Ok(out)
}

fn black_white(rgba: &[u8], w: usize, h: usize) -> Result<Vec<u8>> {
    let g = gray(&mat(rgba, w, h, 4)?)?;
    let bg = background(&g)?;
    let g = bytes(&g)?;
    // Short ramp instead of a hard threshold keeps stroke edges smooth.
    let bw: Vec<u8> = g
        .iter()
        .zip(&bg)
        .map(|(&v, &b)| stretch(normalize(v, b), 170, 215))
        .collect();
    Ok(gray_to_rgba(&bw))
}
