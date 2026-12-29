//! Input HUD renderer (Keyboard + 5-Button Mouse Compass, Xbox Controller & PlayStation Controller).

use std::collections::HashMap;

use et_core::colors::{mix_rgba, on_accent_fg, parse_hex_default, with_alpha, Rgb, Rgba};
use et_core::config::Config;
use et_core::layout::{GamepadLayout, InputLayout, Layout, Rect, SHADOW};
use et_core::state::{Snapshot, GAMEPAD_BUTTONS};
use tiny_skia::{LineCap, LineJoin, Pixmap};

use crate::canvas::{Canvas, TextAlign, TextEngine};

const KEY_TEXT_SIZE: f32 = 9.6;
const WORD_TEXT_SIZE: f32 = 7.2;
const NUMBER_TEXT_SIZE: f32 = 7.6;
const BUTTON_TEXT_SIZE: f32 = 6.4;

pub struct InputAnimator {
    anim: HashMap<String, f32>,
    pub lt_anim: f32,
    pub rt_anim: f32,
    pub hover_close: bool,
}

impl Default for InputAnimator {
    fn default() -> Self {
        Self::new()
    }
}

impl InputAnimator {
    pub fn new() -> Self {
        Self {
            anim: HashMap::new(),
            lt_anim: 0.0,
            rt_anim: 0.0,
            hover_close: false,
        }
    }

    /// Advance key/button highlight easing and return `true` if any visible animation state changed.
    pub fn tick(&mut self, dt: f32, snap: &Snapshot, config: &Config, layout: &InputLayout) -> bool {
        let step = (dt * 30.0).min(1.0);
        let mut changed = false;
        let eps = 0.002_f32;
        match layout {
            InputLayout::Gamepad(_) => {
                for &name in GAMEPAD_BUTTONS {
                    let target = if snap.gamepad_active(name) { 1.0 } else { 0.0 };
                    let entry = self.anim.entry(name.to_string()).or_insert(0.0);
                    let prev = *entry;
                    let next = prev + (target - prev) * step;
                    *entry = if (next - target).abs() < eps { target } else { next };
                    if (*entry - prev).abs() > 1e-5 {
                        changed = true;
                    }
                }
                let lt_t = (snap.lt as f32).max(if snap.gamepad_buttons.contains("LT") { 1.0 } else { 0.0 });
                let rt_t = (snap.rt as f32).max(if snap.gamepad_buttons.contains("RT") { 1.0 } else { 0.0 });
                let prev_lt = self.lt_anim;
                let prev_rt = self.rt_anim;
                let n_lt = prev_lt + (lt_t - prev_lt) * step;
                let n_rt = prev_rt + (rt_t - prev_rt) * step;
                self.lt_anim = if (n_lt - lt_t).abs() < eps { lt_t } else { n_lt };
                self.rt_anim = if (n_rt - rt_t).abs() < eps { rt_t } else { n_rt };
                if (self.lt_anim - prev_lt).abs() > 1e-5
                    || (self.rt_anim - prev_rt).abs() > 1e-5
                    || snap.left_stick.0.abs() > 1e-3
                    || snap.left_stick.1.abs() > 1e-3
                    || snap.right_stick.0.abs() > 1e-3
                    || snap.right_stick.1.abs() > 1e-3
                {
                    changed = true;
                }
            }
            InputLayout::Kbm(kbm) => {
                for slot in kbm.keycaps.keys() {
                    let target_input = config.bound_key(slot);
                    let target = if snap.is_active(&target_input) { 1.0 } else { 0.0 };
                    let entry = self.anim.entry(slot.clone()).or_insert(0.0);
                    let prev = *entry;
                    let next = prev + (target - prev) * step;
                    *entry = if (next - target).abs() < eps { target } else { next };
                    if (*entry - prev).abs() > 1e-5 {
                        changed = true;
                    }
                }
                for btn in ["M1", "M2", "M3", "M4", "M5"] {
                    let target = if snap.is_active(btn) { 1.0 } else { 0.0 };
                    let entry = self.anim.entry(btn.to_string()).or_insert(0.0);
                    let prev = *entry;
                    let next = prev + (target - prev) * step;
                    *entry = if (next - target).abs() < eps { target } else { next };
                    if (*entry - prev).abs() > 1e-5 {
                        changed = true;
                    }
                }
                if snap.motion.0.abs() > 0.005 || snap.motion.1.abs() > 0.005 || snap.scroll != 0 {
                    changed = true;
                }
            }
        }
        changed
    }

