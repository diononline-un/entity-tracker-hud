//! Comp Clock Callout Maps renderer (idle pill, 1-floor, 2-floor, box/clock/minimal, 180° flip, F5 picker).

use std::collections::HashSet;

use et_core::colors::{
    Rgb, Rgba, ET_AMBER, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_GOOD, ET_LEARN, ET_PANEL,
    ET_PANEL_2, ET_PANEL_HI, ET_SURVIVOR, ET_TEXT, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_core::config::Config;
use et_core::layout::{MapCalloutLayout, Rect, SHADOW};
use et_core::map_callout::{
    format_callout_pin_text, CalloutDef, MapCalloutSnapshot, MapFloorDef, StructureDef,
};
use tiny_skia::{LineCap, LineJoin, Pixmap};

use crate::canvas::{Canvas, TextAlign, TextEngine};
use crate::sigil::draw_hud_sigil;

fn role_rgb(role: &str) -> Rgb {
    match role {
        "main" => ET_BLOOD,
        "shack" => ET_SURVIVOR,
        "gate" => ET_GOOD,
        "stairs" => ET_AMBER,
        _ => ET_TEXT_BRIGHT,
    }
}

pub fn render_map_callout_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &MapCalloutSnapshot,
    config: &Config,
    layout: &MapCalloutLayout,
) {
    render_map_callout_overlay_with_stats(pixmap, text, snap, config, layout, None);
}

pub fn render_map_callout_overlay_with_stats(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &MapCalloutSnapshot,
    config: &Config,
    layout: &MapCalloutLayout,
    map_stats_badge: Option<&str>,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    if snap.mode == "hidden" && !snap.picker_open {
        return;
    }

    let dm = match config.map_display_mode.as_str() {
        "clock" | "minimal" | "zen" => config.map_display_mode.as_str(),
        _ => "box",
    };
    let map_alpha = (config.map_alpha as f32).clamp(0.0, 1.0);
    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let cw = (layout.card_width * inv) as f32;
    let ch = (layout.card_height * inv) as f32;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    let badge = if config.map_show_api_stats {
        map_stats_badge.filter(|s| !s.is_empty())
    } else {
        None
    };

    if snap.mode != "active" {
        c.draw_glass_panel(cw, ch, map_alpha);
        if let Some(pr) = layout.pill_rect {
            draw_idle_pill(&mut c, pr.scaled(inv), config, map_alpha);
        }
    } else {
        if dm == "box" || snap.picker_open {
            let panel_a = if dm == "box" {
                map_alpha
            } else {
                (map_alpha * 0.7).max(0.35)
            };
            c.draw_glass_panel(cw, ch, panel_a);
        }
        if let Some(hr) = layout.header_rect {
            let hr_u = hr.scaled(inv);
            if dm == "clock" {
                draw_compact_header(&mut c, snap, hr_u, config, map_alpha, badge);
            } else if dm == "box" {
                draw_header(&mut c, snap, hr_u, cw, config, map_alpha, badge);
            }
        }
        let dual = layout.floor_rects.len() >= 2;
        for (idx, (floor, raw_r)) in snap.floors.iter().zip(layout.floor_rects.iter()).enumerate() {
            draw_floor_dial(
                &mut c,
                floor,
                raw_r.scaled(inv),
                dual || idx > 0,
                dm,
                map_alpha,
                config,
            );
        }
    }

    if snap.picker_open && layout.picker_input_rect.is_some() {
        draw_picker(&mut c, snap, layout, inv, config);
    }
}

