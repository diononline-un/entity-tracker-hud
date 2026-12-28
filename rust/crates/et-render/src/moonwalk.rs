//! Pure-Rust 0 px Seamless Tiling Moonwalk Teacher / Rhythm Coach HUD renderer.
//!
//! Renders both Keyboard (`A` ↔ `D` live switch tiles, hold-duration sweet-spot meter,
//! semantic break diagnosis pill, 10-bar cadence sparkline) and Controller (rear-hemisphere
//! left-stick wobble arc gauge + directional sweep cues).

use et_core::colors::{
    on_accent_fg, Rgb, Rgba, ET_AMBER, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_GOOD,
    ET_LEARN, ET_PANEL, ET_PANEL_2, ET_PANEL_HI, ET_SURVIVOR, ET_TEXT, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_core::config::Config;
use et_core::layout::{MoonwalkLayout, Rect, SHADOW};
use et_core::moonwalk::{HoldGrade, MoonwalkSide, MoonwalkSnapshot, MoonwalkVerdict};
use tiny_skia::{LineCap, Pixmap};

use crate::canvas::{Canvas, TextAlign, TextEngine};

fn verdict_accent(verdict: MoonwalkVerdict) -> Rgb {
    match verdict {
        MoonwalkVerdict::SwitchNow | MoonwalkVerdict::Clean => ET_GOOD,
        MoonwalkVerdict::Holding => ET_SURVIVOR,
        MoonwalkVerdict::TooFast | MoonwalkVerdict::Gap => ET_AMBER,
        MoonwalkVerdict::Overhold | MoonwalkVerdict::Overlap | MoonwalkVerdict::SpinOut => ET_BLOOD,
        MoonwalkVerdict::Idle => ET_LEARN,
    }
}

pub fn render_moonwalk_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &MoonwalkSnapshot,
    config: &Config,
    layout: &MoonwalkLayout,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    if !snap.visible {
        return;
    }

    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let cw = (layout.card_width * inv) as f32;
    let ch = (layout.card_height * inv) as f32;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    c.draw_glass_panel(cw, ch, config.panel_alpha as f32);

    let accent = verdict_accent(snap.verdict);
    // Left 2 px semantic status bar along card edge (DESIGN.md v1.21)
    c.fill_rect(0.5, 0.5, 2.0, ch - 1.0, (accent.0, accent.1, accent.2, 0.96));

    // 1. Header row: title + STREAK / PB
    let hr = layout.header_rect.scaled(inv);
    let (hx, hy, hw, hh) = (hr.x as f32, hr.y as f32, hr.w as f32, hr.h as f32);
    let h_cy = hy + hh / 2.0;

    let title = if snap.controller_mode {
        "MOONWALK · STICK"
    } else {
        "MOONWALK COACH"
    };
    c.draw_text(
        title,
        hx + 2.0,
        h_cy,
        6.8,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.95),
        &config.font,
        true,
        TextAlign::Left,
        false,
        None,
    );

    let streak_str = if snap.best_streak > 0 || snap.streak > 0 {
        format!("STREAK {} · PB {}", snap.streak, snap.best_streak)
    } else {
        format!("TARGET {:.0}ms", snap.target_ms)
    };
    let streak_col = if snap.streak >= 6 {
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.98)
    } else if snap.streak > 0 {
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.92)
    } else {
        (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.88)
    };
    c.draw_text(
        &streak_str,
        hx + hw,
        h_cy,
        6.7,
        streak_col,
        &config.font,
        true,
        TextAlign::Right,
        false,
        None,
    );

    // Subtle 1 px seam below header
    c.stroke_line(
        hx,
        hy + hh + 1.5,
        hx + hw,
        hy + hh + 1.5,
        (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.92),
        1.0,
        LineCap::Butt,
    );

    // 2. Middle row: Left key/arc tile · Center hold meter + cue pill · Right key/cue tile
    let lt = layout.left_tile.scaled(inv);
    let rt = layout.right_tile.scaled(inv);
    let mr = layout.meter_rect.scaled(inv);
    let cr = layout.cue_rect.scaled(inv);

    if snap.controller_mode {
        draw_controller_rear_arc(&mut c, lt, snap, &config.font);
        draw_controller_cue_tile(&mut c, rt, snap, &config.font);
    } else {
        draw_side_key_tile(&mut c, lt, MoonwalkSide::Left, &snap.left_key_label, snap, &config.font);
        draw_side_key_tile(&mut c, rt, MoonwalkSide::Right, &snap.right_key_label, snap, &config.font);
    }

    draw_hold_meter(&mut c, mr, snap, &config.font);
    draw_cue_pill(&mut c, cr, snap, accent, &config.font);

    // 3. Footer row: 10-bar cadence sparkline (left) + AVG / consistency % (right)
    let fr = layout.footer_rect.scaled(inv);
    draw_cadence_footer(&mut c, fr, snap, &config.font);
}