    pub fn val(&self, key: &str) -> f32 {
        self.anim.get(key).copied().unwrap_or(0.0)
    }
}

pub fn render_input_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &Snapshot,
    config: &Config,
    layout: &InputLayout,
    anim: &InputAnimator,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    if !snap.visible {
        return;
    }
    let accent = parse_hex_default(&config.accent);
    let scale = layout.scale() as f32;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    let input_alpha = config.effective_alpha("input") as f32;
    match layout {
        InputLayout::Kbm(l) => {
            c.draw_glass_panel(
                (l.card_width / l.scale) as f32,
                (l.card_height / l.scale) as f32,
                input_alpha,
            );
            draw_kbm(&mut c, l, snap, config, anim, accent);
            draw_close(&mut c, l.close_button.scaled(1.0 / l.scale), anim.hover_close, accent);
        }
        InputLayout::Gamepad(g) => {
            c.draw_glass_panel(
                (g.card_width / g.scale) as f32,
                (g.card_height / g.scale) as f32,
                input_alpha,
            );
            draw_gamepad(&mut c, g, snap, config, anim, accent);
            draw_close(&mut c, g.close_button.scaled(1.0 / g.scale), anim.hover_close, accent);
        }
    }
}

fn draw_close(c: &mut Canvas<'_>, rect: Rect, hover: bool, accent: Rgb) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    if hover {
        c.fill_and_stroke_rect(
            rx - 3.0,
            ry - 3.0,
            rw + 6.0,
            rh + 6.0,
            (0.137, 0.137, 0.157, 0.92),
            (0.400, 0.400, 0.439, 0.85),
            0.8,
        );
    }
    let color = if hover {
        with_alpha(accent, 0.98)
    } else {
        (0.616, 0.616, 0.663, 0.72)
    };
    let pad = 3.2;
    c.stroke_line(rx + pad, ry + pad, rx + rw - pad, ry + rh - pad, color, 1.25, LineCap::Square);
    c.stroke_line(rx + rw - pad, ry + pad, rx + pad, ry + rh - pad, color, 1.25, LineCap::Square);
}