fn draw_idle_pill(c: &mut Canvas<'_>, rect: Rect, config: &Config, map_alpha: f32) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, map_alpha.max(0.30)),
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.68),
        1.0,
    );
    c.fill_rect(rx, ry, 2.0, rh, (ET_LEARN.0, ET_LEARN.1, ET_LEARN.2, 0.95));
    draw_hud_sigil(c, rx + 11.5, ry + rh / 2.0, 14.5, false);
    let pk = et_core::config::format_hotkey_label(&config.map_picker_key);
    let lbl = if config.map_picker_key.is_empty() {
        "CALLOUTS · Waiting".to_string()
    } else {
        format!("CALLOUTS · Waiting · {pk}")
    };
    c.draw_text(
        &lbl,
        rx + 22.0,
        ry + rh / 2.0 + 0.2,
        8.1,
        (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 0.92),
        &config.font,
        true,
        TextAlign::Left,
        false,
        Some(rw - 26.0),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_badge_chip(
    c: &mut Canvas<'_>,
    right_x: f32,
    center_y: f32,
    text: &str,
    fill: Rgba,
    border: Rgba,
    fg: Rgba,
    font: &str,
) -> f32 {
    let (tw, _) = c.measure_text(text, 6.8, font, true);
    let bw = tw + 10.0;
    let bh = 14.5;
    let bx = right_x - bw;
    let by = center_y - bh / 2.0;
    c.fill_and_stroke_rect(bx, by, bw, bh, fill, border, 0.9);
    c.draw_text(text, bx + bw / 2.0, center_y + 0.1, 6.8, fg, font, true, TextAlign::Center, false, None);
    bx - 4.0
}

fn draw_compact_header(
    c: &mut Canvas<'_>,
    snap: &MapCalloutSnapshot,
    rect: Rect,
    config: &Config,
    map_alpha: f32,
    map_stats_badge: Option<&str>,
) {
    let (Some(var), Some(md)) = (&snap.variant, &snap.map_def) else {
        return;
    };
    let mut title = if var.title.is_empty() {
        md.name.clone()
    } else {
        var.title.clone()
    };
    if let Some(b) = map_stats_badge {
        title.push_str(" · ");
        title.push_str(b);
    }
    if snap.flipped_180 {
        title.push_str(" · 180°");
    }
    let (tw, _) = c.measure_text(&title, 7.6, &config.font, true);
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let pill_w = rw.min(tw + 22.0);
    let pill_x = rx + (rw - pill_w) / 2.0;
    let pill_a = (map_alpha * 0.92).clamp(0.28, 0.82);
    c.fill_and_stroke_rect(
        pill_x,
        ry + 1.0,
        pill_w,
        rh - 2.0,
        (ET_BG.0, ET_BG.1, ET_BG.2, pill_a),
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.55),
        0.85,
    );
    c.fill_rect(pill_x, ry + 1.0, 2.0, rh - 2.0, (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.95));
    c.draw_text(
        &title,
        pill_x + pill_w / 2.0 + 1.0,
        ry + rh / 2.0 + 0.1,
        7.6,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.96),
        &config.font,
        true,
        TextAlign::Center,
        true,
        Some((pill_w - 10.0).max(32.0)),
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_header(
    c: &mut Canvas<'_>,
    snap: &MapCalloutSnapshot,
    rect: Rect,
    card_w: f32,
    config: &Config,
    map_alpha: f32,
    map_stats_badge: Option<&str>,
) {
    let (Some(var), Some(md), Some(realm)) = (&snap.variant, &snap.map_def, &snap.realm) else {
        return;
    };
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    if map_alpha > 0.02 {
        c.fill_rect(
            0.5,
            0.5,
            card_w - 1.0,
            ry + rh - 0.5,
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, (map_alpha * 1.05).clamp(0.12, 0.92)),
        );
    }

    let top_cy = ry + 8.5;
    let sub_cy = ry + 23.5;

    let mut right_cursor = rx + rw;
    if snap.flipped_180 {
        right_cursor = draw_badge_chip(
            c,
            right_cursor,
            top_cy,
            "180°",
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.24),
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.96),
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98),
            &config.font,
        );
    }
    if snap.realm_only {
        right_cursor = draw_badge_chip(
            c,
            right_cursor,
            top_cy,
            "REALM · KP4/6",
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.94),
            (ET_AMBER.0, ET_AMBER.1, ET_AMBER.2, 0.90),
            (ET_AMBER.0, ET_AMBER.1, ET_AMBER.2, 0.98),
            &config.font,
        );
    } else if snap.variant_total > 1 {
        right_cursor = draw_badge_chip(
            c,
            right_cursor,
            top_cy,
            &format!("VAR {} · KP3", var.label),
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.94),
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.78),
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 0.95),
            &config.font,
        );
    }
    if let Some(b) = map_stats_badge {
        if card_w >= 300.0 {
            let is_killer = b.contains('K');
            let col = if is_killer { ET_BLOOD } else { ET_GOOD };
            right_cursor = draw_badge_chip(
                c,
                right_cursor,
                top_cy,
                b,
                (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.94),
                (col.0, col.1, col.2, 0.85),
                (col.0, col.1, col.2, 0.98),
                &config.font,
            );
        }
    }

    draw_hud_sigil(c, rx + 6.0, top_cy, 13.5, false);
    let title = if var.title.is_empty() { &md.name } else { &var.title };
    let max_title_w = (right_cursor - (rx + 16.0)).max(40.0);
    c.draw_text(
        title,
        rx + 15.5,
        top_cy + 0.1,
        9.6,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98),
        &config.font,
        true,
        TextAlign::Left,
        map_alpha < 0.35,
        Some(max_title_w),
    );

    let mut leg_x = rx + rw;
    for (sw_col, sw_lbl) in [(ET_GOOD, "G"), (ET_SURVIVOR, "S"), (ET_BLOOD, "M")] {
        let lw = c.draw_text(
            sw_lbl,
            leg_x,
            sub_cy,
            6.3,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.88),
            &config.font,
            true,
            TextAlign::Right,
            false,
            None,
        );
        leg_x -= lw + 2.5;
        c.fill_rect(leg_x - 5.0, sub_cy - 2.5, 5.0, 5.0, (sw_col.0, sw_col.1, sw_col.2, 0.96));
        leg_x -= 9.5;
    }

    if let Some(b) = map_stats_badge.filter(|_| card_w < 300.0) {
        let is_killer = b.contains('K');
        let col = if is_killer { ET_BLOOD } else { ET_GOOD };
        let prefix = format!("{} · ", realm.short_name);
        let pw = c.draw_text(
            &prefix,
            rx + 12.5,
            sub_cy,
            7.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.94),
            &config.font,
            false,
            TextAlign::Left,
            map_alpha < 0.35,
            Some(((leg_x - (rx + 14.0)) * 0.55).max(36.0)),
        );
        c.draw_text(
            b,
            rx + 12.5 + pw,
            sub_cy,
            7.0,
            (col.0, col.1, col.2, 0.98),
            &config.font,
            true,
            TextAlign::Left,
            map_alpha < 0.35,
            Some((leg_x - (rx + 14.0 + pw)).max(36.0)),
        );
    } else {
        let sub_text = if snap.orientation.is_empty() {
            realm.short_name.clone()
        } else {
            format!("{} · {}", realm.short_name, snap.orientation)
        };
        c.draw_text(
            &sub_text,
            rx + 12.5,
            sub_cy,
            7.1,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.94),
            &config.font,
            false,
            TextAlign::Left,
            map_alpha < 0.35,
            Some((leg_x - (rx + 14.0)).max(40.0)),
        );
    }

    if map_alpha > 0.05 {
        c.stroke_line(
            0.5,
            ry + rh,
            card_w - 0.5,
            ry + rh,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, (map_alpha + 0.25).min(0.95)),
            1.0,
            LineCap::Butt,
        );
    }
}

