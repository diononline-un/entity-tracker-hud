//! Reusable 0 px Seamless Tiling widget renderers and hit rectangles for `et-settings`.

use et_core::colors::{
    Rgb, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_GOOD, ET_ON_SIGNAL, ET_PANEL, ET_PANEL_2,
    ET_PANEL_HI, ET_TEXT, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_render::canvas::{Canvas, TextAlign};

pub const ET_TOPBAR_BG: Rgb = (0x0a as f32 / 255.0, 0x0a as f32 / 255.0, 0x0c as f32 / 255.0);
pub const ET_ACTIVE_BG: Rgb = (0x3d as f32 / 255.0, 0x10 as f32 / 255.0, 0x18 as f32 / 255.0);
pub const ET_DANGER_BORDER: Rgb = (0x8b as f32 / 255.0, 0x0a as f32 / 255.0, 0x1a as f32 / 255.0);
pub const ET_DANGER_BG: Rgb = (0x2b as f32 / 255.0, 0x0d as f32 / 255.0, 0x13 as f32 / 255.0);
pub const ET_DANGER_TEXT: Rgb = (0xff as f32 / 255.0, 0x6b as f32 / 255.0, 0x76 as f32 / 255.0);

#[derive(Debug, Clone, Copy, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Standard,
    Primary,
    Danger,
    Close,
    TileSelect { active: bool },
}

#[allow(clippy::too_many_arguments)]
pub fn draw_button(
    c: &mut Canvas<'_>,
    rect: Rect,
    label: &str,
    font: &str,
    style: ButtonStyle,
    hovered: bool,
    enabled: bool,
) {
    let alpha_mul = if enabled { 1.0 } else { 0.45 };
    match style {
        ButtonStyle::Standard => {
            let bg = if hovered && enabled { ET_PANEL_HI } else { ET_PANEL_2 };
            let fg = if hovered && enabled { ET_TEXT_BRIGHT } else { ET_TEXT };
            c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
            c.stroke_rect(
                rect.x + 0.5,
                rect.y + 0.5,
                (rect.w - 1.0).max(1.0),
                (rect.h - 1.0).max(1.0),
                (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, alpha_mul),
                1.0,
            );
            c.draw_text(
                label,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                11.5,
                (fg.0, fg.1, fg.2, alpha_mul),
                font,
                true,
                TextAlign::Center,
                false,
                Some(rect.w - 10.0),
            );
        }
        ButtonStyle::Primary => {
            let bg = if hovered && enabled {
                (1.0, 0x4d as f32 / 255.0, 0x62 as f32 / 255.0)
            } else {
                ET_BLOOD
            };
            c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, alpha_mul));
            c.draw_text(
                label,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                11.0,
                (ET_ON_SIGNAL.0, ET_ON_SIGNAL.1, ET_ON_SIGNAL.2, 1.0),
                font,
                true,
                TextAlign::Center,
                false,
                Some(rect.w - 10.0),
            );
        }
        ButtonStyle::Danger => {
            let bg = if hovered && enabled { ET_DANGER_BG } else { ET_PANEL_2 };
            let border = if hovered && enabled { ET_BLOOD } else { ET_DANGER_BORDER };
            let fg = if hovered && enabled { ET_TEXT_BRIGHT } else { ET_DANGER_TEXT };
            c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
            c.stroke_rect(
                rect.x + 0.5,
                rect.y + 0.5,
                (rect.w - 1.0).max(1.0),
                (rect.h - 1.0).max(1.0),
                (border.0, border.1, border.2, alpha_mul),
                1.0,
            );
            c.draw_text(
                label,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                11.5,
                (fg.0, fg.1, fg.2, alpha_mul),
                font,
                true,
                TextAlign::Center,
                false,
                Some(rect.w - 10.0),
            );
        }
        ButtonStyle::Close => {
            if hovered {
                c.fill_rect(rect.x, rect.y, rect.w, rect.h, (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 1.0));
                c.stroke_rect(
                    rect.x + 0.5,
                    rect.y + 0.5,
                    (rect.w - 1.0).max(1.0),
                    (rect.h - 1.0).max(1.0),
                    (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 1.0),
                    1.0,
                );
            }
            let fg = if hovered { ET_TEXT_BRIGHT } else { ET_TEXT_DIM };
            c.draw_text(
                label,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                14.0,
                (fg.0, fg.1, fg.2, 1.0),
                font,
                false,
                TextAlign::Center,
                false,
                None,
            );
        }
        ButtonStyle::TileSelect { active } => {
            let bg = if active {
                ET_ACTIVE_BG
            } else if hovered {
                ET_PANEL_HI
            } else {
                ET_PANEL_2
            };
            let fg = if active || hovered { ET_TEXT_BRIGHT } else { ET_TEXT };
            c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
            c.stroke_rect(
                rect.x + rect.w - 0.5,
                rect.y,
                1.0,
                rect.h,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
                1.0,
            );
            if active {
                c.fill_rect(
                    rect.x,
                    rect.y + rect.h - 2.0,
                    rect.w,
                    2.0,
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
                );
            }
            c.draw_text(
                label,
                rect.x + rect.w * 0.5,
                rect.y + rect.h * 0.5,
                11.5,
                (fg.0, fg.1, fg.2, 1.0),
                font,
                true,
                TextAlign::Center,
                false,
                Some(rect.w - 8.0),
            );
        }
    }
}

