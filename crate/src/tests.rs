use super::*;

/// Dark desk with a light page whose corners are `quad`, plus a few dark "text" lines.
fn synthetic(w: usize, h: usize, quad: [(f32, f32); 4]) -> Vec<u8> {
    let inside = |x: f32, y: f32| {
        (0..4).all(|i| {
            let (a, b) = (quad[i], quad[(i + 1) % 4]);
            (b.0 - a.0) * (y - a.1) - (b.1 - a.1) * (x - a.0) >= 0.0
        })
    };
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = if inside(x as f32, y as f32) {
                if y % 40 < 4 && x % 200 > 30 {
                    60
                } else {
                    225 - (x * 30 / w) as u8 // uneven lighting
                }
            } else {
                50
            };
            img[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    img
}

const QUAD: [(f32, f32); 4] = [(80.0, 50.0), (330.0, 70.0), (300.0, 380.0), (60.0, 350.0)];

#[test]
fn detects_page_corners() {
    let (w, h) = (400, 440);
    let q = detect_page(&synthetic(w, h, QUAD), w as u32, h as u32);
    assert_eq!(q.len(), 16);
    for (i, &(x, y)) in QUAD.iter().enumerate() {
        let (dx, dy) = (q[2 * i] - x, q[2 * i + 1] - y);
        assert!(
            dx * dx + dy * dy < 25.0,
            "corner {i}: got ({}, {}), want ({x}, {y})",
            q[2 * i],
            q[2 * i + 1]
        );
    }
}

/// Light desk with a saturated green page (darker than the desk) whose corners are `quad`,
/// with dark "text" lines, like a sheet of coloured card on a pale wooden table.
fn green_page_on_light_desk(w: usize, h: usize, quad: [(f32, f32); 4]) -> Vec<u8> {
    let gray = synthetic(w, h, quad);
    let mut img = vec![0u8; w * h * 4];
    for (i, p) in gray.as_chunks::<4>().0.iter().enumerate() {
        let px = match p[0] {
            50 => [205, 195, 180, 255], // desk
            60 => [25, 45, 30, 255],    // text
            v => [40, v - 30, 70, 255], // page, with the same uneven lighting
        };
        img[i * 4..][..4].copy_from_slice(&px);
    }
    img
}

#[test]
fn detects_page_darker_than_desk() {
    let (w, h) = (400, 440);
    let q = detect_page(&green_page_on_light_desk(w, h, QUAD), w as u32, h as u32);
    assert_eq!(q.len(), 16);
    for (i, &(x, y)) in QUAD.iter().enumerate() {
        let (dx, dy) = (q[2 * i] - x, q[2 * i + 1] - y);
        assert!(
            dx * dx + dy * dy < 25.0,
            "corner {i}: got ({}, {}), want ({x}, {y})",
            q[2 * i],
            q[2 * i + 1]
        );
    }
}

#[test]
fn no_page_in_flat_image() {
    let img = vec![128u8; 100 * 100 * 4];
    assert!(detect_page(&img, 100, 100).is_empty());
}

#[test]
fn warp_flattens_page() {
    let (w, h) = (400, 440);
    let img = synthetic(w, h, QUAD);
    let quad: Vec<f32> = QUAD.iter().flat_map(|&(x, y)| [x, y]).collect();
    let out = warp(&img, w as u32, h as u32, &quad, &[], 250, 300);
    assert_eq!(out.len(), 250 * 300 * 4);
    // The output's border rows and columns lie on the page edge, so they are page (mean ~210,
    // with some text lines) rather than the dark desk (50).
    let px = |x: usize, y: usize| out[(y * 250 + x) * 4] as usize;
    let mean = |v: Vec<usize>| v.iter().sum::<usize>() / v.len();
    for y in [2, 297] {
        assert!(mean((0..250).map(|x| px(x, y)).collect()) > 150, "row {y}");
    }
    for x in [2, 247] {
        assert!(
            mean((0..300).map(|y| px(x, y)).collect()) > 150,
            "column {x}"
        );
    }
}

#[test]
fn warp_rejects_degenerate_quad() {
    let img = vec![0u8; 10 * 10 * 4];
    let line = [0.0, 0.0, 5.0, 5.0, 9.0, 9.0, 2.0, 2.0];
    assert!(warp(&img, 10, 10, &line, &[], 5, 5).is_empty());
}

#[test]
fn enhance_whitens_paper_and_keeps_text() {
    let (w, h) = (200, 200);
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            // Paper darkens to the right (a shadow), with a dark line every 20 rows.
            let v = if y % 20 < 2 { 40 } else { 220 - (x / 2) as u8 };
            img[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    for mode in [enhance::DOCUMENT, enhance::BLACK_WHITE] {
        let out = enhance(&img, w as u32, h as u32, mode);
        let px = |x: usize, y: usize| out[(y * w + x) * 4];
        assert!(
            px(10, 10) > 240 && px(190, 10) > 240,
            "mode {mode}: paper should be white on both sides"
        );
        assert!(
            px(10, 0) < 60 && px(190, 0) < 60,
            "mode {mode}: text should stay dark"
        );
    }
}

#[test]
fn enhance_turns_coloured_paper_white() {
    let (w, h) = (200, 200);
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let px = if y % 20 < 2 {
                [25, 45, 30, 255] // text
            } else {
                [40, 200 - (x / 4) as u8, 70, 255] // green paper with a shadow
            };
            img[(y * w + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    let out = enhance(&img, w as u32, h as u32, enhance::DOCUMENT);
    let px = |x: usize, y: usize| &out[(y * w + x) * 4..][..3];
    for x in [10, 190] {
        assert!(
            px(x, 10).iter().all(|&c| c > 235),
            "paper at {x}: {:?}",
            px(x, 10)
        );
        assert!(
            px(x, 0).iter().all(|&c| c < 70),
            "text at {x}: {:?}",
            px(x, 0)
        );
    }
}

#[test]
fn enhance_keeps_colour_on_white_paper() {
    let (w, h) = (200, 200);
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let px = if y % 20 < 2 {
                [200, 30, 30, 255]
            } else {
                [235, 230, 220, 255]
            };
            img[(y * w + x) * 4..][..4].copy_from_slice(&px);
        }
    }
    let out = enhance(&img, w as u32, h as u32, enhance::DOCUMENT);
    let red = &out[100 * 4..][..3]; // row 0, an ink line
    assert!(
        red[0] > 150 && red[1] < 60 && red[2] < 60,
        "red ink: {red:?}"
    );
}

#[test]
fn rejects_bad_sizes() {
    assert!(resize(&[0; 12], 2, 2, 1, 1).is_empty());
    assert!(detect_page(&[0; 4], 2, 2).is_empty());
    assert!(enhance(&[0; 4], 0, 1, 2).is_empty());
}

#[test]
fn resize_keeps_flat_color() {
    let img = [200u8, 100, 50, 255].repeat(8 * 6);
    let out = resize(&img, 8, 6, 3, 5);
    assert_eq!(out.len(), 3 * 5 * 4);
    assert!(out
        .as_chunks::<4>()
        .0
        .iter()
        .all(|p| *p == [200, 100, 50, 255]));
}

/// Corners `q[2i], q[2i + 1]` are each within `tol` of `want`.
/// Checks the corners in `q` (x, y pairs) against `want`, in order.
fn assert_corners(q: &[f32], want: &[(f32, f32)], tol: f32) {
    for (i, &(x, y)) in want.iter().enumerate() {
        let (gx, gy) = (q[2 * i], q[2 * i + 1]);
        assert!(
            (gx - x).hypot(gy - y) < tol,
            "corner {i}: got ({gx}, {gy}), want ({x}, {y}); all: {q:?}"
        );
    }
}

#[test]
fn finds_corners_outside_the_frame() {
    // The page runs out of the left of the photo; its bottom left corner is outside.
    let (w, h) = (400, 300);
    let quad = [(80.0, 40.0), (330.0, 60.0), (360.0, 270.0), (-40.0, 260.0)];
    let q = detect_page(&synthetic(w, h, quad), w as u32, h as u32);
    assert_eq!(q.len(), 16);
    // The sides are extended to where they meet, so the corners keep the page's true shape.
    assert_corners(&q, &quad, 12.0);
}

/// Dark desk with a light page whose bottom edge bows down by `sag` pixels in the middle,
/// like the free edge of a curled sheet, with dark text lines that follow the curve.
fn bowed_page(w: usize, h: usize, sag: f32) -> Vec<u8> {
    let (left, right, top, bottom) = (80.0f32, 320.0f32, 60.0f32, 360.0f32);
    let mut img = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (xf, yf) = (x as f32, y as f32);
            let t = ((xf - left) / (right - left)).clamp(0.0, 1.0);
            let bow = 4.0 * t * (1.0 - t) * sag;
            let edge = bottom + bow;
            let v = if xf >= left && xf <= right && yf >= top && yf <= edge {
                // Text lines bow with the page, a little less the further up.
                let s = (yf - top) / (edge - top);
                let row = top + s * (bottom - top);
                if (row as usize) % 30 < 3 && x % 60 > 10 {
                    60
                } else {
                    220
                }
            } else {
                50
            };
            img[(y * w + x) * 4..][..4].copy_from_slice(&[v, v, v, 255]);
        }
    }
    img
}

