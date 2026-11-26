use super::*;
use alloc::{vec, vec::Vec};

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
    let q = detect_quad(&synthetic(w, h, QUAD), w as u32, h as u32);
    assert_eq!(q.len(), 8);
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
    let q = detect_quad(&green_page_on_light_desk(w, h, QUAD), w as u32, h as u32);
    assert_eq!(q.len(), 8);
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
    assert!(detect_quad(&img, 100, 100).is_empty());
}

#[test]
fn warp_flattens_page() {
    let (w, h) = (400, 440);
    let img = synthetic(w, h, QUAD);
    let quad: Vec<f32> = QUAD.iter().flat_map(|&(x, y)| [x, y]).collect();
    let out = warp(&img, w as u32, h as u32, &quad, 250, 300);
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
    assert!(warp(&img, 10, 10, &line, 5, 5).is_empty());
}

#[test]
fn identity_homography() {
    let p = [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)];
    let m = geometry::homography(&p, &p).unwrap();
    let expect = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    for (a, b) in m.iter().zip(expect) {
        assert!((a - b).abs() < 1e-9);
    }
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
    assert!(detect_quad(&[0; 4], 2, 2).is_empty());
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