fn draw_side_key_tile(
    c: &mut Canvas<'_>,
    rect: Rect,
    side: MoonwalkSide,
    label: &str,
    snap: &MoonwalkSnapshot,
    font: &str,
) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let is_held = match side {
        MoonwalkSide::Left => snap.left_held,
        MoonwalkSide::Right => snap.right_held,
    };
    let is_next_cue = snap.switch_now && snap.next_side == Some(side);
    let is_overhold =
        snap.verdict == MoonwalkVerdict::Overhold && snap.active_side == Some(side);

    let (fill, border, fg, sub_lbl): (Rgba, Rgba, Rgba, &str) = if is_next_cue {
        let cue_rgb = if snap.verdict == MoonwalkVerdict::Overhold {
            ET_BLOOD
        } else {
            ET_GOOD
        };
        let on_fg = on_accent_fg(cue_rgb);
        (
            (cue_rgb.0, cue_rgb.1, cue_rgb.2, 0.98),
            (cue_rgb.0, cue_rgb.1, cue_rgb.2, 1.0),
            (on_fg.0, on_fg.1, on_fg.2, 1.0),
            "NOW",
        )
    } else if is_overhold {
        let on_fg = on_accent_fg(ET_BLOOD);
        (
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.94),
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            (on_fg.0, on_fg.1, on_fg.2, 1.0),
            "LONG",
        )
    } else if is_held {
        (
            (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 0.96),
            (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.95),
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            "HELD",
        )
    } else {
        (
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.90),
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.55),
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.85),
            if side == MoonwalkSide::Left { "←" } else { "→" },
        )
    };

    c.fill_and_stroke_rect(rx, ry, rw, rh, fill, border, 1.0);
    c.draw_text(
        label,
        rx + rw / 2.0,
        ry + rh * 0.40,
        12.5,
        fg,
        font,
        true,
        TextAlign::Center,
        false,
        None,
    );
    c.draw_text(
        sub_lbl,
        rx + rw / 2.0,
        ry + rh * 0.78,
        5.8,
        (fg.0, fg.1, fg.2, 0.88),
        font,
        true,
        TextAlign::Center,
        false,
        None,
    );
}

fn draw_controller_rear_arc(c: &mut Canvas<'_>, rect: Rect, snap: &MoonwalkSnapshot, font: &str) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.92),
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.65),
        1.0,
    );
    let cx = rx + rw / 2.0;
    let cy = ry + rh / 2.0;
    let r = (rw.min(rh) * 0.38).max(10.0);

    // Outer circle + rear moonwalk sweet-spot bracket at bottom
    c.stroke_circle(
        cx,
        cy,
        r,
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.55),
        1.0,
    );
    // Sweet-spot rear arc (~±45° around straight down = +90° in screen coords)
    let steps = 12;
    let mut prev: Option<(f32, f32)> = None;
    for i in 0..=steps {
        let deg = -44.0 + (88.0 * i as f32 / steps as f32);
        let rad = deg.to_radians();
        let px = cx + rad.sin() * r;
        let py = cy + rad.cos() * r;
        if let Some((x0, y0)) = prev {
            c.stroke_line(
                x0,
                y0,
                px,
                py,
                (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.92),
                2.0,
                LineCap::Butt,
            );
        }
        prev = Some((px, py));
    }

    // Live left-stick dot
    let sx = cx + (snap.stick_x as f32).clamp(-1.0, 1.0) * (r * 0.85);
    let sy = cy + (snap.stick_y as f32).clamp(-1.0, 1.0) * (r * 0.85);
    let dot_col = if snap.verdict == MoonwalkVerdict::SpinOut {
        ET_BLOOD
    } else if snap.back_held {
        ET_GOOD
    } else {
        ET_TEXT_DIM
    };
    c.stroke_line(cx, cy, sx, sy, (dot_col.0, dot_col.1, dot_col.2, 0.85), 1.4, LineCap::Butt);
    c.fill_circle(sx, sy, 2.8, (dot_col.0, dot_col.1, dot_col.2, 1.0));
    let _ = font;
}

