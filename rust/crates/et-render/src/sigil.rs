//! Entity Tracker Clairvoyance × Hexagon HUD sigil, HubMark.overlays, and Survivor/Killer role marks.

use std::f32::consts::PI;

use et_core::colors::{
    Rgba, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_PANEL, ET_PANEL_2, ET_TEXT_BRIGHT,
    ET_TEXT_DIM,
};
use tiny_skia::{FillRule, LineCap, LineJoin, PathBuilder, Stroke, Transform};

use crate::canvas::Canvas;

/// Draw the Entity Tracker HUD sigil (ET Hexagon × tactical Clairvoyance eye + `--blood` iris).
pub fn draw_hud_sigil(c: &mut Canvas<'_>, cx: f32, cy: f32, size: f32, with_chassis: bool) {
    let s = size / 64.0;
    let ox = cx - size / 2.0;
    let oy = cy - size / 2.0;
    let pt = |x: f32, y: f32| (ox + x * s, oy + y * s);

    if with_chassis {
        c.fill_and_stroke_rect(
            ox + 0.5 * s,
            oy + 0.5 * s,
            63.0 * s,
            63.0 * s,
            (ET_BG.0, ET_BG.1, ET_BG.2, 1.0),
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
            1.2 * s,
        );
        c.fill_rect(
            ox + 3.0 * s,
            oy + 3.0 * s,
            58.0 * s,
            58.0 * s,
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0),
        );
    }

    let hex_pts = [
        pt(32.0, 7.0),
        pt(53.65, 19.5),
        pt(53.65, 44.5),
        pt(32.0, 57.0),
        pt(10.35, 44.5),
        pt(10.35, 19.5),
    ];
    c.fill_polygon(&hex_pts, (ET_BG.0, ET_BG.1, ET_BG.2, 0.96));
    c.stroke_polygon(
        &hex_pts,
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.95),
        (if size < 20.0 { 2.4 } else { 2.1 }) * s,
        LineJoin::Miter,
    );

    // 12 o'clock --blood cardinal tick
    let (tx0, ty0) = pt(32.0, 4.0);
    let (tx1, ty1) = pt(32.0, 12.2);
    c.stroke_line(
        tx0,
        ty0,
        tx1,
        ty1,
        (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
        (if size < 20.0 { 2.8 } else { 2.5 }) * s,
        LineCap::Butt,
    );

    // 3/6/9 o'clock ticks
    for (x0, y0, x1, y1) in [
        (50.8, 32.0, 56.8, 32.0),
        (32.0, 52.0, 32.0, 59.8),
        (7.2, 32.0, 13.2, 32.0),
    ] {
        let (a0, b0) = pt(x0, y0);
        let (a1, b1) = pt(x1, y1);
        c.stroke_line(
            a0,
            b0,
            a1,
            b1,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.92),
            2.0 * s,
            LineCap::Butt,
        );
    }

    // Angular Clairvoyance eye contour
    let eye_pts = [
        pt(13.5, 32.0),
        pt(24.0, 22.5),
        pt(32.0, 20.5),
        pt(40.0, 22.5),
        pt(50.5, 32.0),
        pt(40.0, 41.5),
        pt(32.0, 43.5),
        pt(24.0, 41.5),
    ];
    c.fill_polygon(&eye_pts, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
    c.stroke_polygon(
        &eye_pts,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98),
        (if size < 20.0 { 3.0 } else { 2.3 }) * s,
        LineJoin::Miter,
    );

    // Blood diamond iris + vertical obsidian Entity slit pupil
    let iris = [pt(32.0, 22.6), pt(40.4, 32.0), pt(32.0, 41.4), pt(23.6, 32.0)];
    c.fill_polygon(&iris, (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0));
    let slit = [pt(32.0, 25.0), pt(34.4, 32.0), pt(32.0, 39.0), pt(29.6, 32.0)];
    c.fill_polygon(&slit, (ET_BG.0, ET_BG.1, ET_BG.2, 1.0));

    if size >= 18.0 {
        c.fill_rect(
            ox + 31.1 * s,
            oy + 29.5 * s,
            1.8 * s,
            1.8 * s,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98),
        );
    }
}

