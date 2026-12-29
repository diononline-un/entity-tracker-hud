//! Shared 16:9 Live-Verschieber drag-and-drop monitor canvas & hit-testing (1:1 parity with settings_canvas.py).

use std::collections::HashMap;

use et_core::colors::{
    parse_hex_default, Rgb, ET_AMBER, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_LEARN,
    ET_PANEL_2, ET_SURVIVOR, ET_TEXT_BRIGHT, ET_TEXT_DIM, ET_TRACKER,
};
use et_core::config::Config;
use et_core::position::{anchor_origin, origin_to_ratios, resolve_origin, ANCHORS};
use tiny_skia::LineCap;

use crate::canvas::{Canvas, TextAlign};

pub const WINDOW_WIDTH: u32 = 1140;
pub const WINDOW_HEIGHT: u32 = 760;
pub const CANVAS_WIDTH: u32 = 592;
pub const SNAP_EDGE_MARGIN_PX: i32 = 16;
pub const SNAP_RADIUS_CANVAS_PX: f64 = 11.0;
pub const RESIZE_HANDLE_HIT_PX: f64 = 12.0;

pub const OVERLAY_ITEMS: &[(&str, &str, Rgb)] = &[
    ("input", "Input", ET_TEXT_BRIGHT),
    ("history", "Form", ET_SURVIVOR),
    ("stats", "Stats", ET_AMBER),
    ("chase", "Chase", ET_TRACKER),
    ("record", "REC", ET_BLOOD),
    ("map", "Map", ET_LEARN),
    ("moonwalk", "Moon", et_core::colors::ET_GOOD),
];

pub const SWATCHES: &[&str] = &[
    "#ff334b",
    "#4fd08a",
    "#7fb2ff",
    "#f0b243",
    "#b58cff",
    "#2ccfb8",
    "#38c8e8",
    "#c6e04a",
    "#e6dcc3",
    "#f7f7f9",
];

pub fn item_enabled(config: &Config, item_id: &str) -> bool {
    match item_id {
        "input" => config.show_input,
        "history" => config.show_history,
        "stats" => config.show_stats,
        "chase" => config.show_chase,
        "record" => config.show_recording,
        "map" => config.show_map,
        "moonwalk" => config.show_moonwalk,
        _ => true,
    }
}

pub fn set_item_enabled(config: &mut Config, item_id: &str, enabled: bool) {
    match item_id {
        "input" => config.show_input = enabled,
        "history" => config.show_history = enabled,
        "stats" => config.show_stats = enabled,
        "chase" => config.show_chase = enabled,
        "record" => config.show_recording = enabled,
        "map" => config.show_map = enabled,
        "moonwalk" => config.show_moonwalk = enabled,
        _ => {}
    }
}

pub fn get_item_scale(config: &Config, item_id: &str) -> f64 {
    match item_id {
        "history" => config.history_scale,
        "stats" => config.stats_scale,
        "chase" => config.chase_scale,
        "record" => config.record_scale,
        "map" => config.map_scale,
        "moonwalk" => config.moonwalk_scale,
        _ => config.scale,
    }
}

pub fn set_item_scale(config: &mut Config, item_id: &str, value: f64) -> &'static str {
    let v = (value * 100.0).round_ties_even() / 100.0;
    match item_id {
        "history" => {
            config.history_scale = v;
            "history_scale"
        }
        "stats" => {
            config.stats_scale = v;
            "stats_scale"
        }
        "chase" => {
            config.chase_scale = v;
            "chase_scale"
        }
        "record" => {
            config.record_scale = v;
            "record_scale"
        }
        "map" => {
            config.map_scale = v;
            "map_scale"
        }
        "moonwalk" => {
            config.moonwalk_scale = v;
            "moonwalk_scale"
        }
        _ => {
            config.scale = v;
            "scale"
        }
    }
}