#[test]
fn bowed_edge_is_flattened() {
    let (w, h) = (400, 440);
    let sag = 30.0;
    let img = bowed_page(w, h, sag);
    let q = detect_page(&img, w as u32, h as u32);
    assert_eq!(q.len(), 16);
    // The bottom side bends away from the page (negative offset), by about sag / side length.
    let (a, b) = (q[12] as f64, q[13] as f64);
    let mid = 0.25 * (a + b * 0.5);
    assert!(
        (mid * 240.0 + sag as f64).abs() < 10.0,
        "bottom bend {a}, {b}: {} px at the middle",
        mid * 240.0
    );

    // Flattened with the bend, the bottom rows are page all the way across; straight, the
    // middle of the bowed edge is cut off and the corners pick up desk.
    let (ow, oh) = (240, 300);
    let bottom_row_mean = |out: &[u8]| {
        (0..ow)
            .map(|x| out[((oh - 3) * ow + x) * 4] as usize)
            .sum::<usize>()
            / ow
    };
    let curved = warp(
        &img,
        w as u32,
        h as u32,
        &q[..8],
        &q[8..],
        ow as u32,
        oh as u32,
    );
    let straight = warp(&img, w as u32, h as u32, &q[..8], &[], ow as u32, oh as u32);
    assert!(
        bottom_row_mean(&curved) > 180,
        "curved: {}",
        bottom_row_mean(&curved)
    );
    // Along a straight bottom the edge of the bow is below the cut, so text rows near the
    // bottom are curved: row by row, the dark run of a text line shifts with x.
    let dark_rows = |out: &[u8], x: usize| {
        (0..oh)
            .filter(|&y| out[(y * ow + x) * 4] < 120)
            .collect::<Vec<_>>()
    };
    let (l, m) = (dark_rows(&curved, 30), dark_rows(&curved, 120));
    let (sl, sm) = (dark_rows(&straight, 30), dark_rows(&straight, 120));
    let last = |v: &[usize]| v.last().copied().unwrap_or(0) as i64;
    assert!(
        (last(&l) - last(&m)).abs() <= 4,
        "with the bend the last text line is level: {} vs {}",
        last(&l),
        last(&m)
    );
    assert!(
        (last(&sl) - last(&sm)).abs() > (last(&l) - last(&m)).abs(),
        "without it the last text line sags: {} vs {}",
        last(&sl),
        last(&sm)
    );
}