fn gate_wall_vectors(outline: &[(f64, f64)], gx: f64, gy: f64) -> (f32, f32, f32, f32) {
    let n = outline.len();
    if n < 3 {
        return (0.0, 1.0, -1.0, 0.0);
    }
    let mut signed_area2 = 0.0;
    for i in 0..n {
        let (x1, y1) = outline[i];
        let (x2, y2) = outline[(i + 1) % n];
        signed_area2 += x1 * y2 - x2 * y1;
    }
    let cw = signed_area2 >= 0.0;

    let mut best_d = 1e9_f64;
    let mut tx = 0.0;
    let mut ty = 1.0;
    for i in 0..n {
        let (ax, ay) = outline[i];
        let (bx, by) = outline[(i + 1) % n];
        let (dx, dy) = (bx - ax, by - ay);
        let l2 = dx * dx + dy * dy;
        if l2 < 1e-10 {
            continue;
        }
        let t = (((gx - ax) * dx + (gy - ay) * dy) / l2).clamp(0.0, 1.0);
        let dist = (gx - (ax + t * dx)).hypot(gy - (ay + t * dy));
        if dist < best_d {
            best_d = dist;
            let seg_l = l2.sqrt();
            tx = dx / seg_l;
            ty = dy / seg_l;
        }
    }
    let (nx, ny) = if cw { (ty, -tx) } else { (-ty, tx) };
    (tx as f32, ty as f32, nx as f32, ny as f32)
}