pub fn draw_switch(c: &mut Canvas<'_>, rect: Rect, active: bool, hovered: bool) {
    let bg = if active {
        ET_ACTIVE_BG
    } else if hovered {
        ET_PANEL_HI
    } else {
        ET_PANEL_2
    };
    let border = if active {
        ET_BLOOD
    } else if hovered {
        ET_TEXT_DIM
    } else {
        ET_BORDER_STRONG
    };
    c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
    c.stroke_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        (border.0, border.1, border.2, 1.0),
        1.0,
    );
    let knob_w = (rect.w * 0.44).round();
    let knob_h = (rect.h - 4.0).max(4.0);
    let kx = if active {
        rect.x + rect.w - knob_w - 2.0
    } else {
        rect.x + 2.0
    };
    let ky = rect.y + 2.0;
    let knob_col = if active { ET_TEXT_BRIGHT } else { ET_TEXT_DIM };
    c.fill_rect(kx, ky, knob_w, knob_h, (knob_col.0, knob_col.1, knob_col.2, 1.0));
}

#[allow(clippy::too_many_arguments)]
pub fn draw_slider(
    c: &mut Canvas<'_>,
    track_rect: Rect,
    value: f64,
    min: f64,
    max: f64,
    value_label: &str,
    font: &str,
    hovered: bool,
    dragging: bool,
) {
    let frac = ((value - min) / (max - min).max(1e-6)).clamp(0.0, 1.0) as f32;
    let value_col_w = 46.0_f32;
    let bar_w = (track_rect.w - value_col_w - 8.0).max(40.0);
    let bar_h = 8.0_f32;
    let bar_x = track_rect.x;
    let bar_y = track_rect.y + (track_rect.h - bar_h) * 0.5;

    c.fill_rect(
        bar_x,
        bar_y,
        bar_w,
        bar_h,
        (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 1.0),
    );
    let fill_w = (bar_w * frac).max(0.0);
    if fill_w > 0.5 {
        c.fill_rect(
            bar_x,
            bar_y,
            fill_w,
            bar_h,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
        );
    }

    let knob_w = 12.0_f32;
    let knob_h = 16.0_f32;
    let kx = (bar_x + bar_w * frac - knob_w * 0.5).clamp(bar_x, bar_x + bar_w - knob_w);
    let ky = track_rect.y + (track_rect.h - knob_h) * 0.5;
    c.fill_rect(
        kx,
        ky,
        knob_w,
        knob_h,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
    );
    let border_col = if dragging || hovered { ET_BLOOD } else { ET_BG };
    c.stroke_rect(
        kx + 0.5,
        ky + 0.5,
        knob_w - 1.0,
        knob_h - 1.0,
        (border_col.0, border_col.1, border_col.2, 1.0),
        1.5,
    );

    c.draw_text(
        value_label,
        track_rect.x + track_rect.w,
        track_rect.y + track_rect.h * 0.5,
        11.5,
        (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
        font,
        true,
        TextAlign::Right,
        false,
        Some(value_col_w),
    );
}

#[allow(clippy::too_many_arguments)]
pub fn draw_dropdown_box(
    c: &mut Canvas<'_>,
    rect: Rect,
    current_label: &str,
    font: &str,
    hovered: bool,
    open: bool,
) {
    let bg = if open || hovered { ET_PANEL_HI } else { ET_PANEL_2 };
    let border = if open { ET_BLOOD } else { ET_BORDER_STRONG };
    let fg = if open || hovered { ET_TEXT_BRIGHT } else { ET_TEXT };
    c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
    c.stroke_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        (border.0, border.1, border.2, 1.0),
        1.0,
    );
    c.draw_text(
        current_label,
        rect.x + 8.0,
        rect.y + rect.h * 0.5,
        11.5,
        (fg.0, fg.1, fg.2, 1.0),
        font,
        false,
        TextAlign::Left,
        false,
        Some((rect.w - 26.0).max(16.0)),
    );
    // Caret ▾ / ▴
    let cx = rect.x + rect.w - 11.0;
    let cy = rect.y + rect.h * 0.5;
    let caret = if open {
        [(cx - 3.5, cy + 2.0), (cx + 3.5, cy + 2.0), (cx, cy - 2.5)]
    } else {
        [(cx - 3.5, cy - 2.0), (cx + 3.5, cy - 2.0), (cx, cy + 2.5)]
    };
    c.fill_polygon(&caret, (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.95));
}