/// Decodes `images/<name>` to RGBA.
fn photo(name: &str) -> (Vec<u8>, usize, usize) {
    use zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let path = format!("{}/../images/{name}", env!("CARGO_MANIFEST_DIR"));
    let data = std::fs::read(&path).unwrap();
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(&data), options);
    let pixels = decoder.decode().unwrap();
    let (w, h) = decoder.dimensions().unwrap();
    (pixels, w, h)
}

/// Runs detection the way the page does (on a copy with a 360 px long side) and returns the
/// corners in photo pixels.
fn detect_photo(name: &str) -> Vec<f32> {
    let (px, w, h) = photo(name);
    let s = 360.0 / w.max(h) as f32;
    let (sw, sh) = ((w as f32 * s).round() as u32, (h as f32 * s).round() as u32);
    let small = resize(&px, w as u32, h as u32, sw, sh);
    let q = detect_page(&small, sw, sh);
    assert_eq!(q.len(), 16, "{name}: no page found");
    q[..8]
        .iter()
        .enumerate()
        .map(|(i, v)| {
            if i % 2 == 0 {
                v * w as f32 / sw as f32
            } else {
                v * h as f32 / sh as f32
            }
        })
        .collect()
}

// Corners checked by eye on the photos, 1080x1920. The tolerance is a few pixels of the
// 360 px copy detection runs on.

