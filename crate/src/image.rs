//! Conversions between raw pixel buffers and OpenCV `Mat`s, and the OpenCV calls the other
//! modules share.

use cv_core::{BorderType, Mat, Result, Size};
use cv_imgproc::{
    cvt_color, threshold, ColorConversion, Interpolation, ThresholdMethod, ThresholdType,
};

/// Wraps `w * h` pixels of `channels` bytes each.
pub fn mat(data: &[u8], w: usize, h: usize, channels: i32) -> Result<Mat> {
    Mat::from_vec(h as i32, w as i32, channels, data)
}

pub fn bytes(m: &Mat) -> Result<Vec<u8>> {
    m.to_vec()
}

/// Luma of each RGBA pixel (`COLOR_RGBA2GRAY`).
pub fn gray(rgba: &Mat) -> Result<Mat> {
    cvt_color(rgba, ColorConversion::Rgba2Gray)
}

/// Expands a single-channel image back to opaque RGBA.
pub fn gray_to_rgba(g: &[u8]) -> Vec<u8> {
    g.iter().flat_map(|&v| [v, v, v, 255]).collect()
}

/// Bilinear resize to `w` x `h`. (`INTER_AREA` would shrink more smoothly but is over ten
/// times slower in opencv-no-c.)
pub fn resize(m: &Mat, w: usize, h: usize) -> Result<Mat> {
    cv_imgproc::resize(
        m,
        Size::new(w as i32, h as i32),
        0.0,
        0.0,
        Interpolation::Linear,
    )
}

/// Box blur with radius `r` (a `2r + 1` square kernel).
pub fn box_blur(m: &Mat, r: usize) -> Result<Mat> {
    let k = 2 * r as i32 + 1;
    cv_imgproc::blur(m, Size::new(k, k), BorderType::Replicate)
}

/// Splits a single-channel image with Otsu's threshold: 255 above it, 0 at or below.
pub fn otsu(g: &Mat) -> Result<Vec<u8>> {
    bytes(&threshold(g, 0.0, 255.0, ThresholdType::Binary, ThresholdMethod::Otsu)?.dst)
}

/// One pass of a separable filter over rows (`step` 1) or columns (`step` w): `f` combines the
/// five neighbours `[-2, -1, 0, 1, 2]`, clamped at the image edge (replicated border).
fn pass5<T: Copy, U>(
    src: &[T],
    w: usize,
    h: usize,
    along_x: bool,
    f: impl Fn([T; 5]) -> U,
) -> Vec<U> {
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let at = |d: isize| {
                if along_x {
                    src[y * w + (x as isize + d).clamp(0, w as isize - 1) as usize]
                } else {
                    src[(y as isize + d).clamp(0, h as isize - 1) as usize * w + x]
                }
            };
            out.push(f([at(-2), at(-1), at(0), at(1), at(2)]));
        }
    }
    out
}

/// Morphological closing with a 5 x 5 square, replicated border: the same as OpenCV's
/// `morphologyEx(MORPH_CLOSE)`, which in opencv-no-c is several times slower than this.
pub fn close5(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let max = |v: [u8; 5]| v.into_iter().max().unwrap();
    let min = |v: [u8; 5]| v.into_iter().min().unwrap();
    let dilated = pass5(&pass5(g, w, h, true, max), w, h, false, max);
    pass5(&pass5(&dilated, w, h, true, min), w, h, false, min)
}

/// 5 x 5 Gaussian blur, replicated border, bit for bit what OpenCV's 8-bit `GaussianBlur` with
/// ksize 5 and sigma 0 gives (weights 1 4 6 4 1, one rounding at the end), only faster.
pub fn gaussian5(g: &[u8], w: usize, h: usize) -> Vec<u8> {
    let taps = |v: [u32; 5]| v[0] + 4 * v[1] + 6 * v[2] + 4 * v[3] + v[4];
    let wide: Vec<u32> = g.iter().map(|&v| v as u32).collect();
    let rows = pass5(&wide, w, h, true, taps);
    pass5(&rows, w, h, false, |v| ((taps(v) + 128) >> 8) as u8)
}