#[allow(clippy::too_many_arguments)]
pub fn draw_text_entry(
    c: &mut Canvas<'_>,
    rect: Rect,
    text: &str,
    placeholder: &str,
    masked: bool,
    focused: bool,
    font: &str,
) {
    let bg = if focused { ET_PANEL_HI } else { ET_PANEL_2 };
    let border = if focused { ET_BLOOD } else { ET_BORDER_STRONG };
    c.fill_rect(rect.x, rect.y, rect.w, rect.h, (bg.0, bg.1, bg.2, 1.0));
    c.stroke_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        (border.0, border.1, border.2, 1.0),
        if focused { 1.5 } else { 1.0 },
    );

    let shown = if text.is_empty() {
        placeholder.to_string()
    } else if masked {
        "•".repeat(text.chars().count().min(36))
    } else {
        text.to_string()
    };
    let fg = if text.is_empty() { ET_TEXT_DIM } else { ET_TEXT_BRIGHT };
    let w_drawn = c.draw_text(
        &shown,
        rect.x + 8.0,
        rect.y + rect.h * 0.5,
        11.5,
        (fg.0, fg.1, fg.2, 1.0),
        font,
        false,
        TextAlign::Left,
        false,
        Some((rect.w - 16.0).max(16.0)),
    );
    if focused {
        let caret_x = if text.is_empty() {
            rect.x + 8.0
        } else {
            (rect.x + 8.0 + w_drawn + 1.5).min(rect.x + rect.w - 6.0)
        };
        c.fill_rect(
            caret_x,
            rect.y + 6.0,
            1.5,
            rect.h - 12.0,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 0.95),
        );
    }
}

pub fn draw_live_pill(c: &mut Canvas<'_>, rect: Rect, synced: bool, font: &str) {
    c.fill_rect(
        rect.x,
        rect.y,
        rect.w,
        rect.h,
        (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0),
    );
    let border = if synced {
        (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 0.55)
    } else {
        (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0)
    };
    c.stroke_rect(
        rect.x + 0.5,
        rect.y + 0.5,
        (rect.w - 1.0).max(1.0),
        (rect.h - 1.0).max(1.0),
        border,
        1.0,
    );
    let dot_col = if synced { ET_GOOD } else { ET_TEXT_DIM };
    c.fill_rect(
        rect.x + 8.0,
        rect.y + rect.h * 0.5 - 3.0,
        6.0,
        6.0,
        (dot_col.0, dot_col.1, dot_col.2, 1.0),
    );
    let fg = if synced { ET_TEXT } else { ET_TEXT_DIM };
    let label = if synced { "API synced" } else { "Local mode" };
    c.draw_text(
        label,
        rect.x + 19.0,
        rect.y + rect.h * 0.5,
        10.5,
        (fg.0, fg.1, fg.2, 1.0),
        font,
        false,
        TextAlign::Left,
        false,
        None,
    );
}

