//! Recent Form strip & Home Stats & Streaks Board renderers (1:1 parity with HistoryRenderer & StatsRenderer).

use et_core::colors::Rgba;
use et_core::config::Config;
use et_core::history::{HistoryCell, HistorySnapshot, HomeStatsSnapshot, StreakInfo};
use et_core::layout::{HistoryLayout, Rect, StatsLayout, SHADOW};
use tiny_skia::{LineCap, Pixmap};

use crate::canvas::{Canvas, TextAlign, TextEngine};
use crate::sigil::draw_role_mark;

fn palette_colors(palette: &str, result: &str) -> (Rgba, Rgba, Option<Rgba>) {
    match (palette, result) {
        ("cvd", "win") => ((0.373, 0.690, 1.000, 0.96), (0.043, 0.043, 0.051, 0.95), None),
        ("cvd", "draw") => ((0.616, 0.616, 0.663, 0.94), (0.043, 0.043, 0.051, 0.95), None),
        ("cvd", _) => ((1.000, 0.651, 0.302, 0.96), (0.043, 0.043, 0.051, 0.95), None),
        ("mono", "win") => (
            (0.880, 0.890, 0.920, 0.92),
            (0.045, 0.050, 0.065, 0.96),
            Some((1.0, 1.0, 1.0, 0.34)),
        ),
        ("mono", "draw") => (
            (0.480, 0.500, 0.550, 0.84),
            (0.045, 0.050, 0.065, 0.96),
            Some((1.0, 1.0, 1.0, 0.22)),
        ),
        ("mono", _) => (
            (0.130, 0.145, 0.180, 0.88),
            (0.870, 0.880, 0.910, 0.88),
            Some((1.0, 1.0, 1.0, 0.26)),
        ),
        (_, "win") => ((0.310, 0.816, 0.541, 0.96), (0.043, 0.043, 0.051, 0.95), None),
        (_, "draw") => ((0.616, 0.616, 0.663, 0.94), (0.043, 0.043, 0.051, 0.95), None),
        _ => ((1.000, 0.420, 0.463, 0.96), (0.043, 0.043, 0.051, 0.95), None),
    }
}

