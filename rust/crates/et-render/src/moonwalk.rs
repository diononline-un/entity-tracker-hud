//! Minimal DBD Wiggle Skill-Check Moonwalk Rhythm HUD renderer (`0 px` Obsidian Tiling).
//!
//! Renders a single distraction-free horizontal wiggle bar flanked by compact `A`/`D` (or `←`/`→`)
//! indicators: a bright needle glides outward from center into the Left or Right Great Zone
//! matching the player's target cadence (`S + A↔D`, forward-looking `W + A↔D`, or controller stick).

use et_core::colors::{
    on_accent_fg, Rgb, Rgba, ET_AMBER, ET_BG, ET_BLOOD, ET_BORDER_STRONG, ET_GOOD, ET_LEARN,
    ET_PANEL, ET_PANEL_HI, ET_SURVIVOR, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_core::config::Config;
use et_core::layout::{MoonwalkLayout, Rect, SHADOW};
use et_core::moonwalk::{MoonwalkSide, MoonwalkSnapshot, MoonwalkVerdict};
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

    let alpha = config.effective_alpha("moonwalk") as f32;
    c.draw_glass_panel(cw, ch, alpha);

    let accent = verdict_accent(snap.verdict);
    // Subtle 2 px left edge status accent
    c.fill_rect(0.5, 0.5, 2.0, ch - 1.0, (accent.0, accent.1, accent.2, 0.92));

    let lt = layout.left_tile.scaled(inv);
    let rt = layout.right_tile.scaled(inv);
    let mr = layout.meter_rect.scaled(inv);
    let fr = layout.footer_rect.scaled(inv);

    let left_lbl = if snap.controller_mode {
        "←"
    } else {
        snap.left_key_label.as_str()
    };
    let right_lbl = if snap.controller_mode {
        "→"
    } else {
        snap.right_key_label.as_str()
    };
    draw_compact_side_chip(&mut c, lt, MoonwalkSide::Left, left_lbl, snap, &config.font);
    draw_compact_side_chip(&mut c, rt, MoonwalkSide::Right, right_lbl, snap, &config.font);
    draw_wiggle_skill_check_bar(&mut c, mr, snap);
    draw_micro_footer(&mut c, fr, snap, accent, &config.font, alpha <= 0.05);
}

fn draw_compact_side_chip(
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
    let is_next_now = snap.switch_now && snap.next_side == Some(side);
    let is_overhold =
        snap.verdict == MoonwalkVerdict::Overhold && snap.active_side == Some(side);

    let (fill, border, fg): (Rgba, Rgba, Rgba) = if is_next_now {
        let col = if snap.verdict == MoonwalkVerdict::Overhold {
            ET_BLOOD
        } else {
            ET_GOOD
        };
        let on = on_accent_fg(col);
        ((col.0, col.1, col.2, 0.96), (col.0, col.1, col.2, 1.0), (on.0, on.1, on.2, 1.0))
    } else if is_overhold {
        let on = on_accent_fg(ET_BLOOD);
        (
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.94),
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            (on.0, on.1, on.2, 1.0),
        )
    } else if is_held {
        (
            (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 0.95),
            (ET_SURVIVOR.0, ET_SURVIVOR.1, ET_SURVIVOR.2, 0.95),
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
        )
    } else {
        (
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.86),
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.55),
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.85),
        )
    };

    c.fill_and_stroke_rect(rx, ry, rw, rh, fill, border, 0.9);
    c.draw_text(
        label,
        rx + rw / 2.0,
        ry + rh / 2.0 + 0.3,
        9.4,
        fg,
        font,
        true,
        TextAlign::Center,
        false,
        None,
    );
}