pub fn draw_space_header(
    c: &mut Canvas<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    title: &str,
    right_hint: Option<&str>,
    rubric: bool,
    font: &str,
) {
    c.fill_rect(x, y, w, h, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
    c.fill_rect(
        x,
        y + h - 1.0,
        w,
        1.0,
        (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
    );
    let (shown, sz, col) = if rubric {
        (title.to_uppercase(), 10.0, ET_TEXT_DIM)
    } else {
        (title.to_string(), 12.0, ET_TEXT_BRIGHT)
    };
    let title_max = if right_hint.is_some() {
        (w - 190.0).max(80.0)
    } else {
        (w - 32.0).max(80.0)
    };
    c.draw_text(
        &shown,
        x + 14.0,
        y + h * 0.5,
        sz,
        (col.0, col.1, col.2, 1.0),
        font,
        true,
        TextAlign::Left,
        false,
        Some(title_max),
    );
    if let Some(hint) = right_hint {
        c.draw_text(
            hint,
            x + w - 14.0,
            y + h * 0.5,
            10.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Right,
            false,
            Some(220.0),
        );
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_popup_menu(
    c: &mut Canvas<'_>,
    popup_rect: Rect,
    items: &[String],
    selected_idx: usize,
    scroll_offset: usize,
    visible_rows: usize,
    row_h: f32,
    hover_row: Option<usize>,
    font: &str,
) {
    c.fill_rect(
        popup_rect.x,
        popup_rect.y,
        popup_rect.w,
        popup_rect.h,
        (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 0.99),
    );
    c.stroke_rect(
        popup_rect.x + 0.5,
        popup_rect.y + 0.5,
        (popup_rect.w - 1.0).max(1.0),
        (popup_rect.h - 1.0).max(1.0),
        (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 1.0),
        1.0,
    );
    let end = (scroll_offset + visible_rows).min(items.len());
    for (vis_i, idx) in (scroll_offset..end).enumerate() {
        let ry = popup_rect.y + 1.0 + vis_i as f32 * row_h;
        let is_sel = idx == selected_idx;
        let is_hov = hover_row == Some(idx);
        if is_sel {
            c.fill_rect(
                popup_rect.x + 1.0,
                ry,
                popup_rect.w - 2.0,
                row_h,
                (ET_ACTIVE_BG.0, ET_ACTIVE_BG.1, ET_ACTIVE_BG.2, 1.0),
            );
            c.fill_rect(
                popup_rect.x + 1.0,
                ry,
                2.0,
                row_h,
                (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            );
        } else if is_hov {
            c.fill_rect(
                popup_rect.x + 1.0,
                ry,
                popup_rect.w - 2.0,
                row_h,
                (ET_PANEL_HI.0, ET_PANEL_HI.1, ET_PANEL_HI.2, 1.0),
            );
        }
        let fg = if is_sel || is_hov {
            ET_TEXT_BRIGHT
        } else {
            ET_TEXT
        };
        c.draw_text(
            &items[idx],
            popup_rect.x + 10.0,
            ry + row_h * 0.5,
            11.0,
            (fg.0, fg.1, fg.2, 1.0),
            font,
            is_sel,
            TextAlign::Left,
            false,
            Some((popup_rect.w - 20.0).max(16.0)),
        );
    }

    // Subtle scrollbar thumb if popup overflows
    if items.len() > visible_rows {
        let track_h = popup_rect.h - 4.0;
        let thumb_h = (track_h * (visible_rows as f32 / items.len() as f32)).max(16.0);
        let max_off = (items.len() - visible_rows).max(1) as f32;
        let thumb_y = popup_rect.y + 2.0 + (track_h - thumb_h) * (scroll_offset as f32 / max_off);
        c.fill_rect(
            popup_rect.x + popup_rect.w - 4.0,
            thumb_y,
            3.0,
            thumb_h,
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.9),
        );
    }
}