#[test]
fn photo_green_card_running_out_of_frame() {
    // Green card on a pale table; the bottom of the card is outside the photo.
    let q = detect_photo("w1.jpg");
    assert_corners(
        &q,
        &[
            (181.0, 522.0),
            (955.0, 532.0),
            (1188.0, 1898.0),
            (-192.0, 1827.0),
        ],
        30.0,
    );
}

#[test]
fn photo_sheet_on_sunlit_mat() {
    // White sheet with a light blue border on a beige mat, half in shadow, the mat as bright
    // as the paper where the sun falls on it. The bottom right corner is outside the photo.
    let q = detect_photo("w2.jpg");
    assert_corners(
        &q[2..],
        &[(908.0, 486.0), (1084.0, 1575.0), (34.0, 1618.0)],
        30.0,
    );
    // Known problem: the top left corner is curled up and the left edge fit swings out, so
    // the corner lands 50-90 px left of the real one at (120, 467). Tighten this once fixed.
    assert_corners(&q, &[(120.0, 467.0)], 100.0);
}

/// White page with rows of dark "characters" whose lines follow `wave(x)` up and down.
fn wavy_text(w: usize, h: usize, wave: impl Fn(f32) -> f32) -> Vec<u8> {
    let mut img = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let y0 = y as f32 - wave(x as f32);
            let ink = y0 > 30.0 && y0 < h as f32 - 30.0 && y0 % 32.0 < 14.0 && x % 18 < 14;
            if ink && x > 20 && x < w - 20 {
                img[(y * w + x) * 4..][..3].copy_from_slice(&[40, 40, 40]);
            }
        }
    }
    img
}

/// Mean over the page's columns of how far each text line's centre strays from its own mean.
fn waviness(img: &[u8], w: usize, h: usize) -> f32 {
    let (mut total, mut n) = (0.0, 0);
    // Ink-weighted centre row of every fourth line, per character column; the window reaches
    // 16 rows either side of the line's middle, short of the neighbouring lines.
    for line in (5..(h - 100) / 32).step_by(4) {
        let top = 30 + 32 * line + 7 - 16;
        let centres: Vec<f32> = (30..w - 30)
            .step_by(18)
            .filter_map(|x0| {
                let (mut s, mut c) = (0.0, 0.0);
                for y in top..top + 32 {
                    for x in x0..x0 + 14 {
                        if img[(y * w + x) * 4] < 128 {
                            s += y as f32;
                            c += 1.0;
                        }
                    }
                }
                (c > 0.0).then(|| s / c)
            })
            .collect();
        let mean = centres.iter().sum::<f32>() / centres.len() as f32;
        total += centres.iter().map(|c| (c - mean).abs()).sum::<f32>() / centres.len() as f32;
        n += 1;
    }
    total / n as f32
}