/// Iconic DBD Wiggle Skill-Check horizontal track:
/// Center = 0, Left & Right Great Zones glow bright green when the sweeping needle enters them,
/// with crisp red overhold caps on the outer tips.
fn draw_wiggle_skill_check_bar(c: &mut Canvas<'_>, rect: Rect, snap: &MoonwalkSnapshot) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let mid_x = rx + rw * 0.5;
    let half_w = (rw - 2.0) * 0.5;

    // Dark recessed skill-check track
    c.fill_and_stroke_rect(
        rx,
        ry,
        rw,
        rh,
        (ET_BG.0, ET_BG.1, ET_BG.2, 0.92),
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.65),
        0.9,
    );

    // Normalized sweet-spot & overhold thresholds (symmetric left & right)
    let (z_in, z_out) = if snap.controller_mode {
        (0.24_f32, 0.82_f32)
    } else {
        let oh = snap.overhold_ms.max(1.0) as f32;
        (
            ((snap.sweet_min_ms as f32) / oh).clamp(0.28, 0.70),
            ((snap.sweet_max_ms as f32) / oh).clamp(0.60, 0.92),
        )
    };

    let needle = (snap.needle_pos as f32).clamp(-1.0, 1.0);
    let in_left_zone = needle <= -z_in && needle >= -z_out;
    let in_right_zone = needle >= z_in && needle <= z_out;
    let in_danger = needle.abs() > z_out;

    // Left Great Zone
    let lz_x = mid_x - half_w * z_out;
    let lz_w = (half_w * (z_out - z_in)).max(2.0);
    c.fill_rect(
        lz_x,
        ry + 1.0,
        lz_w,
        rh - 2.0,
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, if in_left_zone { 0.82 } else { 0.24 }),
    );
    // Right Great Zone
    let rz_x = mid_x + half_w * z_in;
    let rz_w = (half_w * (z_out - z_in)).max(2.0);
    c.fill_rect(
        rz_x,
        ry + 1.0,
        rz_w,
        rh - 2.0,
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, if in_right_zone { 0.82 } else { 0.24 }),
    );

    // Thin red overhold / spin-out danger caps at outer left & right ends
    let cap_w = (half_w * (1.0 - z_out)).max(2.0);
    c.fill_rect(
        rx + 1.0,
        ry + 1.0,
        cap_w,
        rh - 2.0,
        (
            ET_BLOOD.0,
            ET_BLOOD.1,
            ET_BLOOD.2,
            if in_danger && needle < 0.0 { 0.88 } else { 0.24 },
        ),
    );
    c.fill_rect(
        rx + rw - 1.0 - cap_w,
        ry + 1.0,
        cap_w,
        rh - 2.0,
        (
            ET_BLOOD.0,
            ET_BLOOD.1,
            ET_BLOOD.2,
            if in_danger && needle > 0.0 { 0.88 } else { 0.24 },
        ),
    );

    // Crisp center neutral tick
    c.stroke_line(
        mid_x,
        ry + 2.0,
        mid_x,
        ry + rh - 2.0,
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.72),
        1.0,
        LineCap::Butt,
    );

    // Subtle trail from center to live needle
    let nx = mid_x + needle * half_w;
    if needle.abs() > 0.02 {
        let trail_x = mid_x.min(nx);
        let trail_w = (nx - mid_x).abs();
        let trail_col = if in_danger {
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.42)
        } else if in_left_zone || in_right_zone {
            (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.36)
        } else {
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.18)
        };
        c.fill_rect(trail_x, ry + 4.0, trail_w, rh - 8.0, trail_col);
    }

    // Razor-sharp 3 px vertical skill-check needle
    let needle_col = if in_danger || matches!(snap.verdict, MoonwalkVerdict::Overhold | MoonwalkVerdict::Overlap | MoonwalkVerdict::SpinOut) {
        (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0)
    } else if in_left_zone || in_right_zone {
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0)
    } else {
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.92)
    };
    c.fill_rect((nx - 1.5).clamp(rx + 1.0, rx + rw - 4.0), ry - 1.0, 3.0, rh + 2.0, needle_col);
}

fn draw_micro_footer(
    c: &mut Canvas<'_>,
    rect: Rect,
    snap: &MoonwalkSnapshot,
    accent: Rgb,
    font: &str,
    shadow: bool,
) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let cy = ry + rh * 0.5 + 0.5;

    let left_txt = if snap.streak > 0 {
        format!("{} · ×{}", snap.direction_label, snap.streak)
    } else {
        format!("{} · {:.0}ms", snap.direction_label, snap.target_ms)
    };
    let left_col = if snap.streak >= 6 {
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.96)
    } else if snap.streak > 0 {
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 0.92)
    } else {
        (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.85)
    };
    c.draw_text(
        &left_txt,
        rx + 2.0,
        cy,
        6.4,
        left_col,
        font,
        true,
        TextAlign::Left,
        shadow,
        None,
    );

    // Silent when clean; show 1 crisp word ONLY when you slip (or PB when idle)
    let right_txt = if !snap.slip_label.is_empty() {
        snap.slip_label.clone()
    } else if snap.best_streak > 0 {
        format!("PB {}", snap.best_streak)
    } else {
        String::new()
    };
    if !right_txt.is_empty() {
        let right_col = if !snap.slip_label.is_empty() {
            (accent.0, accent.1, accent.2, 0.98)
        } else {
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.80)
        };
        c.draw_text(
            &right_txt,
            rx + rw - 2.0,
            cy,
            6.4,
            right_col,
            font,
            true,
            TextAlign::Right,
            shadow,
            None,
        );
    }
}