fn draw_kbm(
    c: &mut Canvas<'_>,
    layout: &Layout,
    snap: &Snapshot,
    config: &Config,
    anim: &InputAnimator,
    accent: Rgb,
) {
    let inv = 1.0 / layout.scale;
    let on_fg = with_alpha(on_accent_fg(accent), 0.98);

    for (slot, raw_rect) in &layout.keycaps {
        let r = raw_rect.scaled(inv);
        let a = anim.val(slot);
        let display_label = config.bound_key(slot);
        let is_number = display_label.len() == 1 && display_label.as_bytes()[0].is_ascii_digit();
        let base_text_alpha = if is_number { 0.68 } else { 0.92 };

        let fill = mix_rgba((0.094, 0.094, 0.110, 0.86), with_alpha(accent, 0.96), a);
        let border = mix_rgba((0.400, 0.400, 0.439, 0.62), with_alpha(accent, 1.0), a);
        let text_col = mix_rgba((0.871, 0.871, 0.890, base_text_alpha), on_fg, a);

        c.fill_and_stroke_rect(r.x as f32, r.y as f32, r.w as f32, r.h as f32, fill, border, 0.9);

        let size = if display_label.len() >= 4 {
            if r.w >= 26.0 { WORD_TEXT_SIZE } else { 5.6 }
        } else if display_label.len() >= 2 {
            if r.w >= 24.0 { WORD_TEXT_SIZE } else { 6.4 }
        } else if is_number {
            NUMBER_TEXT_SIZE
        } else {
            KEY_TEXT_SIZE + a * 0.2
        };

        c.draw_text(
            &display_label,
            (r.x + r.w / 2.0) as f32,
            (r.y + r.h / 2.0 + 0.4) as f32,
            size,
            text_col,
            &config.font,
            true,
            TextAlign::Center,
            false,
            None,
        );
    }

    let has_compass = layout.compass_radius > 0.5;
    if !has_compass && layout.mouse_body.is_none() && layout.mouse_sides.is_empty() {
        return;
    }

    if has_compass {
        let cx = (layout.compass_center.0 * inv) as f32;
        let cy = (layout.compass_center.1 * inv) as f32;
        let radius = (layout.compass_radius * inv) as f32;

        c.fill_circle(cx, cy, radius, (0.094, 0.094, 0.110, 0.86));
        c.stroke_circle(cx, cy, radius, (0.400, 0.400, 0.439, 0.72), 0.9);

        for angle in [0_i32, 90, 180, 270] {
            let rad = (angle as f32).to_radians();
            let inner = radius - 3.2;
            let outer = radius - 1.3;
            let (col, lw) = if angle == 270 {
                ((1.000, 0.200, 0.294, 0.95), 1.3)
            } else {
                ((0.400, 0.400, 0.439, 0.72), 0.9)
            };
            c.stroke_line(
                cx + rad.cos() * inner,
                cy + rad.sin() * inner,
                cx + rad.cos() * outer,
                cy + rad.sin() * outer,
                col,
                lw,
                LineCap::Butt,
            );
        }

        let (vx, vy) = snap.motion;
        let mag = vx.hypot(vy);
        let strength = (mag / 1800.0).min(1.0) as f32;
        if strength > 0.02 {
            let angle = (vy as f32).atan2(vx as f32);
            let len = radius * 0.72 * strength;
            let end_x = cx + angle.cos() * len;
            let end_y = cy + angle.sin() * len;
            c.stroke_line(cx, cy, end_x, end_y, with_alpha(accent, 0.96), 1.7, LineCap::Square);
            c.fill_circle(end_x, end_y, 1.7, with_alpha(accent, 0.96));
        } else {
            c.fill_circle(cx, cy, 1.5, (0.969, 0.969, 0.976, 0.75));
        }

        // Compact scroll indicator tucked right beneath the compass when LMB/RMB shell is hidden
        if layout.mouse_body.is_none() && config.show_scroll {
            let wheel_a = anim.val("M3");
            let palm_cx = cx;
            let palm_cy = cy + radius + 11.0;
            let up_col = if snap.scroll > 0 { with_alpha(accent, 0.98) } else { (0.400, 0.400, 0.439, 0.58) };
            let dn_col = if snap.scroll < 0 { with_alpha(accent, 0.98) } else { (0.400, 0.400, 0.439, 0.58) };
            let m3_col = if wheel_a > 0.25 { with_alpha(accent, 0.98) } else { (0.616, 0.616, 0.663, 0.74) };
            c.stroke_line(palm_cx - 3.2, palm_cy - 3.6, palm_cx, palm_cy - 6.6, up_col, 1.2, LineCap::Square);
            c.stroke_line(palm_cx, palm_cy - 6.6, palm_cx + 3.2, palm_cy - 3.6, up_col, 1.2, LineCap::Square);
            c.draw_text("M3", palm_cx, palm_cy + 0.3, 5.2, m3_col, &config.font, true, TextAlign::Center, false, None);
            c.stroke_line(palm_cx - 3.2, palm_cy + 3.8, palm_cx, palm_cy + 6.8, dn_col, 1.2, LineCap::Square);
            c.stroke_line(palm_cx, palm_cy + 6.8, palm_cx + 3.2, palm_cy + 3.8, dn_col, 1.2, LineCap::Square);
        }
    }

    if let Some(raw_body) = layout.mouse_body {
        let body = raw_body.scaled(inv);
        let (bx0, by0, bw, bh) = (body.x as f32, body.y as f32, body.w as f32, body.h as f32);
        c.fill_and_stroke_rect(
            bx0,
            by0,
            bw,
            bh,
            (0.094, 0.094, 0.110, 0.86),
            (0.400, 0.400, 0.439, 0.65),
            0.85,
        );

        let is_wide = bw >= 32.0;
        let btn_h = if is_wide { 20.0_f32 } else { (bh * 0.46).max(12.0) };
        let half_w = bw / 2.0;
        for (name, bx, lbl, x_nudge) in [("M1", bx0, "LMB", -1.5_f32), ("M2", bx0 + half_w, "RMB", 1.5)] {
            let a = anim.val(name);
            if a > 0.01 {
                c.fill_rect(bx, by0, half_w, btn_h, with_alpha(accent, 0.92 * a));
            }
            if is_wide {
                let lbl_col = mix_rgba((0.871, 0.871, 0.890, 0.76), on_fg, a);
                c.draw_text(
                    lbl,
                    bx + half_w / 2.0 + x_nudge,
                    by0 + btn_h / 2.0 + 0.5,
                    5.4,
                    lbl_col,
                    &config.font,
                    true,
                    TextAlign::Center,
                    false,
                    None,
                );
            }
        }

        c.stroke_line(
            bx0 + half_w,
            by0 + 1.0,
            bx0 + half_w,
            by0 + btn_h,
            (0.149, 0.149, 0.173, 0.96),
            0.85,
            LineCap::Butt,
        );
        c.stroke_line(
            bx0 + 1.0,
            by0 + btn_h,
            bx0 + bw - 1.0,
            by0 + btn_h,
            (0.149, 0.149, 0.173, 0.96),
            0.85,
            LineCap::Butt,
        );

        let wheel_a = anim.val("M3");
        let wheel_w = if is_wide { 5.6_f32 } else { 4.0_f32 };
        let wheel_h = if is_wide { 11.0_f32 } else { 8.0_f32 };
        let wheel_x = bx0 + half_w - wheel_w / 2.0;
        let wheel_y = by0 + (btn_h - wheel_h) * 0.45;
        c.fill_and_stroke_rect(
            wheel_x,
            wheel_y,
            wheel_w,
            wheel_h,
            mix_rgba((0.220, 0.220, 0.250, 0.92), with_alpha(accent, 0.98), wheel_a),
            mix_rgba((0.480, 0.480, 0.520, 0.82), with_alpha(accent, 1.0), wheel_a),
            0.7,
        );

        if config.show_scroll {
            let palm_cx = bx0 + half_w;
            let palm_cy = by0 + btn_h + (bh - btn_h) / 2.0;
            let up_col = if snap.scroll > 0 { with_alpha(accent, 0.98) } else { (0.400, 0.400, 0.439, 0.58) };
            let dn_col = if snap.scroll < 0 { with_alpha(accent, 0.98) } else { (0.400, 0.400, 0.439, 0.58) };
            let m3_col = if wheel_a > 0.25 { with_alpha(accent, 0.98) } else { (0.616, 0.616, 0.663, 0.70) };

            let dx = if is_wide { 3.6 } else { 2.8 };
            let dy_in = if is_wide { 4.2 } else { 3.2 };
            let dy_out = if is_wide { 7.4 } else { 5.8 };
            c.stroke_line(palm_cx - dx, palm_cy - dy_in, palm_cx, palm_cy - dy_out, up_col, 1.2, LineCap::Square);
            c.stroke_line(palm_cx, palm_cy - dy_out, palm_cx + dx, palm_cy - dy_in, up_col, 1.2, LineCap::Square);
            if is_wide {
                c.draw_text("M3", palm_cx, palm_cy + 0.3, 5.4, m3_col, &config.font, true, TextAlign::Center, false, None);
            }
            c.stroke_line(palm_cx - dx, palm_cy + dy_in, palm_cx, palm_cy + dy_out, dn_col, 1.2, LineCap::Square);
            c.stroke_line(palm_cx, palm_cy + dy_out, palm_cx + dx, palm_cy + dy_in, dn_col, 1.2, LineCap::Square);
        }
    }

    for (name, raw_r) in &layout.mouse_sides {
        let r = raw_r.scaled(inv);
        let a = anim.val(name);
        c.fill_and_stroke_rect(
            r.x as f32,
            r.y as f32,
            r.w as f32,
            r.h as f32,
            mix_rgba((0.094, 0.094, 0.110, 0.86), with_alpha(accent, 0.96), a),
            mix_rgba((0.400, 0.400, 0.439, 0.62), with_alpha(accent, 1.0), a),
            0.85,
        );
        let tcol = mix_rgba((0.871, 0.871, 0.890, 0.90), on_fg, a);
        c.draw_text(
            name,
            (r.x + r.w / 2.0) as f32,
            (r.y + r.h / 2.0 + 0.3) as f32,
            BUTTON_TEXT_SIZE,
            tcol,
            &config.font,
            true,
            TextAlign::Center,
            false,
            None,
        );
    }
}