fn draw_controller_cue_tile(c: &mut Canvas<'_>, rect: Rect, snap: &MoonwalkSnapshot, font: &str) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let (arrow, active_col, label) = if snap.switch_now {
        match snap.next_side {
            Some(MoonwalkSide::Left) => ("←", ET_GOOD, "LEFT"),
            Some(MoonwalkSide::Right) => ("→", ET_GOOD, "RIGHT"),
            None => ("↓", ET_SURVIVOR, "REAR"),
        }
    } else if snap.verdict == MoonwalkVerdict::SpinOut {
        ("!", ET_BLOOD, "SPIN")
    } else if snap.back_held {
        ("↓", ET_SURVIVOR, "LOCK")
    } else {
        ("L", ET_TEXT_DIM, "STICK")
    };

    let fill_active = snap.switch_now || snap.verdict == MoonwalkVerdict::SpinOut;
    let (fill, fg) = if fill_active {
        let on_fg = on_accent_fg(active_col);
        (
            (active_col.0, active_col.1, active_col.2, 0.96),
            (on_fg.0, on_fg.1, on_fg.2, 1.0),
        )
    } else {
        (
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.92),
            (active_col.0, active_col.1, active_col.2, 0.95),
        )
    };

    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        fill,
        (active_col.0, active_col.1, active_col.2, 0.85),
        1.0,
    );
    c.draw_text(arrow, rx + rw / 2.0, ry + rh * 0.40, 12.5, fg, font, true, TextAlign::Center, false, None);
    c.draw_text(label, rx + rw / 2.0, ry + rh * 0.78, 5.7, fg, font, true, TextAlign::Center, false, None);
}

fn draw_hold_meter(c: &mut Canvas<'_>, rect: Rect, snap: &MoonwalkSnapshot, font: &str) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let max_ms = (snap.overhold_ms * 1.12).max(120.0) as f32;

    // Background track
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        (ET_BG.0, ET_BG.1, ET_BG.2, 0.92),
        (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.95),
        1.0,
    );

    // Highlighted sweet-spot zone band
    let s0 = ((snap.sweet_min_ms as f32) / max_ms).clamp(0.0, 1.0);
    let s1 = ((snap.sweet_max_ms as f32) / max_ms).clamp(0.0, 1.0);
    let sx = rx + 1.0 + (rw - 2.0) * s0;
    let sw = ((rw - 2.0) * (s1 - s0)).max(2.0);
    c.fill_rect(sx, ry + 1.0, sw, rh - 2.0, (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.18));

    // Overhold danger tail zone
    let oh_x = rx + 1.0 + (rw - 2.0) * ((snap.overhold_ms as f32) / max_ms).clamp(0.0, 1.0);
    if oh_x < rx + rw - 1.0 {
        c.fill_rect(
            oh_x,
            ry + 1.0,
            (rx + rw - 1.0 - oh_x).max(1.0),
            rh - 2.0,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.22),
        );
    }

    // Live expanding hold fill bar
    let frac = ((snap.hold_ms as f32) / max_ms).clamp(0.0, 1.0);
    if frac > 0.005 {
        let fill_col = if snap.hold_ms >= snap.overhold_ms {
            ET_BLOOD
        } else if snap.hold_ms >= snap.sweet_max_ms {
            ET_AMBER
        } else if snap.hold_ms >= snap.sweet_min_ms {
            ET_GOOD
        } else {
            ET_SURVIVOR
        };
        let fill_w = ((rw - 2.0) * frac).max(2.0);
        c.fill_rect(
            rx + 1.0,
            ry + 1.0,
            fill_w,
            rh - 2.0,
            (fill_col.0, fill_col.1, fill_col.2, 0.85),
        );
    }

    // Target ms tick line (1 px crisp vertical marker)
    let tgt_x = rx + 1.0 + (rw - 2.0) * ((snap.target_ms as f32) / max_ms).clamp(0.0, 1.0);
    c.stroke_line(
        tgt_x,
        ry + 1.0,
        tgt_x,
        ry + rh - 1.0,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.90),
        1.0,
        LineCap::Butt,
    );

    // Live ms readout overlaid cleanly
    let ms_txt = if snap.hold_ms > 0.5 {
        format!("{:.0}ms", snap.hold_ms)
    } else {
        format!("{:.0}ms", snap.target_ms)
    };
    c.draw_text(
        &ms_txt,
        rx + rw - 4.0,
        ry + rh / 2.0 + 0.1,
        6.5,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.96),
        font,
        true,
        TextAlign::Right,
        true,
        None,
    );
}

