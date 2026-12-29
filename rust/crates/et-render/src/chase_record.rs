//! Chase Stopwatch & Automatic Trial Recorder renderers (1:1 parity with ChaseRenderer & RecordRenderer).

use et_core::chase::{format_duration, ChaseSnapshot};
use et_core::colors::{mix_rgba, on_accent_fg, parse_hex_default, with_alpha, Rgba};
use et_core::config::Config;
use et_core::layout::{ChaseLayout, RecordLayout, SHADOW};
use et_core::recorder::{format_clock, RecordSnapshot};
use tiny_skia::{LineCap, Pixmap};

use crate::canvas::{Canvas, TextAlign, TextEngine};

pub fn render_chase_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &ChaseSnapshot,
    config: &Config,
    layout: &ChaseLayout,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let accent = parse_hex_default(&config.accent);
    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    c.draw_glass_panel(
        (layout.card_width * inv) as f32,
        (layout.card_height * inv) as f32,
        config.effective_alpha("chase") as f32,
    );

    // Timer box
    let tr = layout.timer_rect.scaled(inv);
    let (tx, ty, tw, th) = (tr.x as f32, tr.y as f32, tr.w as f32, tr.h as f32);
    let (fill, border, fg, shown): (Rgba, Rgba, Rgba, f64) = if snap.running {
        (
            with_alpha(accent, 0.96),
            with_alpha(accent, 1.0),
            with_alpha(on_accent_fg(accent), 0.98),
            snap.elapsed,
        )
    } else {
        (
            (0.094, 0.094, 0.110, 0.88),
            (0.400, 0.400, 0.439, 0.68),
            (0.969, 0.969, 0.976, if snap.last_duration > 0.0 { 0.94 } else { 0.72 }),
            snap.last_duration,
        )
    };
    c.fill_and_stroke_rect(tx, ty, tw, th, fill, border, 0.9);

    let dot_x = tx + 6.5;
    let dot_y = ty + th / 2.0 - 2.2;
    if snap.running {
        c.fill_rect(dot_x, dot_y, 4.4, 4.4, fg);
    } else {
        c.stroke_rect(dot_x, dot_y, 4.4, 4.4, (0.616, 0.616, 0.663, 0.72), 0.9);
    }

    c.draw_text(
        &format_duration(shown),
        tx + 7.5 + (tw - 7.5) / 2.0,
        ty + th / 2.0 + 0.3,
        10.6,
        fg,
        &config.font,
        true,
        TextAlign::Center,
        false,
        None,
    );

    // Info strip
    if let Some(raw_ir) = layout.info_rect {
        let ir = raw_ir.scaled(inv);
        let (ix, iy, iw, ih) = (ir.x as f32, ir.y as f32, ir.w as f32, ir.h as f32);
        c.fill_and_stroke_rect(
            ix,
            iy,
            iw,
            ih,
            (0.094, 0.094, 0.110, 0.84),
            (0.149, 0.149, 0.173, 0.95),
            0.85,
        );
        let (info_txt, info_fg): (String, Rgba) = if snap.count() > 0 && config.chase_stats {
            (
                format!(
                    "#{} · avg {} · best {}",
                    snap.count(),
                    format_duration(snap.average()),
                    format_duration(snap.best())
                ),
                (0.871, 0.871, 0.890, 0.92),
            )
        } else {
            (
                format!(
                    "{} Start/Stop · {} Cancel · {} Reset",
                    config.chase_toggle_key, config.chase_cancel_key, config.chase_reset_key
                ),
                (0.616, 0.616, 0.663, 0.86),
            )
        };
        c.draw_text(
            &info_txt,
            ix + iw / 2.0,
            iy + ih / 2.0 + 0.2,
            7.2,
            info_fg,
            &config.font,
            false,
            TextAlign::Center,
            false,
            None,
        );
    }

    // Recent chase chips
    let best = snap.best();
    for (idx, (&dur, raw_r)) in snap.chases.iter().zip(layout.chips.iter()).enumerate() {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let is_best = snap.count() > 1 && (dur - best).abs() < 1e-6;
        let bg_a = if idx == 0 || is_best { 0.88 } else { 0.76 };
        c.fill_rect(rx, ry, rw, rh, (0.094, 0.094, 0.110, bg_a));
        if is_best {
            c.stroke_rect(rx, ry, rw, rh, with_alpha(accent, 0.90), 1.0);
            c.fill_rect(rx, ry + rh - 2.0, rw, 2.0, with_alpha(accent, 0.95));
        } else {
            c.stroke_rect(
                rx,
                ry,
                rw,
                rh,
                (0.400, 0.400, 0.439, if idx == 0 { 0.55 } else { 0.35 }),
                0.8,
            );
        }
        let alpha = if idx == 0 || is_best { 0.98 } else { 0.78 };
        c.draw_text(
            &format_duration(dur),
            rx + rw / 2.0,
            ry + rh / 2.0 + 0.2,
            7.6,
            (0.969, 0.969, 0.976, alpha),
            &config.font,
            idx == 0 || is_best,
            TextAlign::Center,
            false,
            None,
        );
    }
}

