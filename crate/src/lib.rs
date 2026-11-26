//! paper-flat：文档扫描的图像处理部分，全部在 wasm 里完成。
//!
//! - `resize`：缩放 RGBA 图像（找边前缩小、编辑界面显示）
//! - `detect_quad`：找出照片里文档的四个角
//! - `warp`：按四个角做透视变换，把文档拉平
//! - `enhance`：原图 / 灰度 / 增强 / 黑白
//!
//! Built for wasm32v1-none (WebAssembly MVP): WXWebAssembly on iOS rejects modules that use
//! newer features such as reference types. It is `no_std` only on wasm, so `cargo test` on the
//! host still uses std.
#![cfg_attr(target_arch = "wasm32", no_std)]

extern crate alloc;

mod detect;
mod enhance;
mod geometry;
mod image;

use alloc::vec::Vec;
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[global_allocator]
static ALLOC: dlmalloc::GlobalDlmalloc = dlmalloc::GlobalDlmalloc;

#[cfg(target_arch = "wasm32")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    core::arch::wasm32::unreachable()
}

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
    image::resize(rgba, w as usize, h as usize, out_w as usize, out_h as usize)
}

/// Finds the document in an RGBA photo. Returns the corners as
/// `[tl.x, tl.y, tr.x, tr.y, br.x, br.y, bl.x, bl.y]`, or an empty array when no page-like
/// region is found.
#[wasm_bindgen]
pub fn detect_quad(rgba: &[u8], w: u32, h: u32) -> Vec<f32> {
    if !valid(rgba, w, h) {
        return Vec::new();
    }
    match detect::detect(rgba, w as usize, h as usize) {
        Some(q) => q.to_vec(),
        None => Vec::new(),
    }
}

/// Maps the quad `[tl, tr, br, bl]` (8 numbers, source pixels) onto an `out_w` x `out_h`
/// rectangle. Returns an empty array on bad input or a degenerate quad.
#[wasm_bindgen]
pub fn warp(rgba: &[u8], w: u32, h: u32, quad: &[f32], out_w: u32, out_h: u32) -> Vec<u8> {
    if !valid(rgba, w, h) || quad.len() != 8 || out_w == 0 || out_h == 0 {
        return Vec::new();
    }
    geometry::warp(
        rgba,
        w as usize,
        h as usize,
        quad,
        out_w as usize,
        out_h as usize,
    )
    .unwrap_or_default()
}

/// Applies a filter: 0 original, 1 grayscale, 2 document enhancement, 3 black and white.
/// Returns an empty array on bad input.
#[wasm_bindgen]
pub fn enhance(rgba: &[u8], w: u32, h: u32, mode: u8) -> Vec<u8> {
    if !valid(rgba, w, h) {
        return Vec::new();
    }
    enhance::enhance(rgba, w as usize, h as usize, mode)
}

#[cfg(test)]
mod tests;