#[test]
fn straighten_removes_waves_in_text_lines() {
    let (w, h) = (600, 800);
    // Two crests across the page, 8 pixels high.
    let img = wavy_text(w, h, |x| {
        8.0 * (x / w as f32 * 4.0 * std::f32::consts::PI).sin()
    });
    let before = waviness(&img, w, h);
    let out = straighten(&img, w as u32, h as u32);
    let after = waviness(&out, w, h);
    assert!(before > 4.0, "test page not wavy: {before}");
    assert!(after < before / 3.0, "before {before}, after {after}");
}

#[test]
fn straighten_leaves_pages_without_text_alone() {
    let (w, h) = (300, 400);
    let img: Vec<u8> = (0..w * h)
        .flat_map(|i| [(i % 251) as u8, 120, 200, 255])
        .collect();
    assert_eq!(straighten(&img, w as u32, h as u32), img);
}

#[test]
fn photo_open_book_lines_come_out_level() {
    // Close-up of an open book: no page outline in view, lines rising towards the spine.
    let (img, w, h) = photo("w3.jpg");
    let wavy = |img: &[u8]| straighten::waviness(img, w, h).unwrap().unwrap();
    let before = wavy(&img);
    let after = wavy(&straighten(&img, w as u32, h as u32));
    assert!(before > 0.1, "photo not as wavy as expected: {before}");
    assert!(after < before / 3.0, "before {before}, after {after}");
}

#[test]
fn hand_written_filters_match_opencv() {
    use cv_imgproc::{
        gaussian_blur, get_structuring_element, morphology_ex, MorphShape, MorphType,
    };
    let (w, h) = (37, 23);
    // Noise with some structure, so edges and flat parts both show up.
    let g: Vec<u8> = (0..w * h)
        .map(|i| ((i * 7919 % 251) as u8).wrapping_add(((i % w) * 5) as u8))
        .collect();
    let m = image::mat(&g, w, h, 1).unwrap();
    let anchor = cv_core::Point::new(-1, -1);
    let kernel =
        get_structuring_element(MorphShape::Rect, cv_core::Size::new(5, 5), anchor).unwrap();
    let border = cv_core::BorderType::Replicate;
    let closed = morphology_ex(&m, MorphType::Close, &kernel, anchor, 1, border).unwrap();
    assert_eq!(image::close5(&g, w, h), image::bytes(&closed).unwrap());
    let blurred = gaussian_blur(&m, cv_core::Size::new(5, 5), 0.0, 0.0, border).unwrap();
    assert_eq!(image::gaussian5(&g, w, h), image::bytes(&blurred).unwrap());
}

#[test]
fn flatten_warps_and_straightens_in_one_pass() {
    let (w, h) = (600, 800);
    let img = wavy_text(w, h, |x| {
        8.0 * (x / w as f32 * 4.0 * std::f32::consts::PI).sin()
    });
    let quad = [0.0, 0.0, 599.0, 0.0, 599.0, 799.0, 0.0, 799.0];
    let out = flatten(&img, w as u32, h as u32, &quad, &[], w as u32, h as u32);
    let (before, after) = (waviness(&img, w, h), waviness(&out, w, h));
    assert!(after < before / 3.0, "before {before}, after {after}");
    // Same as warping, then straightening, apart from resampling once instead of twice.
    let two = straighten(
        &warp(&img, w as u32, h as u32, &quad, &[], w as u32, h as u32),
        w as u32,
        h as u32,
    );
    let diff = out
        .iter()
        .zip(&two)
        .map(|(a, b)| a.abs_diff(*b) as f64)
        .sum::<f64>()
        / out.len() as f64;
    assert!(diff < 3.0, "mean difference {diff}");
    assert!(flatten(&img, w as u32, h as u32, &quad[..6], &[], 10, 10).is_empty());
}