pub fn render_record_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &RecordSnapshot,
    config: &Config,
    layout: &RecordLayout,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    c.draw_glass_panel(
        (layout.card_width * inv) as f32,
        (layout.card_height * inv) as f32,
        config.effective_alpha("record") as f32,
    );

    let pr = layout.pill_rect.scaled(inv);
    let (rx, ry, rw, rh) = (pr.x as f32, pr.y as f32, pr.w as f32, pr.h as f32);
    let key = &config.record_toggle_key;

    let mut bottom_bar: Option<Rgba> = None;
    let (fill, border, fg, dot_color, label, solid_dot): (Rgba, Rgba, Rgba, Rgba, String, bool) =
        if snap.running && snap.over_warn {
            let fg = (0.043, 0.043, 0.051, 0.98);
            (
                (0.941, 0.698, 0.263, 0.97),
                (0.941, 0.698, 0.263, 1.0),
                fg,
                fg,
                format!("REC {}", format_clock(snap.elapsed)),
                true,
            )
        } else if snap.running {
            let fg = (0.043, 0.043, 0.051, 0.98);
            (
                (1.000, 0.200, 0.294, 0.96),
                (1.000, 0.200, 0.294, 1.0),
                fg,
                fg,
                format!("REC {}", format_clock(snap.elapsed)),
                true,
            )
        } else if snap.idle_pulsing {
            let t = (snap.pulse as f32).clamp(0.0, 1.0);
            if t > 0.10 {
                c.stroke_rect(rx - 1.5, ry - 1.5, rw + 3.0, rh + 3.0, (1.000, 0.200, 0.294, 0.34 * t), 1.5);
            }
            (
                mix_rgba((0.094, 0.094, 0.110, 0.88), (0.34, 0.06, 0.10, 0.96), t),
                mix_rgba((0.400, 0.400, 0.439, 0.68), (1.000, 0.200, 0.294, 0.98), t),
                (0.969, 0.969, 0.976, 0.88 + 0.11 * t),
                (1.000, 0.200, 0.294, 0.72 + 0.28 * t),
                format!("NO REC · {key}"),
                false,
            )
        } else if snap.auto_mode && snap.auto_armed {
            bottom_bar = Some((0.310, 0.816, 0.541, 0.92));
            (
                (0.094, 0.094, 0.110, 0.90),
                (0.400, 0.400, 0.439, 0.72),
                (0.969, 0.969, 0.976, 0.96),
                (0.310, 0.816, 0.541, 0.98),
                format!("AUTO · {key}"),
                true,
            )
        } else if snap.auto_mode {
            let fg = (0.616, 0.616, 0.663, 0.88);
            (
                (0.094, 0.094, 0.110, 0.84),
                (0.149, 0.149, 0.173, 0.92),
                fg,
                fg,
                format!("AUTO · {key}"),
                false,
            )
        } else {
            let fg = (0.616, 0.616, 0.663, 0.88);
            (
                (0.094, 0.094, 0.110, 0.84),
                (0.149, 0.149, 0.173, 0.92),
                fg,
                fg,
                format!("IDLE · {key}"),
                false,
            )
        };

    c.fill_and_stroke_rect(rx, ry, rw, rh, fill, border, 1.0);
    if let Some(bb) = bottom_bar {
        c.fill_rect(rx, ry + rh - 2.0, rw, 2.0, bb);
    }

    let sq_x = rx + 6.8;
    let sq_y = ry + rh / 2.0 - 2.4;
    if solid_dot {
        c.fill_rect(sq_x, sq_y, 4.8, 4.8, dot_color);
    } else {
        c.stroke_rect(sq_x, sq_y, 4.8, 4.8, dot_color, 1.1);
    }

    c.draw_text(
        &label,
        rx + 8.5 + (rw - 8.5) / 2.0,
        ry + rh / 2.0 + 0.2,
        if snap.running { 9.2 } else { 8.3 },
        fg,
        &config.font,
        true,
        TextAlign::Center,
        false,
        None,
    );

    if let Some(raw_br) = layout.badge_rect {
        let br = raw_br.scaled(inv);
        let (bx, by, bw, bh) = (br.x as f32, br.y as f32, br.w as f32, br.h as f32);
        let (bfill, bborder, bfg, btext, draw_arrow): (Rgba, Rgba, Rgba, String, bool) =
            if !snap.status.is_empty() {
                (
                    (0.22, 0.06, 0.08, 0.92),
                    (1.000, 0.420, 0.463, 0.80),
                    (1.000, 0.420, 0.463, 0.98),
                    "REC ERR".to_string(),
                    false,
                )
            } else if !snap.audio_hint.is_empty() {
                let is_del = snap.audio_hint.starts_with("DEL");
                (
                    (0.094, 0.094, 0.110, 0.90),
                    if is_del { (0.941, 0.698, 0.263, 0.82) } else { (0.310, 0.816, 0.541, 0.72) },
                    if is_del { (0.941, 0.698, 0.263, 0.98) } else { (0.969, 0.969, 0.976, 0.96) },
                    snap.audio_hint.clone(),
                    false,
                )
            } else {
                (
                    (0.094, 0.094, 0.110, 0.90),
                    (0.400, 0.400, 0.439, 0.72),
                    (0.969, 0.969, 0.976, 0.96),
                    format!("{} UP", snap.queued_uploads),
                    true,
                )
            };

        c.fill_and_stroke_rect(bx, by, bw, bh, bfill, bborder, 0.95);
        let text_cx = if draw_arrow {
            let ax = bx + 9.5;
            let ay = by + bh / 2.0;
            let col = (0.498, 0.698, 1.000, 0.96);
            c.stroke_line(ax, ay + 3.4, ax, ay - 3.0, col, 1.4, LineCap::Square);
            c.stroke_line(ax - 2.6, ay - 0.6, ax, ay - 3.4, col, 1.4, LineCap::Square);
            c.stroke_line(ax, ay - 3.4, ax + 2.6, ay - 0.6, col, 1.4, LineCap::Square);
            bx + 6.5 + (bw - 6.5) / 2.0
        } else {
            bx + bw / 2.0
        };
        c.draw_text(
            &btext,
            text_cx,
            by + bh / 2.0 + 0.2,
            7.2,
            bfg,
            &config.font,
            true,
            TextAlign::Center,
            false,
            None,
        );
    }
}