pub fn item_origin(
    config: &Config,
    item_id: &str,
    mon_w: i32,
    mon_h: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    let (mw, mh, ww, wh) = (mon_w as f64, mon_h as f64, win_w as f64, win_h as f64);
    match item_id {
        "input" => resolve_origin(&config.anchor, mw, mh, ww, wh, config.margin, config.pos_x, config.pos_y),
        "history" => resolve_origin(
            &config.history_anchor,
            mw,
            mh,
            ww,
            wh,
            config.history_margin,
            config.history_pos_x,
            config.history_pos_y,
        ),
        "stats" => resolve_origin(
            &config.stats_anchor,
            mw,
            mh,
            ww,
            wh,
            config.stats_margin,
            config.stats_pos_x,
            config.stats_pos_y,
        ),
        "chase" => resolve_origin(
            &config.chase_anchor,
            mw,
            mh,
            ww,
            wh,
            config.chase_margin,
            config.chase_pos_x,
            config.chase_pos_y,
        ),
        "map" => resolve_origin(
            &config.map_anchor,
            mw,
            mh,
            ww,
            wh,
            config.map_margin,
            config.map_pos_x,
            config.map_pos_y,
        ),
        "moonwalk" => resolve_origin(
            &config.moonwalk_anchor,
            mw,
            mh,
            ww,
            wh,
            config.moonwalk_margin,
            config.moonwalk_pos_x,
            config.moonwalk_pos_y,
        ),
        _ => resolve_origin(
            &config.record_anchor,
            mw,
            mh,
            ww,
            wh,
            config.record_margin,
            config.record_pos_x,
            config.record_pos_y,
        ),
    }
}

pub fn set_item_ratios(config: &mut Config, item_id: &str, rx: f64, ry: f64) {
    match item_id {
        "input" => {
            config.pos_x = Some(rx);
            config.pos_y = Some(ry);
        }
        "history" => {
            config.history_pos_x = Some(rx);
            config.history_pos_y = Some(ry);
        }
        "stats" => {
            config.stats_pos_x = Some(rx);
            config.stats_pos_y = Some(ry);
        }
        "chase" => {
            config.chase_pos_x = Some(rx);
            config.chase_pos_y = Some(ry);
        }
        "record" => {
            config.record_pos_x = Some(rx);
            config.record_pos_y = Some(ry);
        }
        "map" => {
            config.map_pos_x = Some(rx);
            config.map_pos_y = Some(ry);
        }
        "moonwalk" => {
            config.moonwalk_pos_x = Some(rx);
            config.moonwalk_pos_y = Some(ry);
        }
        _ => {}
    }
}

pub fn canvas_height_for_monitor(mon_w: i32, mon_h: i32, canvas_w: u32) -> u32 {
    let aspect = mon_h as f64 / (mon_w.max(1) as f64);
    let max_h = if canvas_w <= 600 { 332 } else { 420 };
    ((canvas_w as f64 * aspect).round_ties_even() as u32).clamp(204, max_h)
}