fn draw_gate_tick(
    c: &mut Canvas<'_>,
    outline: &[(f64, f64)],
    st: &StructureDef,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
) {
    let (gnx, gny) = if let Some((px, py)) = st.pos {
        (px, py)
    } else if let Some((rx, ry, rw, rh)) = st.rect {
        (rx + rw / 2.0, ry + rh / 2.0)
    } else {
        return;
    };

    let (tx, ty, nx, ny) = gate_wall_vectors(outline, gnx, gny);
    let px = ax + gnx as f32 * aw + nx * 0.9;
    let py = ay + gny as f32 * ah + ny * 0.9;
    let half_len = if aw >= 165.0 { 5.2 } else { 4.4 };

    c.stroke_line(
        px - tx * (half_len + 1.1),
        py - ty * (half_len + 1.1),
        px + tx * (half_len + 1.1),
        py + ty * (half_len + 1.1),
        (ET_BG.0, ET_BG.1, ET_BG.2, 0.98),
        5.0,
        LineCap::Butt,
    );
    c.stroke_line(
        px - tx * half_len,
        py - ty * half_len,
        px + tx * half_len,
        py + ty * half_len,
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.98),
        3.0,
        LineCap::Butt,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_floor_dial(
    c: &mut Canvas<'_>,
    floor: &MapFloorDef,
    box_r: Rect,
    show_floor_tag: bool,
    display_mode: &str,
    map_alpha: f32,
    config: &Config,
) {
    let (bx, by, bw, bh) = (box_r.x as f32, box_r.y as f32, box_r.w as f32, box_r.h as f32);
    let frameless = matches!(display_mode, "clock" | "minimal" | "zen");
    let zen = display_mode == "zen";
    let clock_alpha = (config.map_clock_alpha as f32).clamp(0.0, 1.0);
    if !frameless && map_alpha > 0.02 {
        c.fill_and_stroke_rect(
            bx,
            by,
            bw,
            bh,
            (ET_BG.0, ET_BG.1, ET_BG.2, (map_alpha * 0.92).min(0.88)),
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, (map_alpha + 0.25).min(0.95)),
            1.0,
        );
    }

    let ring_pad = 10.0_f32;
    let arena_s = (bw.min(bh) - ring_pad * 2.0).max(40.0);
    let arena_x = bx + (bw - arena_s) / 2.0;
    let arena_y = by + (bh - arena_s) / 2.0;
    let cx = arena_x + arena_s / 2.0;
    let cy = arena_y + arena_s / 2.0;

    // 1. Clock dial (controlled independently by `map_clock_alpha`)
    if clock_alpha > 0.01 {
        let r_ring = arena_s / 2.0 + 3.2;
        let hours: &[i32] = if display_mode == "minimal" {
            &[12, 3, 6, 9]
        } else {
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]
        };
        for &hour in hours {
            let theta = (((hour % 12) as f32) * 30.0).to_radians();
            let dx = theta.sin();
            let dy = -theta.cos();
            let t = (r_ring / dx.abs().max(1e-5)).min(r_ring / dy.abs().max(1e-5));
            let hx = cx + dx * t;
            let hy = cy + dy * t;
            if hour == 12 {
                c.fill_rect(
                    hx - 8.5,
                    hy - 5.5,
                    17.0,
                    11.0,
                    (
                        ET_BG.0,
                        ET_BG.1,
                        ET_BG.2,
                        (if frameless { 0.72 } else { 0.45 }) * clock_alpha,
                    ),
                );
                c.fill_and_stroke_rect(
                    hx - 8.5,
                    hy - 5.5,
                    17.0,
                    11.0,
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.24 * clock_alpha),
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.94 * clock_alpha),
                    0.9,
                );
                c.draw_text(
                    "12",
                    hx,
                    hy + 0.1,
                    7.5,
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, clock_alpha),
                    &config.font,
                    true,
                    TextAlign::Center,
                    frameless && clock_alpha > 0.35,
                    None,
                );
            } else {
                let col = if frameless { ET_TEXT_BRIGHT } else { ET_TEXT_DIM };
                c.draw_text(
                    &hour.to_string(),
                    hx,
                    hy + 0.1,
                    6.8,
                    (col.0, col.1, col.2, 0.96 * clock_alpha),
                    &config.font,
                    matches!(hour, 3 | 6 | 9),
                    TextAlign::Center,
                    (frameless || map_alpha < 0.35) && clock_alpha > 0.35,
                    None,
                );
            }
        }
    }

    // 2. Perimeter polygon + quadrant crosshairs
    if floor.outline.len() >= 3 {
        let pts: Vec<(f32, f32)> = floor
            .outline
            .iter()
            .map(|&(ox, oy)| (arena_x + ox as f32 * arena_s, arena_y + oy as f32 * arena_s))
            .collect();
        let floor_fill_a = match display_mode {
            "zen" => (map_alpha * 0.42).clamp(0.0, 0.48),
            "minimal" => (map_alpha * 0.50).clamp(0.08, 0.55),
            "clock" => (map_alpha * 0.72).clamp(0.14, 0.76),
            _ => (map_alpha * 0.94).clamp(0.16, 0.94),
        };
        if floor_fill_a > 0.01 {
            c.fill_polygon(&pts, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, floor_fill_a));
        }

        // Subtle dashed quadrant lines bounded to outline bbox
        let min_x = pts.iter().map(|p| p.0).fold(f32::INFINITY, f32::min);
        let max_x = pts.iter().map(|p| p.0).fold(f32::NEG_INFINITY, f32::max);
        let min_y = pts.iter().map(|p| p.1).fold(f32::INFINITY, f32::min);
        let max_y = pts.iter().map(|p| p.1).fold(f32::NEG_INFINITY, f32::max);
        let grid_col = (
            ET_BORDER_STRONG.0,
            ET_BORDER_STRONG.1,
            ET_BORDER_STRONG.2,
            (if frameless { 0.42 } else { 0.55 }) * map_alpha.max(0.25),
        );
        c.stroke_line_dashed(cx, min_y, cx, max_y, grid_col, 0.8, &[2.5, 3.5]);
        c.stroke_line_dashed(min_x, cy, max_x, cy, grid_col, 0.8, &[2.5, 3.5]);

        let stroke_col = if frameless {
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, (0.35 + map_alpha * 0.55).min(0.88))
        } else {
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.95)
        };
        c.stroke_polygon(&pts, stroke_col, if frameless { 1.5 } else { 1.45 }, LineJoin::Miter);
    }

    if show_floor_tag && !floor.label.is_empty() {
        let upper = floor.label.to_uppercase();
        let (tw, _) = c.measure_text(&upper, 6.4, &config.font, true);
        let tag_w = tw + 8.0;
        let tag_x = bx + 2.0;
        let tag_y = by + 2.0;
        c.fill_and_stroke_rect(
            tag_x,
            tag_y,
            tag_w,
            12.0,
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, map_alpha.max(0.55)),
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.80),
            0.8,
        );
        c.fill_rect(tag_x, tag_y + 10.4, tag_w, 1.6, (ET_LEARN.0, ET_LEARN.1, ET_LEARN.2, 0.95));
        c.draw_text(&upper, tag_x + tag_w / 2.0, tag_y + 5.8, 6.4, (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.96), &config.font, true, TextAlign::Center, false, None);
    }

    // 3. Structures & gates (Zen mode shows ONLY Main Building + Killer Shack!)
    let mut used_callouts = HashSet::new();
    let mut placed_pills: Vec<(f32, f32, f32, f32)> = Vec::new();
    for st in floor.structures.iter().filter(|s| {
        if zen {
            matches!(s.kind.as_str(), "main" | "shack")
        } else {
            s.kind != "gate"
        }
    }) {
        draw_structure(
            c,
            st,
            &floor.callouts,
            &mut used_callouts,
            &mut placed_pills,
            arena_x,
            arena_y,
            arena_s,
            arena_s,
            &config.font,
        );
    }
    if !zen {
        for st in floor.structures.iter().filter(|s| s.kind == "gate") {
            draw_gate_tick(c, &floor.outline, st, arena_x, arena_y, arena_s, arena_s);
        }
    }

    // 4. Compact badges & text landmark pins
    for (idx, co) in floor.callouts.iter().enumerate() {
        if matches!(co.role.as_str(), "main" | "shack") && !used_callouts.contains(&idx) {
            draw_compact_role_pin(c, co, arena_x, arena_y, arena_s, arena_s, &mut placed_pills, &config.font);
        }
    }
    if !matches!(display_mode, "minimal" | "zen") {
        for co in &floor.callouts {
            if matches!(co.role.as_str(), "landmark" | "stairs") {
                draw_callout_pin(c, co, arena_x, arena_y, arena_s, arena_s, &mut placed_pills, &config.font);
            }
        }
    }
}