fn draw_gamepad(
    c: &mut Canvas<'_>,
    layout: &GamepadLayout,
    snap: &Snapshot,
    config: &Config,
    anim: &InputAnimator,
    accent: Rgb,
) {
    let inv = 1.0 / layout.scale;
    let is_ps = layout.style == "playstation";
    let on_fg = with_alpha(on_accent_fg(accent), 0.98);

    // 1. Shoulders & triggers
    for (key, raw_r) in &layout.shoulders {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let lbl = match (is_ps, key.as_str()) {
            (true, "LT") => "L2",
            (true, "LB") => "L1",
            (true, "RB") => "R1",
            (true, "RT") => "R2",
            (_, k) => k,
        };
        if key == "LT" || key == "RT" {
            let raw = if key == "LT" { snap.lt as f32 } else { snap.rt as f32 };
            let av = if key == "LT" { anim.lt_anim } else { anim.rt_anim };
            let pull = raw.max(av).clamp(0.0, 1.0);
            c.fill_rect(rx, ry, rw, rh, (0.094, 0.094, 0.110, 0.86));
            let fill_h = rh * pull;
            if pull > 0.01 {
                c.fill_rect(rx, ry + rh - fill_h, rw, fill_h, with_alpha(accent, 0.94));
            }
            let border = mix_rgba((0.400, 0.400, 0.439, 0.62), with_alpha(accent, 1.0), (pull * 1.4).min(1.0));
            c.stroke_rect(rx, ry, rw, rh, border, 0.9);
            let cx = rx + rw / 2.0;
            let cy = ry + rh / 2.0 + 0.3;
            if pull <= 0.01 {
                c.draw_text(lbl, cx, cy, 6.8, (0.871, 0.871, 0.890, 0.90), &config.font, true, TextAlign::Center, false, None);
            } else if pull >= 0.99 {
                c.draw_text(lbl, cx, cy, 6.8, on_fg, &config.font, true, TextAlign::Center, false, None);
            } else {
                let split_y = ry + rh - fill_h;
                c.with_clip(rx, ry, rw, (split_y - ry).max(0.0), |cc| {
                    cc.draw_text(lbl, cx, cy, 6.8, (0.871, 0.871, 0.890, 0.92), &config.font, true, TextAlign::Center, false, None);
                });
                c.with_clip(rx, split_y, rw, fill_h.max(0.0), |cc| {
                    cc.draw_text(lbl, cx, cy, 6.8, on_fg, &config.font, true, TextAlign::Center, false, None);
                });
            }
        } else {
            let a = anim.val(key);
            c.fill_and_stroke_rect(
                rx,
                ry,
                rw,
                rh,
                mix_rgba((0.094, 0.094, 0.110, 0.86), with_alpha(accent, 0.96), a),
                mix_rgba((0.400, 0.400, 0.439, 0.62), with_alpha(accent, 1.0), a),
                0.9,
            );
            let tc = mix_rgba((0.871, 0.871, 0.890, 0.90), on_fg, a);
            c.draw_text(lbl, rx + rw / 2.0, ry + rh / 2.0 + 0.3, 6.8, tc, &config.font, true, TextAlign::Center, false, None);
        }
    }

    // 2. Center buttons
    for (key, raw_r) in &layout.center_buttons {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let a = anim.val(key);
        c.fill_and_stroke_rect(
            rx,
            ry,
            rw,
            rh,
            mix_rgba((0.094, 0.094, 0.110, 0.84), with_alpha(accent, 0.96), a),
            mix_rgba((0.400, 0.400, 0.439, 0.58), with_alpha(accent, 1.0), a),
            0.8,
        );
        let icon_col = mix_rgba((0.616, 0.616, 0.663, 0.88), on_fg, a);
        let cx = rx + rw / 2.0;
        let cy = ry + rh / 2.0;
        if key == "START" {
            for dy in [-2.4_f32, 0.0, 2.4] {
                c.stroke_line(cx - 3.6, cy + dy, cx + 3.6, cy + dy, icon_col, 0.95, LineCap::Square);
            }
        } else if is_ps {
            c.stroke_line(cx - 2.8, cy + 1.8, cx - 3.8, cy - 1.6, icon_col, 0.95, LineCap::Square);
            c.stroke_line(cx, cy + 1.8, cx, cy - 2.4, icon_col, 0.95, LineCap::Square);
            c.stroke_line(cx + 2.8, cy + 1.8, cx + 3.8, cy - 1.6, icon_col, 0.95, LineCap::Square);
        } else {
            c.stroke_rect(cx - 3.5, cy - 2.6, 4.4, 3.6, icon_col, 0.95);
            c.stroke_rect(cx - 0.9, cy - 0.8, 4.4, 3.6, icon_col, 0.95);
        }
    }

    // 3. DualSense touchpad cue
    if let Some(raw_tp) = layout.touchpad {
        let tp = raw_tp.scaled(inv);
        c.fill_and_stroke_rect(
            tp.x as f32,
            tp.y as f32,
            tp.w as f32,
            tp.h as f32,
            (0.078, 0.078, 0.092, 0.72),
            (0.240, 0.240, 0.275, 0.72),
            0.8,
        );
        c.stroke_line(
            tp.x as f32 + 4.0,
            tp.y as f32 + 1.4,
            (tp.x + tp.w) as f32 - 4.0,
            tp.y as f32 + 1.4,
            with_alpha(accent, 0.55),
            1.2,
            LineCap::Butt,
        );
    }

    // 4. Analog sticks
    draw_stick(c, layout.left_stick.scaled(inv), snap.left_stick, anim.val("L3"), "L3", "L", accent, &config.font);
    draw_stick(c, layout.right_stick.scaled(inv), snap.right_stick, anim.val("R3"), "R3", "R", accent, &config.font);

    // 5. D-Pad
    let center = layout.dpad_center.scaled(inv);
    c.fill_rect(center.x as f32, center.y as f32, center.w as f32, center.h as f32, (0.075, 0.075, 0.088, 0.90));
    for (key, raw_r) in &layout.dpad {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let a = anim.val(key);
        c.fill_and_stroke_rect(
            rx,
            ry,
            rw,
            rh,
            mix_rgba((0.094, 0.094, 0.110, 0.88), with_alpha(accent, 0.96), a),
            mix_rgba((0.400, 0.400, 0.439, 0.62), with_alpha(accent, 1.0), a),
            0.85,
        );
        let cx = rx + rw / 2.0;
        let cy = ry + rh / 2.0;
        let rad = rw.min(rh) * 0.21;
        let tri = match key.as_str() {
            "DPAD_UP" => [(cx, cy - rad), (cx + rad, cy + rad * 0.8), (cx - rad, cy + rad * 0.8)],
            "DPAD_DOWN" => [(cx, cy + rad), (cx + rad, cy - rad * 0.8), (cx - rad, cy - rad * 0.8)],
            "DPAD_LEFT" => [(cx - rad, cy), (cx + rad * 0.8, cy - rad), (cx + rad * 0.8, cy + rad)],
            _ => [(cx + rad, cy), (cx - rad * 0.8, cy - rad), (cx - rad * 0.8, cy + rad)],
        };
        let arrow_col = mix_rgba((0.616, 0.616, 0.663, 0.82), on_fg, a);
        c.fill_polygon(&tri, arrow_col);
    }
    c.fill_rect(
        center.x as f32 + 0.6,
        center.y as f32 + 0.6,
        center.w as f32 - 1.2,
        center.h as f32 - 1.2,
        (0.075, 0.075, 0.088, 0.94),
    );

    // 6. Face buttons
    for (key, raw_r) in &layout.face_buttons {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let a = anim.val(key);
        c.fill_and_stroke_rect(
            rx,
            ry,
            rw,
            rh,
            mix_rgba((0.094, 0.094, 0.110, 0.88), with_alpha(accent, 0.96), a),
            mix_rgba((0.400, 0.400, 0.439, 0.66), with_alpha(accent, 1.0), a),
            0.9,
        );
        let cx = rx + rw / 2.0;
        let cy = ry + rh / 2.0;
        if is_ps {
            let base: Rgba = match key.as_str() {
                "NORTH" => (0.310, 0.816, 0.541, 0.95),
                "WEST" => (0.831, 0.541, 1.000, 0.95),
                "EAST" => (1.000, 0.361, 0.424, 0.95),
                _ => (0.498, 0.698, 1.000, 0.95),
            };
            let sc = mix_rgba(base, on_fg, a);
            match key.as_str() {
                "NORTH" => {
                    let rad = 3.5;
                    c.stroke_polygon(
                        &[(cx, cy - rad), (cx + rad * 1.02, cy + rad * 0.82), (cx - rad * 1.02, cy + rad * 0.82)],
                        sc,
                        1.35,
                        LineJoin::Miter,
                    );
                }
                "WEST" => c.stroke_rect(cx - 3.1, cy - 3.1, 6.2, 6.2, sc, 1.35),
                "EAST" => c.stroke_circle(cx, cy, 3.3, sc, 1.35),
                _ => {
                    let d = 3.0;
                    c.stroke_line(cx - d, cy - d, cx + d, cy + d, sc, 1.35, LineCap::Square);
                    c.stroke_line(cx + d, cy - d, cx - d, cy + d, sc, 1.35, LineCap::Square);
                }
            }
        } else {
            let (letter, base): (&str, Rgba) = match key.as_str() {
                "NORTH" => ("Y", (0.941, 0.698, 0.263, 0.95)),
                "WEST" => ("X", (0.498, 0.698, 1.000, 0.95)),
                "EAST" => ("B", (1.000, 0.200, 0.294, 0.95)),
                _ => ("A", (0.310, 0.816, 0.541, 0.95)),
            };
            let lc = mix_rgba(base, on_fg, a);
            c.draw_text(letter, cx, cy + 0.35, 8.2, lc, &config.font, true, TextAlign::Center, false, None);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_stick(
    c: &mut Canvas<'_>,
    rect: Rect,
    vec: (f64, f64),
    click_anim: f32,
    click_name: &str,
    tag: &str,
    accent: Rgb,
    font: &str,
) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let mut sx = vec.0 as f32;
    let mut sy = vec.1 as f32;
    let mag = sx.hypot(sy);
    if mag > 1.0 {
        sx /= mag;
        sy /= mag;
    }
    let displaced = mag > 0.04;

    let fill = mix_rgba((0.094, 0.094, 0.110, 0.86), with_alpha(accent, 0.28), click_anim);
    let border = mix_rgba(
        (0.400, 0.400, 0.439, 0.65),
        with_alpha(accent, 1.0),
        click_anim.max(if displaced { 0.45 } else { 0.0 }),
    );
    c.fill_and_stroke_rect(rx, ry, rw, rh, fill, border, if click_anim > 0.25 { 1.1 } else { 0.9 });

    let cx = rx + rw / 2.0;
    let cy = ry + rh / 2.0;
    let max_r = rw.min(rh) * 0.34;

    c.stroke_line(rx + 3.0, cy, rx + rw - 3.0, cy, (0.240, 0.240, 0.275, 0.55), 0.65, LineCap::Butt);
    c.stroke_line(cx, ry + 3.0, cx, ry + rh - 3.0, (0.240, 0.240, 0.275, 0.55), 0.65, LineCap::Butt);
    c.stroke_circle(cx, cy, max_r, (0.616, 0.616, 0.663, 0.22), 0.75);

    let corner_lbl = if click_anim > 0.35 { click_name } else { tag };
    let corner_col = if click_anim > 0.35 {
        with_alpha(accent, 0.96)
    } else {
        (0.616, 0.616, 0.663, 0.65)
    };
    c.draw_text(corner_lbl, rx + 2.6, ry + 5.0, 5.0, corner_col, font, true, TextAlign::Left, false, None);

    let px = cx + sx * max_r;
    let py = cy + sy * max_r;
    if displaced {
        c.stroke_line(cx, cy, px, py, with_alpha(accent, 0.92), 1.5, LineCap::Square);
    }
    let puck = 5.4;
    let puck_fill = mix_rgba(
        (0.235, 0.235, 0.270, 0.94),
        with_alpha(accent, 0.98),
        click_anim.max(if displaced { 1.0 } else { 0.0 }),
    );
    let puck_border = if displaced || click_anim > 0.2 {
        with_alpha(accent, 1.0)
    } else {
        (0.616, 0.616, 0.663, 0.85)
    };
    c.fill_and_stroke_rect(px - puck / 2.0, py - puck / 2.0, puck, puck, puck_fill, puck_border, 0.8);
}