/// Compute exact real pixel dimensions for all 7 HUD overlays directly from the layout builders
/// so the Live-Verschieber canvas always shows true monitor-proportional sizes (even when disabled).
pub fn estimate_overlay_dims(config: &Config) -> HashMap<&'static str, (i32, i32)> {
    use et_core::history::demo_cells;
    use et_core::layout::{
        build_chase_layout, build_gamepad_layout, build_history_layout, build_kbm_layout,
        build_map_layout, build_moonwalk_layout, build_record_layout, build_stats_layout_custom,
    };

    let mut dims = HashMap::with_capacity(7);

    let in_eff = config.effective_scale(config.scale);
    let (in_w, in_h) = match config.input_mode.as_str() {
        "xbox" => {
            let l = build_gamepad_layout("xbox", in_eff);
            (l.window_width, l.window_height)
        }
        "playstation" => {
            let l = build_gamepad_layout("playstation", in_eff);
            (l.window_width, l.window_height)
        }
        _ => {
            let l = build_kbm_layout(
                in_eff,
                config.show_numbers,
                config.show_mouse,
                config.show_mouse_buttons,
                config.show_m4,
                config.show_m5,
                config.show_scroll,
                config.show_extra_keys,
            );
            (l.window_width, l.window_height)
        }
    };
    dims.insert("input", (in_w.round() as i32, in_h.round() as i32));

    let hist_cells = demo_cells(config.history_limit as usize, &config.history_role);
    let h_lay = build_history_layout(
        &hist_cells,
        config.effective_scale(config.history_scale),
        config.history_header,
    );
    dims.insert(
        "history",
        (h_lay.window_width.round() as i32, h_lay.window_height.round() as i32),
    );

    let s_lay = build_stats_layout_custom(
        config.stats_show_overall,
        config.stats_show_survivor,
        config.stats_show_killer,
        config.stats_show_session,
        config.stats_show_recent_survivor,
        config.stats_show_recent_killer,
        config.stats_show_matchups,
        config.effective_scale(config.stats_scale),
    );
    dims.insert(
        "stats",
        (s_lay.window_width.round() as i32, s_lay.window_height.round() as i32),
    );

    let c_lay = build_chase_layout(
        (config.chase_limit as usize).min(4),
        config.effective_scale(config.chase_scale),
        config.chase_stats,
    );
    dims.insert(
        "chase",
        (c_lay.window_width.round() as i32, c_lay.window_height.round() as i32),
    );

    let r_lay = build_record_layout(config.effective_scale(config.record_scale), false);
    dims.insert(
        "record",
        (r_lay.window_width.round() as i32, r_lay.window_height.round() as i32),
    );

    let m_lay = build_map_layout(
        "active",
        1,
        false,
        config.effective_scale(config.map_scale),
        5,
        &config.map_display_mode,
    );
    dims.insert(
        "map",
        (m_lay.window_width.round() as i32, m_lay.window_height.round() as i32),
    );

    let mw_lay = build_moonwalk_layout(config.effective_scale(config.moonwalk_scale));
    dims.insert(
        "moonwalk",
        (mw_lay.window_width.round() as i32, mw_lay.window_height.round() as i32),
    );

    dims
}

pub fn snap_points_canvas(cw: f64, ch: f64) -> Vec<(&'static str, f64, f64)> {
    let pad = 12.0;
    let xs = [pad, cw / 2.0, cw - pad];
    let ys = [pad, ch / 2.0, ch - pad];
    ANCHORS
        .iter()
        .enumerate()
        .map(|(i, &a)| (a, xs[i % 3], ys[i / 3]))
        .collect()
}

pub fn canvas_box_for_item(
    config: &Config,
    item_id: &str,
    cw: f64,
    ch: f64,
    mon_w: i32,
    mon_h: i32,
    dims: &HashMap<&'static str, (i32, i32)>,
) -> (f64, f64, f64, f64) {
    let (win_w, win_h) = dims.get(item_id).copied().unwrap_or((240, 100));
    let (ox, oy) = item_origin(config, item_id, mon_w, mon_h, win_w, win_h);
    let sx = cw / (mon_w.max(1) as f64);
    let sy = ch / (mon_h.max(1) as f64);
    // Preserve true monitor-proportional dimensions (only guard tiny visibility minimum).
    let bw = (win_w as f64 * sx).max(16.0).min(cw);
    let bh = (win_h as f64 * sy).max(12.0).min(ch);
    let bx = (ox as f64 * sx).clamp(0.0, (cw - bw).max(0.0));
    let by = (oy as f64 * sy).clamp(0.0, (ch - bh).max(0.0));
    (bx, by, bw, bh)
}