pub fn render_history_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &HistorySnapshot,
    config: &Config,
    layout: &HistoryLayout,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let cw = (layout.card_width * inv) as f32;
    let ch = (layout.card_height * inv) as f32;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    let hist_alpha = config.effective_alpha("history") as f32;
    c.draw_glass_panel(cw, ch, hist_alpha);

    if let Some(hy) = layout.header_y {
        let center_y = (hy * inv) as f32;
        let draws_part = if snap.draws() > 0 {
            format!("{}–", snap.draws())
        } else {
            String::new()
        };
        let role_tag = match config.history_role.as_str() {
            "survivor" => "Recent survivor form",
            "killer" => "Recent killer form",
            _ => "Recent form",
        };
        let head = format!(
            "{role_tag} · {}–{draws_part}{} · last {}, newest left",
            snap.wins(),
            snap.losses(),
            snap.cells.len()
        );
        let ds = hist_alpha <= 0.05;
        let w_used = c.draw_text(
            &head,
            8.0,
            center_y,
            8.4,
            (0.96, 0.96, 0.98, 0.92),
            &config.font,
            true,
            TextAlign::Left,
            ds,
            None,
        );
        let sub = if snap.draws() > 0 {
            "line = new day · cut corner = lost · grey = draw"
        } else {
            "line = new day · cut corner = lost"
        };
        if 8.0 + w_used + 10.0 < cw - 140.0 {
            c.draw_text(
                sub,
                8.0 + w_used + 8.0,
                center_y,
                7.8,
                (0.85, 0.85, 0.90, 0.62),
                &config.font,
                false,
                TextAlign::Left,
                ds,
                None,
            );
        }
    }

    if snap.cells.is_empty() {
        let hint = if snap.status.is_empty() {
            "Save API token in Settings"
        } else {
            snap.status.as_str()
        };
        let cy = ((layout.cell_y + layout.cell_size / 2.0) * inv) as f32;
        c.draw_text(
            &format!("Entity Tracker · {hint}"),
            8.0,
            cy,
            8.2,
            (0.871, 0.871, 0.890, 0.86),
            &config.font,
            false,
            TextAlign::Left,
            hist_alpha <= 0.05,
            None,
        );
        return;
    }

    let cell_y = (layout.cell_y * inv) as f32;
    let cell_sz = (layout.cell_size * inv) as f32;
    for &raw_div in &layout.dividers {
        let div_x = (raw_div * inv) as f32;
        let div_h = cell_sz * 0.86;
        let div_y = cell_y + (cell_sz - div_h) / 2.0;
        c.stroke_line(
            div_x,
            div_y,
            div_x,
            div_y + div_h,
            (0.400, 0.400, 0.439, 0.85),
            1.0,
            LineCap::Butt,
        );
    }

    for (cell, raw_r) in snap.cells.iter().zip(layout.cells.iter()) {
        let r = raw_r.scaled(inv);
        let (rx, ry, rw, rh) = (r.x as f32, r.y as f32, r.w as f32, r.h as f32);
        let (fill, fg, border) = palette_colors(&config.history_palette, &cell.result);
        let cut = cell.result == "loss";
        if hist_alpha <= 0.05 {
            c.draw_cut_corner_cell(rx, ry + 1.0, rw, rh, cut, (0.0, 0.0, 0.0, 0.42), None, 0.0);
        }
        c.draw_cut_corner_cell(rx, ry, rw, rh, cut, fill, border, 0.9);
        draw_role_mark(&mut c, &cell.role, rx + rw / 2.0, ry + rh / 2.0, rw * 0.715, fg);
    }
}

fn period_badge(period: &str) -> &'static str {
    match period {
        "today" => "TODAY",
        "week" => "WEEK",
        "last-week" => "LAST WK",
        "month" => "MONTH",
        _ => "ALL",
    }
}

pub fn render_stats_overlay(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &HomeStatsSnapshot,
    config: &Config,
    layout: &StatsLayout,
) {
    render_stats_overlay_with_matchups(pixmap, text, snap, &[], config, layout);
}

pub fn render_stats_overlay_with_matchups(
    pixmap: &mut Pixmap,
    text: &mut TextEngine,
    snap: &HomeStatsSnapshot,
    matchups: &[et_core::history::KillerMatchupStat],
    config: &Config,
    layout: &StatsLayout,
) {
    pixmap.fill(tiny_skia::Color::TRANSPARENT);
    let scale = layout.scale as f32;
    let inv = 1.0 / layout.scale;
    let cw = (layout.card_width * inv) as f32;
    let ch = (layout.card_height * inv) as f32;
    let mut c = Canvas::new(pixmap, text, scale, SHADOW as f32, SHADOW as f32);

    let stats_alpha = config.effective_alpha("stats") as f32;
    c.draw_glass_panel(cw, ch, stats_alpha);

    if !snap.has_token {
        let hint = if snap.status.is_empty() {
            "Save API token in Settings"
        } else {
            snap.status.as_str()
        };
        c.draw_text(
            &format!("Entity Tracker Stats · {hint}"),
            cw / 2.0,
            ch / 2.0,
            8.2,
            (0.871, 0.871, 0.890, 0.88),
            &config.font,
            false,
            TextAlign::Center,
            stats_alpha <= 0.05,
            None,
        );
        return;
    }

    for (key, raw_r) in layout.card_keys.iter().zip(layout.card_rects.iter()) {
        let r = raw_r.scaled(inv);
        if key == "session" {
            draw_session_card(&mut c, snap, r, &config.font);
        } else {
            draw_streak_card(&mut c, snap, key, r, &config.font);
        }
    }

    if let Some(raw_r) = layout.survivor_strip_rect {
        draw_role_strip(&mut c, "survivor", &snap.recent_survivor, raw_r.scaled(inv), config);
    }
    if let Some(raw_r) = layout.killer_strip_rect {
        draw_role_strip(&mut c, "killer", &snap.recent_killer, raw_r.scaled(inv), config);
    }
    if let Some(raw_r) = layout.matchup_strip_rect {
        draw_matchup_strip(&mut c, matchups, raw_r.scaled(inv), &config.font);
    }
}