fn draw_cue_pill(
    c: &mut Canvas<'_>,
    rect: Rect,
    snap: &MoonwalkSnapshot,
    accent: Rgb,
    font: &str,
) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let strong = matches!(
        snap.verdict,
        MoonwalkVerdict::SwitchNow
            | MoonwalkVerdict::Overhold
            | MoonwalkVerdict::Overlap
            | MoonwalkVerdict::SpinOut
    );
    let (fill, fg) = if strong {
        let on_fg = on_accent_fg(accent);
        (
            (accent.0, accent.1, accent.2, 0.95),
            (on_fg.0, on_fg.1, on_fg.2, 1.0),
        )
    } else {
        (
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 0.92),
            (accent.0, accent.1, accent.2, 0.98),
        )
    };
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        fill,
        (accent.0, accent.1, accent.2, if strong { 1.0 } else { 0.65 }),
        1.0,
    );
    c.draw_text(
        &snap.cue_text,
        rx + rw / 2.0,
        ry + rh / 2.0 + 0.1,
        7.3,
        fg,
        font,
        true,
        TextAlign::Center,
        false,
        Some(rw - 8.0),
    );
}

fn draw_cadence_footer(c: &mut Canvas<'_>, rect: Rect, snap: &MoonwalkSnapshot, font: &str) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.88),
        (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.92),
        0.9,
    );

    // 10 mini cadence bars on the left
    let bar_x0 = rx + 5.0;
    let bar_w = 7.0_f32;
    let bar_gap = 2.0_f32;
    let bar_max_h = rh - 6.0;
    let bar_base_y = ry + rh - 3.0;
    let max_ms = (snap.overhold_ms * 1.15).max(120.0) as f32;

    for i in 0..10 {
        let bx = bar_x0 + i as f32 * (bar_w + bar_gap);
        if let Some(sample) = snap.recent_holds.get(i) {
            let h = ((sample.hold_ms as f32 / max_ms).clamp(0.18, 1.0)) * bar_max_h;
            let col = match sample.grade {
                HoldGrade::Clean => ET_GOOD,
                HoldGrade::Fast => ET_AMBER,
                HoldGrade::Overhold | HoldGrade::Overlap | HoldGrade::Gap => ET_BLOOD,
            };
            c.fill_rect(bx, bar_base_y - h, bar_w, h, (col.0, col.1, col.2, 0.94));
        } else {
            c.fill_rect(
                bx,
                bar_base_y - 2.0,
                bar_w,
                2.0,
                (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.45),
            );
        }
    }

    // Right telemetry readout: AVG ms + consistency % (or S-key readiness)
    let right_txt = if snap.avg_hold_ms > 1.0 {
        format!("AVG {:.0}ms · {}%", snap.avg_hold_ms, snap.consistency_pct)
    } else if snap.back_held {
        format!("{} READY", snap.back_key_label)
    } else {
        format!("S:{} · {:.0}ms", if snap.back_held { "ON" } else { "OFF" }, snap.target_ms)
    };
    let right_col = if snap.consistency_pct >= 80 && snap.avg_hold_ms > 1.0 {
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.95)
    } else if snap.avg_hold_ms > 1.0 {
        (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 0.92)
    } else {
        (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.85)
    };
    c.draw_text(
        &right_txt,
        rx + rw - 5.0,
        ry + rh / 2.0 + 0.1,
        6.6,
        right_col,
        font,
        true,
        TextAlign::Right,
        false,
        None,
    );
}