/// Hit-test the bottom-right direct-resize handle of an overlay box on the canvas.
#[allow(clippy::too_many_arguments)]
pub fn hit_test_canvas_resize_handle(
    config: &Config,
    x: f64,
    y: f64,
    cw: f64,
    ch: f64,
    mon_w: i32,
    mon_h: i32,
    dims: &HashMap<&'static str, (i32, i32)>,
    selected_item: &str,
) -> Option<&'static str> {
    let mut order: Vec<&'static str> = Vec::with_capacity(OVERLAY_ITEMS.len());
    if let Some(&(id, _, _)) = OVERLAY_ITEMS.iter().find(|it| it.0 == selected_item) {
        order.push(id);
    }
    for &(id, _, _) in OVERLAY_ITEMS.iter().rev() {
        if id != selected_item {
            order.push(id);
        }
    }
    let hs = RESIZE_HANDLE_HIT_PX;
    for item_id in order {
        let (bx, by, bw, bh) = canvas_box_for_item(config, item_id, cw, ch, mon_w, mon_h, dims);
        let hx0 = (bx + bw - hs).max(bx + bw * 0.55);
        let hy0 = (by + bh - hs).max(by + bh * 0.45);
        if x >= hx0 && x <= bx + bw + 3.0 && y >= hy0 && y <= by + bh + 3.0 {
            return Some(item_id);
        }
    }
    None
}

/// Convert a corner resize drag delta into a clamped `[0.6, 2.0]` scale multiplier.
pub fn compute_canvas_resize_scale(
    start_scale: f64,
    start_box_w: f64,
    start_box_h: f64,
    dx: f64,
    dy: f64,
    fine_step: bool,
) -> f64 {
    let rw = ((start_box_w + dx) / start_box_w.max(12.0)).max(0.2);
    let rh = ((start_box_h + dy) / start_box_h.max(10.0)).max(0.2);
    // Use dominant axis ratio (or diagonal average when dragging diagonally) for intuitive resizing.
    let ratio = if dx.abs() > dy.abs() * 1.6 {
        rw
    } else if dy.abs() > dx.abs() * 1.6 {
        rh
    } else {
        (rw + rh) * 0.5
    };
    let raw = (start_scale * ratio).clamp(0.6, 2.0);
    let step = if fine_step { 0.01 } else { 0.05 };
    let snapped = ((raw / step).round() * step).clamp(0.6, 2.0);
    (snapped * 100.0).round_ties_even() / 100.0
}

#[allow(clippy::too_many_arguments)]
pub fn hit_test_canvas_item(
    config: &Config,
    x: f64,
    y: f64,
    cw: f64,
    ch: f64,
    mon_w: i32,
    mon_h: i32,
    dims: &HashMap<&'static str, (i32, i32)>,
    selected_item: &str,
) -> Option<&'static str> {
    let mut order: Vec<&'static str> = Vec::with_capacity(OVERLAY_ITEMS.len());
    if let Some(&(id, _, _)) = OVERLAY_ITEMS.iter().find(|it| it.0 == selected_item) {
        order.push(id);
    }
    for &(id, _, _) in OVERLAY_ITEMS.iter().rev() {
        if id != selected_item {
            order.push(id);
        }
    }
    for item_id in order {
        let (bx, by, bw, bh) = canvas_box_for_item(config, item_id, cw, ch, mon_w, mon_h, dims);
        if x >= bx && x <= bx + bw && y >= by && y <= by + bh {
            return Some(item_id);
        }
    }
    None
}