fn draw_matchup_strip(
    c: &mut Canvas<'_>,
    matchups: &[et_core::history::KillerMatchupStat],
    rect: Rect,
    font: &str,
) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    draw_tile_frame(c, rect, None, Some((0.173, 0.812, 0.722, 0.92)));
    let cy = ry + rh / 2.0;
    c.draw_text(
        "TOP MATCHUPS",
        rx + 8.0,
        cy,
        5.9,
        (0.616, 0.616, 0.663, 0.94),
        font,
        true,
        TextAlign::Left,
        false,
        None,
    );
    if matchups.is_empty() {
        c.draw_text(
            "Waiting for killer match data…",
            rx + rw - 7.0,
            cy,
            6.1,
            (0.616, 0.616, 0.663, 0.75),
            font,
            false,
            TextAlign::Right,
            false,
            None,
        );
        return;
    }

    let mut parts = Vec::new();
    for m in matchups.iter().take(3) {
        parts.push(format!(
            "{} {}% ({})",
            m.killer_name.to_uppercase(),
            m.rate_pct.round() as i32,
            m.matches
        ));
    }
    let summary = parts.join("  ·  ");
    c.draw_text(
        &summary,
        rx + rw - 7.0,
        cy,
        6.4,
        (0.969, 0.969, 0.976, 0.95),
        font,
        true,
        TextAlign::Right,
        false,
        Some((rw - 76.0).max(80.0)),
    );
}

