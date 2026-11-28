//! paper-flat：文档扫描的图像处理部分，全部在 wasm 里完成。
//!
//! - `resize`：缩放 RGBA 图像（找边前缩小、编辑界面显示）
//! - `detect_page`：找出照片里文档的四个角，以及每条边的弯曲程度
//! - `warp`：按四个角做透视变换、按弯曲的边做校正，把文档拉平
//! - `straighten`：按文字行把拉平后页面里的波浪、折痕拉直
//! - `flatten`：`warp` 加 `straighten`，一次挪完像素
//! - `enhance`：原图 / 灰度 / 增强 / 黑白
//!
//! The image operations come from opencv-no-c, a pure-Rust port of OpenCV's core and imgproc.
//!
//! WXWebAssembly on iOS only accepts WebAssembly MVP modules; build.sh builds with MVP
//! features and wx-wasm-bindgen lowers what the prebuilt std still uses.

mod detect;
mod enhance;
mod geometry;
mod image;
mod straighten;

use wasm_bindgen::prelude::*;

/// Whether `rgba` holds exactly `w * h` RGBA pixels and the image is not empty.
fn valid(rgba: &[u8], w: u32, h: u32) -> bool {
    w > 0 && h > 0 && (w as usize) * (h as usize) * 4 == rgba.len()
}

/// Resizes an RGBA image with bilinear sampling. Returns an empty array on bad input.
#[wasm_bindgen]
pub fn resize(rgba: &[u8], w: u32, h: u32, out_w: u32, out_h: u32) -> Vec<u8> {
    if !valid(rgba, w, h) || out_w == 0 || out_h == 0 {
        return Vec::new();
    }
    image::mat(rgba, w as usize, h as usize, 4)
        .and_then(|m| image::resize(&m, out_w as usize, out_h as usize))
        .and_then(|m| image::bytes(&m))
        .unwrap_or_default()
}

/// Finds the document in an RGBA photo. Returns 16 numbers: the corners
/// `[tl.x, tl.y, tr.x, tr.y, br.x, br.y, bl.x, bl.y]`, then the bend `a, b` of each side
/// (top, right, bottom, left; zero for straight sides), to pass to `warp`. Corners may lie
/// outside the image when the page runs out of the frame. Returns an empty array when no
/// page is found.
#[wasm_bindgen]
pub fn detect_page(rgba: &[u8], w: u32, h: u32) -> Vec<f32> {
    if !valid(rgba, w, h) {
        return Vec::new();
    }
    match detect::detect(rgba, w as usize, h as usize) {
        Ok(Some(page)) => page
            .corners
            .iter()
            .chain(&page.bends)
            .flat_map(|&(a, b)| [a as f32, b as f32])
            .collect(),
        _ => Vec::new(),
    }
}

type Corners = [(f64, f64); 4];

/// Checks `warp`'s arguments and turns the corners and bends into pairs.
fn page(
    rgba: &[u8],
    w: u32,
    h: u32,
    quad: &[f32],
    bends: &[f32],
    out_w: u32,
    out_h: u32,
) -> Option<(Corners, Corners)> {
    if !valid(rgba, w, h)
        || quad.len() != 8
        || !(bends.is_empty() || bends.len() == 8)
        || out_w == 0
        || out_h == 0
    {
        return None;
    }
    let pairs = |v: &[f32]| [0, 1, 2, 3].map(|i| (v[2 * i] as f64, v[2 * i + 1] as f64));
    let bends = if bends.is_empty() {
        [(0.0, 0.0); 4]
    } else {
        pairs(bends)
    };
    Some((pairs(quad), bends))
}

/// Maps the page with corners `quad` `[tl, tr, br, bl]` (8 numbers, source pixels) onto an
/// `out_w` x `out_h` rectangle. `bends` holds the 8 bend numbers from `detect_page`, or is
/// empty for straight sides. Returns an empty array on bad input or a degenerate quad.
#[wasm_bindgen]
pub fn warp(
    rgba: &[u8],
    w: u32,
    h: u32,
    quad: &[f32],
    bends: &[f32],
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let Some((corners, bends)) = page(rgba, w, h, quad, bends, out_w, out_h) else {
        return Vec::new();
    };
    geometry::warp(
        rgba,
        w as usize,
        h as usize,
        corners,
        bends,
        out_w as usize,
        out_h as usize,
    )
    .unwrap_or_default()
}

/// `warp`, then `straighten`, in one pass over the pixels: the text lines are measured on a
/// small flattened copy and the correction is folded into the warp. Same arguments and result
/// as `warp`.
#[wasm_bindgen]
pub fn flatten(
    rgba: &[u8],
    w: u32,
    h: u32,
    quad: &[f32],
    bends: &[f32],
    out_w: u32,
    out_h: u32,
) -> Vec<u8> {
    let Some((corners, bends)) = page(rgba, w, h, quad, bends, out_w, out_h) else {
        return Vec::new();
    };
    let (w, h, out_w, out_h) = (w as usize, h as usize, out_w as usize, out_h as usize);
    let run = || -> cv_core::Result<Vec<u8>> {
        let (sw, sh, scale) = straighten::work_size(out_w, out_h);
        let small = geometry::warp(rgba, w, h, corners, bends, sw, sh)?;
        // The small copy's pixel x is x * scale of the page's, and the same for y; geometry
        // works in the output's own pixels, so the scale is folded into the correction.
        match straighten::Correction::measure(&small, sw, sh, scale)? {
            Some(c) => {
                geometry::warp_with(rgba, w, h, corners, bends, out_w, out_h, |x, y| c.row(x, y))
            }
            None => geometry::warp(rgba, w, h, corners, bends, out_w, out_h),
        }
    };
    run().unwrap_or_default()
}

/// Straightens the text lines of a flattened page, removing waves and creases inside it.
/// Returns the image unchanged when it has too little text, an empty array on bad input.
#[wasm_bindgen]
pub fn straighten(rgba: &[u8], w: u32, h: u32) -> Vec<u8> {
    if !valid(rgba, w, h) {
        return Vec::new();
    }
    straighten::straighten(rgba, w as usize, h as usize).unwrap_or_else(|_| rgba.to_vec())
}

/// Applies a filter: 0 original, 1 grayscale, 2 document enhancement, 3 black and white.
/// Returns an empty array on bad input.
#[wasm_bindgen]
pub fn enhance(rgba: &[u8], w: u32, h: u32, mode: u8) -> Vec<u8> {
    if !valid(rgba, w, h) {
        return Vec::new();
    }
    enhance::enhance(rgba, w as usize, h as usize, mode).unwrap_or_default()
}

#[cfg(test)]
mod tests;