fn take_nearest_callout<'a>(
    callouts: &'a [CalloutDef],
    role: &str,
    point: (f64, f64),
    used: &mut HashSet<usize>,
    max_dist: f64,
) -> Option<&'a CalloutDef> {
    let mut best_idx = None;
    let mut best_d = max_dist;
    for (idx, co) in callouts.iter().enumerate() {
        if co.role != role || used.contains(&idx) {
            continue;
        }
        let d = (co.x - point.0).hypot(co.y - point.1);
        if d < best_d {
            best_d = d;
            best_idx = Some(idx);
        }
    }
    if let Some(i) = best_idx {
        used.insert(i);
        Some(&callouts[i])
    } else {
        None
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_structure(
    c: &mut Canvas<'_>,
    st: &StructureDef,
    callouts: &[CalloutDef],
    used: &mut HashSet<usize>,
    placed_pills: &mut Vec<(f32, f32, f32, f32)>,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    font: &str,
) {
    let Some((srx, sry, srw, srh)) = st.rect else {
        return;
    };
    let rx = ax + srx as f32 * aw;
    let ry = ay + sry as f32 * ah;
    let rw = (srw as f32 * aw).max(8.0);
    let rh = (srh as f32 * ah).max(8.0);
    let scx = srx + srw / 2.0;
    let scy = sry + srh / 2.0;

    let matched_clock = if matches!(st.kind.as_str(), "main" | "shack") {
        take_nearest_callout(callouts, &st.kind, (scx, scy), used, 0.32).map(|co| co.clock)
    } else {
        None
    };

    if st.kind == "main" {
        c.fill_and_stroke_rect(
            rx,
            ry,
            rw,
            rh,
            (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 0.94),
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.95),
            1.35,
        );
        if let Some(clk) = matched_clock {
            placed_pills.push((rx + rw / 2.0 - 7.5, ry + rh / 2.0 - 5.5, 15.0, 11.0));
            c.draw_text(
                &clk.to_string(),
                rx + rw / 2.0,
                ry + rh / 2.0 + 0.1,
                7.2,
                (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.98),
                font,
                true,
                TextAlign::Center,
                false,
                None,
            );
        }
    } else if st.kind == "shack" {
        c.fill_and_stroke_rect(
            rx,
            ry,
            rw,
            rh,
            (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.18),
            (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.94),
            1.3,
        );
        if !st.window.is_empty() {
            draw_wall_marker(c, rx, ry, rw, rh, &st.window, true);
        }
        if !st.pallet.is_empty() {
            draw_wall_marker(c, rx, ry, rw, rh, &st.pallet, false);
        }
        if let Some(clk) = matched_clock {
            if rw >= 14.0 && rh >= 11.0 {
                placed_pills.push((rx + rw / 2.0 - 7.0, ry + rh / 2.0 - 5.0, 14.0, 10.0));
                c.draw_text(
                    &clk.to_string(),
                    rx + rw / 2.0,
                    ry + rh / 2.0 + 0.1,
                    6.5,
                    (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.98),
                    font,
                    true,
                    TextAlign::Center,
                    false,
                    None,
                );
            }
        }
    } else {
        c.fill_rect(rx, ry, rw, rh, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 0.86));
        let bcol = (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.75);
        if st.kind == "courtyard" {
            c.stroke_rect_dashed(rx, ry, rw, rh, bcol, 1.0, &[3.0, 2.5]);
        } else {
            c.stroke_rect(rx, ry, rw, rh, bcol, 1.0);
        }
        let has_center = callouts
            .iter()
            .any(|co| (co.x - scx).hypot(co.y - scy) < 0.18);
        if !has_center && !st.label.is_empty() && rw >= 26.0 {
            c.draw_text(
                &st.label,
                rx + rw / 2.0,
                ry + rh / 2.0,
                6.2,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.88),
                font,
                true,
                TextAlign::Center,
                false,
                Some(rw - 3.0),
            );
        }
    }
}