pub fn hit_test_canvas_snap(x: f64, y: f64, cw: f64, ch: f64) -> Option<&'static str> {
    for (anchor, px, py) in snap_points_canvas(cw, ch) {
        if (x - px).hypot(y - py) <= 10.5 {
            return Some(anchor);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
pub fn compute_canvas_drag_ratios(
    drag_start_origin: (f64, f64),
    offset_x: f64,
    offset_y: f64,
    cw: f64,
    ch: f64,
    mon_w: i32,
    mon_h: i32,
    win_w: i32,
    win_h: i32,
    shift_held: bool,
) -> (f64, f64) {
    let dx_mon = offset_x * (mon_w as f64 / cw.max(1.0));
    let dy_mon = offset_y * (mon_h as f64 / ch.max(1.0));
    let avail_w = ((mon_w - win_w) as f64).max(1.0);
    let avail_h = ((mon_h - win_h) as f64).max(1.0);
    let mut new_x = (drag_start_origin.0 + dx_mon).clamp(0.0, avail_w);
    let mut new_y = (drag_start_origin.1 + dy_mon).clamp(0.0, avail_h);

    if !shift_held {
        let sx = cw / (mon_w.max(1) as f64);
        let sy = ch / (mon_h.max(1) as f64);
        let mut best_dist = SNAP_RADIUS_CANVAS_PX;
        let mut snapped: Option<(f64, f64)> = None;
        for &anchor in ANCHORS {
            let (ax, ay) = anchor_origin(
                anchor,
                mon_w as f64,
                mon_h as f64,
                win_w as f64,
                win_h as f64,
                SNAP_EDGE_MARGIN_PX,
            );
            let dist = ((new_x - ax as f64) * sx).hypot((new_y - ay as f64) * sy);
            if dist <= best_dist {
                best_dist = dist;
                snapped = Some((ax as f64, ay as f64));
            }
        }
        if let Some((sx_p, sy_p)) = snapped {
            new_x = sx_p;
            new_y = sy_p;
        }
    }

    origin_to_ratios(
        new_x,
        new_y,
        mon_w as f64,
        mon_h as f64,
        win_w as f64,
        win_h as f64,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn draw_monitor_canvas(
    c: &mut Canvas<'_>,
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    config: &Config,
    mon_w: i32,
    mon_h: i32,
    dims: &HashMap<&'static str, (i32, i32)>,
    selected_item: &str,
    hover_item: Option<&str>,
    hover_snap: Option<&str>,
) {
    draw_monitor_canvas_ext(
        c,
        ox,
        oy,
        width,
        height,
        config,
        mon_w,
        mon_h,
        dims,
        selected_item,
        hover_item,
        hover_snap,
        None,
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_monitor_canvas_ext(
    c: &mut Canvas<'_>,
    ox: f32,
    oy: f32,
    width: f32,
    height: f32,
    config: &Config,
    mon_w: i32,
    mon_h: i32,
    dims: &HashMap<&'static str, (i32, i32)>,
    selected_item: &str,
    hover_item: Option<&str>,
    hover_snap: Option<&str>,
    hover_resize: Option<&str>,
) {
    c.with_clip(ox, oy, width, height, |cc| {
        cc.fill_rect(ox, oy, width, height, (ET_BG.0, ET_BG.1, ET_BG.2, 1.0));
        // Ambient blood glow top-right
        cc.fill_radial_glow(
            ox + width,
            oy + height,
            ox + width * 0.82,
            oy - height * 0.08,
            width * 0.65,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.11),
        );
        cc.stroke_rect(
            ox + 0.5,
            oy + 0.5,
            width - 1.0,
            height - 1.0,
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.72),
            1.0,
        );

        let grid_col = (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.80);
        for frac in [1.0_f32 / 3.0, 0.5, 2.0 / 3.0] {
            cc.stroke_line(ox + width * frac, oy + 4.0, ox + width * frac, oy + height - 4.0, grid_col, 0.8, LineCap::Butt);
            cc.stroke_line(ox + 4.0, oy + height * frac, ox + width - 4.0, oy + height * frac, grid_col, 0.8, LineCap::Butt);
        }

        cc.draw_text(
            &format!("{mon_w} × {mon_h}"),
            ox + width / 2.0,
            oy + height / 2.0 + 18.0,
            9.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.36),
            &config.font,
            false,
            TextAlign::Center,
            false,
            None,
        );

        for (anchor, px, py) in snap_points_canvas(width as f64, height as f64) {
            let hovered = hover_snap == Some(anchor);
            let r = if hovered { 4.6 } else { 3.2 };
            let cx = ox + px as f32;
            let cy = oy + py as f32;
            let col = if hovered {
                (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.98)
            } else {
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.48)
            };
            cc.fill_polygon(&[(cx, cy - r), (cx + r, cy), (cx, cy + r), (cx - r, cy)], col);
        }

        let mut ordered: Vec<(&'static str, &'static str, Rgb)> = OVERLAY_ITEMS
            .iter()
            .copied()
            .filter(|it| it.0 != selected_item)
            .collect();
        if let Some(&sel) = OVERLAY_ITEMS.iter().find(|it| it.0 == selected_item) {
            ordered.push(sel);
        }
        let accent_rgb = parse_hex_default(&config.accent);

        for (item_id, label_text, base_rgb) in ordered {
            let enabled = item_enabled(config, item_id);
            let selected = item_id == selected_item;
            let hovered = hover_item == Some(item_id);
            let (bx, by, bw, bh) =
                canvas_box_for_item(config, item_id, width as f64, height as f64, mon_w, mon_h, dims);
            let (rx, ry, rw, rh) = (ox + bx as f32, oy + by as f32, bw as f32, bh as f32);
            let rgb = if item_id == "input" { accent_rgb } else { base_rgb };

            let fill = if selected {
                (rgb.0, rgb.1, rgb.2, if enabled { 0.26 } else { 0.14 })
            } else {
                (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, if enabled { 0.90 } else { 0.48 })
            };
            cc.fill_rect(rx, ry, rw, rh, fill);

            let border_a = if selected {
                0.98
            } else if hovered {
                0.82
            } else if enabled {
                0.62
            } else {
                0.30
            };
            let bcol = (rgb.0, rgb.1, rgb.2, border_a);
            let lw = if selected { 1.6 } else { 1.0 };
            if !enabled {
                cc.stroke_rect_dashed(rx, ry, rw, rh, bcol, lw, &[3.0, 3.0]);
            } else {
                cc.stroke_rect(rx, ry, rw, rh, bcol, lw);
            }

            if selected {
                cc.fill_rect(rx, ry + rh - 2.0, rw, 2.0, (rgb.0, rgb.1, rgb.2, 0.98));
            }

            let shown_lbl = if item_id == "input" {
                match config.input_mode.as_str() {
                    "xbox" => "Xbox",
                    "playstation" => "PS",
                    _ => label_text,
                }
            } else {
                label_text
            };
            let tag = if enabled {
                shown_lbl.to_string()
            } else {
                format!("{shown_lbl} · off")
            };
            let fg_a = if enabled || selected { 0.98 } else { 0.50 };
            let show_dims_sub = selected && rh >= 30.0 && rw >= 58.0;
            let lbl_y = if show_dims_sub { ry + rh * 0.40 } else { ry + rh * 0.50 };
            cc.draw_text(
                &tag,
                rx + rw / 2.0,
                lbl_y,
                if rh < 18.0 { 7.5 } else { 8.5 },
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, fg_a),
                &config.font,
                selected,
                TextAlign::Center,
                false,
                Some((rw - 8.0).max(12.0)),
            );
            if show_dims_sub {
                let (pw, ph) = dims.get(item_id).copied().unwrap_or((0, 0));
                let eff = config.effective_scale(get_item_scale(config, item_id));
                cc.draw_text(
                    &format!("{pw}×{ph} · {eff:.2}×"),
                    rx + rw / 2.0,
                    ry + rh * 0.70,
                    7.2,
                    (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.92),
                    &config.font,
                    false,
                    TextAlign::Center,
                    false,
                    Some((rw - 10.0).max(12.0)),
                );
            }

            // Direct drag-resize grip handle on bottom-right corner of selected or hovered box
            if selected || hovered || hover_resize == Some(item_id) {
                let grip = 6.0_f32.min(rw * 0.35).min(rh * 0.45);
                let gx = rx + rw - grip;
                let gy = ry + rh - grip;
                let active_grip = hover_resize == Some(item_id);
                let gcol = if active_grip {
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0)
                } else if selected {
                    (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.95)
                } else {
                    (rgb.0, rgb.1, rgb.2, 0.85)
                };
                cc.fill_rect(gx, gy, grip, grip, gcol);
                cc.stroke_rect(
                    gx + 0.5,
                    gy + 0.5,
                    (grip - 1.0).max(1.0),
                    (grip - 1.0).max(1.0),
                    (ET_BG.0, ET_BG.1, ET_BG.2, 0.95),
                    1.0,
                );
            }
        }
    });
}
