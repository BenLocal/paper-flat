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