/// Draw Entity Tracker's HubMark.overlays (24-grid monitor + play triangle) in `--blood`.
pub fn draw_overlays_hub_mark(c: &mut Canvas<'_>, x: f32, y: f32, size: f32) {
    let s = size / 24.0;
    let col = (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0);
    let mut pb = PathBuilder::new();
    // Outer frame
    if let Some(r) = tiny_skia::Rect::from_xywh(x + 2.5 * s, y + 3.5 * s, 19.0 * s, 14.0 * s) {
        pb.push_rect(r);
    }
    // Inner cutout
    if let Some(r) = tiny_skia::Rect::from_xywh(x + 5.1 * s, y + 6.1 * s, 13.8 * s, 8.8 * s) {
        pb.push_rect(r);
    }
    // Play triangle
    pb.move_to(x + 9.3 * s, y + 7.7 * s);
    pb.line_to(x + 14.9 * s, y + 10.5 * s);
    pb.line_to(x + 9.3 * s, y + 13.3 * s);
    pb.close();
    if let Some(path) = pb.finish() {
        c.fill_path(&path, col, FillRule::EvenOdd);
    }
    c.fill_rect(x + 10.5 * s, y + 17.5 * s, 3.0 * s, 1.6 * s, col);
    c.fill_rect(x + 7.0 * s, y + 19.0 * s, 10.0 * s, 2.0 * s, col);
}

/// Draw the Killer skull-shield or Survivor eye emblem (1:1 parity with `_draw_role_mark` in render.py).
pub fn draw_role_mark(c: &mut Canvas<'_>, role: &str, cx: f32, cy: f32, size: f32, color: Rgba) {
    let s = size / 24.0;
    let ox = cx - size / 2.0;
    let oy = cy - size / 2.0;
    let p = |x: f32, y: f32| (ox + x * s, oy + y * s);

    if role == "killer" {
        let shield = [
            p(2.9, 3.3),
            p(21.1, 3.3),
            p(21.1, 10.6),
            p(12.0, 20.8),
            p(2.9, 10.6),
        ];
        c.stroke_polygon(&shield, color, 1.7 * s, LineJoin::Round);

        // Skull with even-odd eyes + nose
        let mut pb = PathBuilder::new();
        let (x0, y0) = p(12.0, 4.9);
        pb.move_to(x0, y0);
        let (c1x, c1y) = p(14.6, 4.9);
        let (c2x, c2y) = p(16.5, 6.8);
        let (ex, ey) = p(16.5, 9.2);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        let (c1x, c1y) = p(16.5, 10.6);
        let (c2x, c2y) = p(15.9, 11.7);
        let (ex, ey) = p(14.9, 12.4);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        for (px, py) in [(14.9, 14.2), (9.1, 14.2), (9.1, 12.4)] {
            let (tx, ty) = p(px, py);
            pb.line_to(tx, ty);
        }
        let (c1x, c1y) = p(8.1, 11.7);
        let (c2x, c2y) = p(7.5, 10.6);
        let (ex, ey) = p(7.5, 9.2);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        let (c1x, c1y) = p(7.5, 6.8);
        let (c2x, c2y) = p(9.4, 4.9);
        let (ex, ey) = p(12.0, 4.9);
        pb.cubic_to(c1x, c1y, c2x, c2y, ex, ey);
        pb.close();

        // Eye sockets
        let (elx, ely) = p(10.1, 9.4);
        pb.push_circle(elx, ely, 1.2 * s);
        let (erx, ery) = p(13.9, 9.4);
        pb.push_circle(erx, ery, 1.2 * s);

        // Nose triangle
        let (n0x, n0y) = p(12.0, 10.9);
        let (n1x, n1y) = p(11.3, 12.1);
        let (n2x, n2y) = p(12.7, 12.1);
        pb.move_to(n0x, n0y);
        pb.line_to(n1x, n1y);
        pb.line_to(n2x, n2y);
        pb.close();

        if let Some(path) = pb.finish() {
            c.fill_path(&path, color, FillRule::EvenOdd);
        }

        for tooth_x in [9.6_f32, 11.45, 13.3] {
            c.fill_rect(ox + tooth_x * s, oy + 14.6 * s, 1.1 * s, 1.4 * s, color);
        }
    } else {
        let (mcx, mcy) = p(12.0, 12.0);
        c.stroke_circle(mcx, mcy, 9.6 * s, color, 1.7 * s);

        // Inner orb with crescent glint cutout (even-odd)
        let mut pb = PathBuilder::new();
        pb.push_circle(mcx, mcy, 5.8 * s);
        let a0 = 190.0_f32.to_radians();
        let a1 = 280.0_f32.to_radians();
        let steps = 10;
        for i in 0..=steps {
            let t = a0 + (a1 - a0) * (i as f32 / steps as f32);
            let px = mcx + t.cos() * 4.4 * s;
            let py = mcy + t.sin() * 4.4 * s;
            if i == 0 {
                pb.move_to(px, py);
            } else {
                pb.line_to(px, py);
            }
        }
        for i in (0..=steps).rev() {
            let t = a0 + (a1 - a0) * (i as f32 / steps as f32);
            pb.line_to(mcx + t.cos() * 3.2 * s, mcy + t.sin() * 3.2 * s);
        }
        pb.close();
        if let Some(path) = pb.finish() {
            c.fill_path(&path, color, FillRule::EvenOdd);
        }
    }
    let _ = (PI, Stroke::default(), Transform::identity());
}