fn draw_wall_marker(
    c: &mut Canvas<'_>,
    rx: f32,
    ry: f32,
    rw: f32,
    rh: f32,
    edge: &str,
    is_window: bool,
) {
    let side = edge.trim().to_uppercase();
    let Some(first) = side.chars().next() else {
        return;
    };
    let span = if is_window { 0.44 } else { 0.40 };
    let (x0, y0, x1, y1, nx, ny) = match first {
        'N' | 'S' => {
            let seg = (rw * span).max(5.0);
            let x0 = rx + (rw - seg) / 2.0;
            let y0 = if first == 'N' { ry } else { ry + rh };
            (x0, y0, x0 + seg, y0, 0.0_f32, if first == 'N' { -1.0 } else { 1.0 })
        }
        'W' | 'E' => {
            let seg = (rh * span).max(5.0);
            let x0 = if first == 'W' { rx } else { rx + rw };
            let y0 = ry + (rh - seg) / 2.0;
            (x0, y0, x0, y0 + seg, if first == 'W' { -1.0 } else { 1.0 }, 0.0_f32)
        }
        _ => return,
    };

    c.stroke_line(x0, y0, x1, y1, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.98), 3.6, LineCap::Butt);
    if is_window {
        c.stroke_line(x0, y0, x1, y1, (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98), 2.2, LineCap::Round);
    } else {
        let col = (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.98);
        c.stroke_line(x0 - nx * 1.6, y0 - ny * 1.6, x1 + nx * 2.2, y1 + ny * 2.2, col, 1.9, LineCap::Round);
        c.fill_circle(x0, y0, 1.3, col);
        c.fill_circle(x1, y1, 1.3, col);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_compact_role_pin(
    c: &mut Canvas<'_>,
    co: &CalloutDef,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    placed_pills: &mut Vec<(f32, f32, f32, f32)>,
    font: &str,
) {
    let px = ax + co.x as f32 * aw;
    let py = ay + co.y as f32 * ah;
    let rgb = role_rgb(&co.role);
    let txt = co.clock.to_string();
    let bw = if txt.len() >= 2 { 14.0 } else { 11.5 };
    let bh = 11.5;
    let bx = px - bw / 2.0;
    let by = py - bh / 2.0;
    placed_pills.push((bx, by, bw, bh));
    c.fill_rect(bx, by, bw, bh, (ET_BG.0, ET_BG.1, ET_BG.2, 0.96));
    c.fill_and_stroke_rect(bx, by, bw, bh, (rgb.0, rgb.1, rgb.2, 0.22), (rgb.0, rgb.1, rgb.2, 0.95), 1.15);
    c.draw_text(&txt, px, py + 0.1, 6.5, (rgb.0, rgb.1, rgb.2, 1.0), font, true, TextAlign::Center, false, None);
}

#[allow(clippy::too_many_arguments)]
fn draw_callout_pin(
    c: &mut Canvas<'_>,
    co: &CalloutDef,
    ax: f32,
    ay: f32,
    aw: f32,
    ah: f32,
    placed_pills: &mut Vec<(f32, f32, f32, f32)>,
    font: &str,
) {
    let px = ax + co.x as f32 * aw;
    let py = ay + co.y as f32 * ah;
    let stroke_rgb = if co.role == "landmark" {
        ET_BORDER_STRONG
    } else {
        role_rgb(&co.role)
    };
    let short_in = if co.short.is_empty() { &co.label } else { &co.short };
    let clean_short = format_callout_pin_text(co.clock, short_in);
    let full_label = match clean_short.split_once(' ') {
        Some((h, rest)) => format!("{h} · {rest}"),
        None => clean_short,
    };

    let font_sz = if aw < 170.0 { 6.5 } else { 6.8 };
    let (tw, th) = c.measure_text(&full_label, font_sz, font, true);
    let pw = (aw - 4.0).min(tw + 8.0);
    let ph = (th + 2.6).max(11.5);

    let bx = (px - pw / 2.0).clamp(ax + 1.5, ax + aw - pw - 1.5);
    let mut by = (py - ph / 2.0).clamp(ay + 1.5, ay + ah - ph - 1.5);

    for &(ox, oy, ow, oh) in placed_pills.iter() {
        if bx < ox + ow + 1.0 && bx + pw + 1.0 > ox && by < oy + oh + 1.0 && by + ph + 1.0 > oy {
            let down_y = oy + oh + 1.5;
            let up_y = oy - ph - 1.5;
            if down_y + ph <= ay + ah - 1.0 {
                by = down_y;
            } else if up_y >= ay + 1.0 {
                by = up_y;
            }
        }
    }
    placed_pills.push((bx, by, pw, ph));

    let pcx = bx + pw / 2.0;
    let pcy = by + ph / 2.0;
    if (pcx - px).hypot(pcy - py) > 5.5 {
        c.stroke_line(px, py, pcx, pcy, (stroke_rgb.0, stroke_rgb.1, stroke_rgb.2, 0.72), 0.85, LineCap::Butt);
        c.fill_rect(px - 1.4, py - 1.4, 2.8, 2.8, (stroke_rgb.0, stroke_rgb.1, stroke_rgb.2, 0.72));
    }

    c.fill_and_stroke_rect(
        bx,
        by,
        pw,
        ph,
        (ET_BG.0, ET_BG.1, ET_BG.2, 0.94),
        (stroke_rgb.0, stroke_rgb.1, stroke_rgb.2, if co.role != "landmark" { 0.88 } else { 0.72 }),
        0.95,
    );
    if co.role != "landmark" {
        c.fill_rect(bx, by, 1.8, ph, (stroke_rgb.0, stroke_rgb.1, stroke_rgb.2, 0.96));
    }
    c.draw_text(
        &full_label,
        bx + pw / 2.0,
        pcy + 0.1,
        font_sz,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.97),
        font,
        true,
        TextAlign::Center,
        false,
        Some((pw - 5.0).max(16.0)),
    );
}