fn draw_tile_frame(c: &mut Canvas<'_>, rect: Rect, top_accent: Option<Rgba>, left_accent: Option<Rgba>) {
    let (rx, ry, rw, rh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    c.fill_and_stroke_rect(rx, ry, rw, rh, (0.067, 0.067, 0.078, 0.90), (0.149, 0.149, 0.173, 0.96), 0.9);
    if let Some(ta) = top_accent {
        c.fill_rect(rx + 0.5, ry + 0.5, rw - 1.0, 2.0, ta);
    }
    if let Some(la) = left_accent {
        c.fill_rect(rx + 0.5, ry + 0.5, 2.0, rh - 1.0, la);
    }
}

fn draw_streak_card(c: &mut Canvas<'_>, snap: &HomeStatsSnapshot, key: &str, rect: Rect, font: &str) {
    let (rx, ry, rw) = (rect.x as f32, rect.y as f32, rect.w as f32);
    let (st, title, neutral_accent, right_badge, right_color): (&StreakInfo, &str, Rgba, String, Rgba) =
        if key == "survivor" {
            let badge = snap
                .survivor
                .rate_pct
                .map(|r| format!("{}%", r.round_ties_even() as i32))
                .unwrap_or_else(|| "—".to_string());
            (
                &snap.survivor_streak,
                "SURVIVOR",
                (0.498, 0.698, 1.000, 0.92),
                badge,
                (0.498, 0.698, 1.000, 0.95),
            )
        } else if key == "killer" {
            let badge = snap
                .killer
                .rate_pct
                .map(|r| format!("{}%", r.round_ties_even() as i32))
                .unwrap_or_else(|| "—".to_string());
            (
                &snap.killer_streak,
                "KILLER",
                (1.000, 0.200, 0.294, 0.92),
                badge,
                (1.000, 0.420, 0.463, 0.95),
            )
        } else {
            (
                &snap.overall,
                "OVERALL",
                (0.941, 0.698, 0.263, 0.92),
                period_badge(&snap.period).to_string(),
                (0.616, 0.616, 0.663, 0.90),
            )
        };

    let (stripe_col, val_text, val_col, sub_text): (Rgba, String, Rgba, &str) =
        if st.current > 0 && st.current_type == "win" {
            (
                (0.310, 0.816, 0.541, 0.96),
                format!("{}W", st.current),
                (0.310, 0.816, 0.541, 0.98),
                "WIN RUN",
            )
        } else if st.current > 0 && st.current_type == "loss" {
            (
                (1.000, 0.420, 0.463, 0.96),
                format!("{}L", st.current),
                (1.000, 0.420, 0.463, 0.98),
                "LOSS RUN",
            )
        } else {
            (neutral_accent, "0".to_string(), (0.871, 0.871, 0.890, 0.86), "EVEN")
        };

    draw_tile_frame(c, rect, Some(stripe_col), None);

    let head_y = ry + 10.5;
    if key == "survivor" || key == "killer" {
        draw_role_mark(c, key, rx + 10.5, head_y, 8.6, neutral_accent);
    } else {
        let cx = rx + 10.0;
        let r = 3.5;
        c.fill_polygon(
            &[(cx, head_y - r), (cx + r, head_y), (cx, head_y + r), (cx - r, head_y)],
            neutral_accent,
        );
    }

    c.draw_text(title, rx + 17.5, head_y, 6.1, (0.616, 0.616, 0.663, 0.95), font, true, TextAlign::Left, false, None);
    c.draw_text(&right_badge, rx + rw - 6.5, head_y, 6.1, right_color, font, true, TextAlign::Right, false, None);

    let num_y = ry + 25.0;
    let num_w = c.draw_text(&val_text, rx + 7.0, num_y, 13.0, val_col, font, true, TextAlign::Left, false, None);
    if rw - (num_w + 18.0) >= 34.0 {
        c.draw_text(
            sub_text,
            rx + 7.0 + num_w + 5.0,
            num_y + 2.0,
            5.5,
            (0.616, 0.616, 0.663, 0.85),
            font,
            true,
            TextAlign::Left,
            false,
            None,
        );
    }

    let sep_y = ry + 34.5;
    c.stroke_line(rx + 5.0, sep_y, rx + rw - 5.0, sep_y, (0.149, 0.149, 0.173, 0.82), 0.8, LineCap::Butt);

    let foot_y = ry + 42.2;
    c.draw_text(&format!("HIGH {}", st.best), rx + 7.0, foot_y, 6.0, (0.310, 0.816, 0.541, 0.92), font, true, TextAlign::Left, false, None);
    c.draw_text(&format!("LOW {}", st.worst), rx + rw - 7.0, foot_y, 6.0, (1.000, 0.420, 0.463, 0.92), font, true, TextAlign::Right, false, None);
}

fn draw_session_card(c: &mut Canvas<'_>, snap: &HomeStatsSnapshot, rect: Rect, font: &str) {
    let (rx, ry, rw) = (rect.x as f32, rect.y as f32, rect.w as f32);
    let (w, d, l) = (snap.today_wins, snap.today_draws, snap.today_losses);
    let total = w + d + l;
    let accent: Rgba = if w > l {
        (0.310, 0.816, 0.541, 0.96)
    } else if l > w {
        (1.000, 0.420, 0.463, 0.96)
    } else {
        (0.941, 0.698, 0.263, 0.92)
    };

    draw_tile_frame(c, rect, Some(accent), None);
    let head_y = ry + 10.5;
    c.fill_rect(rx + 7.5, head_y - 2.3, 4.6, 4.6, accent);
    c.draw_text("TODAY", rx + 16.0, head_y, 6.1, (0.616, 0.616, 0.663, 0.95), font, true, TextAlign::Left, false, None);
    c.draw_text(&format!("{total}G"), rx + rw - 6.5, head_y, 6.1, (0.616, 0.616, 0.663, 0.90), font, true, TextAlign::Right, false, None);

    let rec_text = if d > 0 { format!("{w}–{d}–{l}") } else { format!("{w}–{l}") };
    c.draw_text(
        &rec_text,
        rx + 7.0,
        ry + 25.0,
        if d > 0 { 11.8 } else { 13.0 },
        if total > 0 { accent } else { (0.871, 0.871, 0.890, 0.80) },
        font,
        true,
        TextAlign::Left,
        false,
        None,
    );

    let sep_y = ry + 34.5;
    c.stroke_line(rx + 5.0, sep_y, rx + rw - 5.0, sep_y, (0.149, 0.149, 0.173, 0.82), 0.8, LineCap::Butt);

    let foot_y = ry + 42.2;
    c.draw_text(&format!("BEST {}", snap.today_best_run), rx + 7.0, foot_y, 6.0, (0.310, 0.816, 0.541, 0.92), font, true, TextAlign::Left, false, None);
    c.draw_text("SESSION", rx + rw - 7.0, foot_y, 5.8, (0.616, 0.616, 0.663, 0.82), font, true, TextAlign::Right, false, None);
}

fn draw_role_strip(c: &mut Canvas<'_>, role: &str, cells: &[HistoryCell], rect: Rect, config: &Config) {
    let (rx, ry, rw) = (rect.x as f32, rect.y as f32, rect.w as f32);
    let is_surv = role == "survivor";
    let accent: Rgba = if is_surv {
        (0.498, 0.698, 1.000, 0.95)
    } else {
        (1.000, 0.200, 0.294, 0.95)
    };
    draw_tile_frame(c, rect, None, Some(accent));

    let head_y = ry + 9.8;
    draw_role_mark(c, role, rx + 11.5, head_y, 8.2, accent);
    c.draw_text(
        if is_surv { "RECENT SURVIVOR" } else { "RECENT KILLER" },
        rx + 18.5,
        head_y,
        5.9,
        (0.871, 0.871, 0.890, 0.94),
        &config.font,
        true,
        TextAlign::Left,
        false,
        None,
    );

    let wins = cells.iter().filter(|x| x.result == "win").count();
    let draws = cells.iter().filter(|x| x.result == "draw").count();
    let losses = cells.iter().filter(|x| x.result == "loss").count();
    let rec_lbl = if draws > 0 {
        format!("{wins}–{draws}–{losses}")
    } else if !cells.is_empty() {
        format!("{wins}–{losses}")
    } else {
        "—".to_string()
    };
    c.draw_text(&rec_lbl, rx + rw - 6.5, head_y, 6.1, (0.616, 0.616, 0.663, 0.92), &config.font, true, TextAlign::Right, false, None);

    let strip_y = ry + 18.0;
    let cell_sz = 13.5_f32;
    let gap = 2.5_f32;
    if cells.is_empty() {
        c.draw_text(
            "No recent trials",
            rx + 9.0,
            strip_y + cell_sz / 2.0,
            6.2,
            (0.616, 0.616, 0.663, 0.72),
            &config.font,
            false,
            TextAlign::Left,
            false,
            None,
        );
        return;
    }

    let avail_w = rw - 15.0;
    let max_cells = (((avail_w + gap) / (cell_sz + gap)).floor() as usize)
        .min(cells.len())
        .max(1);
    let mut cx = rx + 8.5;
    for cell in &cells[..max_cells] {
        let (fill, fg, border) = palette_colors(&config.history_palette, &cell.result);
        c.draw_cut_corner_cell(cx, strip_y, cell_sz, cell_sz, cell.result == "loss", fill, border, 0.8);
        draw_role_mark(c, &cell.role, cx + cell_sz / 2.0, strip_y + cell_sz / 2.0, cell_sz * 0.70, fg);
        cx += cell_sz + gap;
    }
}