fn draw_picker(
    c: &mut Canvas<'_>,
    snap: &MapCalloutSnapshot,
    layout: &MapCalloutLayout,
    inv: f64,
    config: &Config,
) {
    let Some(raw_in) = layout.picker_input_rect else {
        return;
    };
    let r = raw_in.scaled(inv);
    let (ix, iy, iw, ih) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);

    c.fill_and_stroke_rect(
        ix,
        iy,
        iw,
        ih,
        (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 0.97),
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.88),
        1.0,
    );

    let (qtxt, qcol, qbold) = if snap.picker_query.is_empty() {
        (
            "▸ Type map or realm…".to_string(),
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.88),
            false,
        )
    } else {
        (
            format!("▸ {}_", snap.picker_query),
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98),
            true,
        )
    };
    c.draw_text(&qtxt, ix + 7.0, iy + ih / 2.0 - 0.5, 7.8, qcol, &config.font, qbold, TextAlign::Left, false, Some(iw - 64.0));
    c.draw_text("1–5 · ESC", ix + iw - 6.5, iy + ih / 2.0 - 0.5, 6.7, (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.85), &config.font, true, TextAlign::Right, false, None);

    let frac = (snap.picker_remaining / snap.picker_timeout.max(0.1)).clamp(0.0, 1.0) as f32;
    if frac > 0.01 {
        c.fill_rect(ix, iy + ih - 2.0, iw * frac, 2.0, (ET_LEARN.0, ET_LEARN.1, ET_LEARN.2, 0.95));
    }

    if snap.picker_items.is_empty() {
        if let Some(raw_r0) = layout.picker_row_rects.first() {
            let r0 = raw_r0.scaled(inv);
            c.fill_and_stroke_rect(
                r0.x as f32,
                r0.y as f32,
                r0.w as f32,
                r0.h as f32,
                (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.94),
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.92),
                0.85,
            );
            c.draw_text(
                "No matching maps",
                r0.x as f32 + 6.0,
                (r0.y + r0.h / 2.0) as f32,
                7.3,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.88),
                &config.font,
                false,
                TextAlign::Left,
                false,
                None,
            );
        }
        return;
    }

    for (idx, (item, raw_rr)) in snap
        .picker_items
        .iter()
        .zip(layout.picker_row_rects.iter())
        .enumerate()
    {
        let rr = raw_rr.scaled(inv);
        let (rx, ry, rw, rh) = (rr.x as f32, rr.y as f32, rr.w as f32, rr.h as f32);
        let is_top = idx == 0;
        let bg = if is_top {
            (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 0.95)
        } else {
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.90)
        };
        c.fill_and_stroke_rect(rx, ry, rw, rh, bg, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.92), 0.85);
        if is_top {
            c.fill_rect(rx, ry, 2.2, rh, (ET_LEARN.0, ET_LEARN.1, ET_LEARN.2, 0.98));
        }
        let row_text = format!("[{}] {} · {}", idx + 1, item.map_name, item.realm_short);
        let fg = if is_top {
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.98)
        } else {
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 0.90)
        };
        c.draw_text(&row_text, rx + 6.5, ry + rh / 2.0 + 0.1, 7.3, fg, &config.font, is_top, TextAlign::Left, false, Some(rw - 12.0));
    }
}
