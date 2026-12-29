//! Pure vector geometry layout builders for all 6 HUD overlays + Xbox/PS controllers (1:1 parity with layout.py).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::config::Config;
use crate::history::HistoryCell;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    pub fn scaled(self, s: f64) -> Self {
        Self {
            x: self.x * s,
            y: self.y * s,
            w: self.w * s,
            h: self.h * s,
        }
    }

    pub fn contains(&self, px: f64, py: f64) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Layout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub keycaps: BTreeMap<String, Rect>,
    pub mouse_body: Option<Rect>,
    pub mouse_sides: BTreeMap<String, Rect>,
    pub compass_center: (f64, f64),
    pub compass_radius: f64,
    pub close_button: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GamepadLayout {
    pub style: String,
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub shoulders: BTreeMap<String, Rect>,
    pub center_buttons: BTreeMap<String, Rect>,
    pub face_buttons: BTreeMap<String, Rect>,
    pub dpad: BTreeMap<String, Rect>,
    pub dpad_center: Rect,
    pub left_stick: Rect,
    pub right_stick: Rect,
    pub touchpad: Option<Rect>,
    pub close_button: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub enum InputLayout {
    Kbm(Layout),
    Gamepad(GamepadLayout),
}

impl InputLayout {
    pub fn window_width(&self) -> f64 {
        match self {
            InputLayout::Kbm(l) => l.window_width,
            InputLayout::Gamepad(g) => g.window_width,
        }
    }

    pub fn window_height(&self) -> f64 {
        match self {
            InputLayout::Kbm(l) => l.window_height,
            InputLayout::Gamepad(g) => g.window_height,
        }
    }

    pub fn close_button(&self) -> Rect {
        match self {
            InputLayout::Kbm(l) => l.close_button,
            InputLayout::Gamepad(g) => g.close_button,
        }
    }

    pub fn scale(&self) -> f64 {
        match self {
            InputLayout::Kbm(l) => l.scale,
            InputLayout::Gamepad(g) => g.scale,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryLayout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub cells: Vec<Rect>,
    pub dividers: Vec<f64>,
    pub cell_y: f64,
    pub cell_size: f64,
    pub header_y: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct StatsLayout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub card_keys: Vec<String>,
    pub card_rects: Vec<Rect>,
    pub survivor_strip_rect: Option<Rect>,
    pub killer_strip_rect: Option<Rect>,
    pub matchup_strip_rect: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MoonwalkLayout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub header_rect: Rect,
    pub left_tile: Rect,
    pub right_tile: Rect,
    pub meter_rect: Rect,
    pub cue_rect: Rect,
    pub footer_rect: Rect,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ChaseLayout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub timer_rect: Rect,
    pub info_rect: Option<Rect>,
    pub chips: Vec<Rect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordLayout {
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub pill_rect: Rect,
    pub badge_rect: Option<Rect>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MapCalloutLayout {
    pub mode: String,
    pub scale: f64,
    pub card_width: f64,
    pub card_height: f64,
    pub window_width: f64,
    pub window_height: f64,
    pub pill_rect: Option<Rect>,
    pub header_rect: Option<Rect>,
    pub floor_rects: Vec<Rect>,
    pub picker_input_rect: Option<Rect>,
    pub picker_row_rects: Vec<Rect>,
}

pub const PAD: f64 = 10.0;
pub const KEY: f64 = 20.0;
pub const GAP: f64 = 4.0;
pub const NUM_W: f64 = 18.0;
pub const NUM_H: f64 = 14.0;
pub const NUM_GAP: f64 = 3.0;
pub const NUM_ROW_GAP: f64 = 5.0;
pub const SHIFT_W: f64 = 32.0;
pub const CTRL_W: f64 = 32.0;
pub const ALT_W: f64 = 28.0;
pub const SPACE_W: f64 = 60.0;
pub const MOUSE_W: f64 = 62.0;
pub const MOUSE_GAP: f64 = 10.0;
pub const SHADOW: f64 = 6.0;

pub const HIST_PAD_X: f64 = 8.0;
pub const HIST_PAD_Y: f64 = 7.0;
pub const HIST_CELL: f64 = 22.0;
pub const HIST_GAP: f64 = 3.5;
pub const HIST_DIV_PAD: f64 = 5.5;
pub const HIST_HEAD_H: f64 = 13.0;
pub const HIST_HEAD_GAP: f64 = 5.0;

pub const STATS_PAD: f64 = 7.0;
pub const STATS_GAP: f64 = 4.0;
pub const STATS_CARD_W: f64 = 104.0;
pub const STATS_CARD_H: f64 = 50.0;
pub const STATS_STRIP_H: f64 = 38.0;
pub const STATS_MIN_INNER_W: f64 = 296.0;

pub const CHASE_PAD_X: f64 = 8.0;
pub const CHASE_PAD_Y: f64 = 7.0;
pub const CHASE_TIMER_W: f64 = 68.0;
pub const CHASE_TIMER_H: f64 = 23.0;
pub const CHASE_INFO_W: f64 = 148.0;
pub const CHASE_INFO_GAP: f64 = 5.0;
pub const CHASE_ROW_GAP: f64 = 5.0;
pub const CHASE_CHIP_W: f64 = 42.0;
pub const CHASE_CHIP_H: f64 = 17.0;
pub const CHASE_CHIP_GAP: f64 = 4.0;

pub const REC_PAD_X: f64 = 8.0;
pub const REC_PAD_Y: f64 = 7.0;
pub const REC_PILL_W: f64 = 96.0;
pub const REC_PILL_H: f64 = 24.0;
pub const REC_BADGE_GAP: f64 = 4.0;
pub const REC_BADGE_W: f64 = 64.0;

pub const MAP_IDLE_W: f64 = 196.0;
pub const MAP_IDLE_H: f64 = 38.0;
pub const MAP_SINGLE_W: f64 = 232.0;
pub const MAP_SINGLE_H: f64 = 264.0;
pub const MAP_DUAL_W: f64 = 388.0;
pub const MAP_DUAL_H: f64 = 256.0;
pub const MAP_CLOCK_SINGLE_W: f64 = 204.0;
pub const MAP_CLOCK_SINGLE_H: f64 = 224.0;
pub const MAP_CLOCK_DUAL_W: f64 = 372.0;
pub const MAP_CLOCK_DUAL_H: f64 = 216.0;
pub const MAP_MINIMAL_SINGLE_W: f64 = 196.0;
pub const MAP_MINIMAL_SINGLE_H: f64 = 196.0;
pub const MAP_MINIMAL_DUAL_W: f64 = 364.0;
pub const MAP_MINIMAL_DUAL_H: f64 = 192.0;
pub const MAP_PICKER_INPUT_H: f64 = 22.0;
pub const MAP_PICKER_ROW_H: f64 = 17.0;
pub const MAP_PICKER_ROW_GAP: f64 = 0.0;

pub fn build_layout(
    scale: f64,
    show_numbers: bool,
    show_mouse: bool,
    show_m4: bool,
    show_m5: bool,
    show_extra_keys: bool,
) -> Layout {
    let left_width = SHIFT_W + GAP + KEY * 4.0 + GAP * 3.0;
    let mut card_width = PAD * 2.0 + left_width;
    if show_mouse {
        card_width += MOUSE_GAP + MOUSE_W;
    }

    let mut y = PAD;
    let mut keycaps = BTreeMap::new();

    if show_numbers {
        let num_w = (left_width - NUM_GAP * 4.0) / 5.0;
        for (idx, label) in ["1", "2", "3", "4", "5"].iter().enumerate() {
            let x = PAD + idx as f64 * (num_w + NUM_GAP);
            keycaps.insert((*label).to_string(), Rect::new(x, y, num_w, NUM_H));
        }
        y += NUM_H + NUM_ROW_GAP;
    }

    let alpha_x = PAD + SHIFT_W + GAP;
    if show_extra_keys {
        for (idx, label) in ["Q", "W", "E", "R"].iter().enumerate() {
            keycaps.insert(
                (*label).to_string(),
                Rect::new(alpha_x + idx as f64 * (KEY + GAP), y, KEY, KEY),
            );
        }
    } else {
        keycaps.insert("W".to_string(), Rect::new(alpha_x + (KEY + GAP), y, KEY, KEY));
        keycaps.insert(
            "E".to_string(),
            Rect::new(alpha_x + (KEY + GAP) * 2.0, y, KEY, KEY),
        );
    }
    y += KEY + GAP;

    keycaps.insert("SHIFT".to_string(), Rect::new(PAD, y, SHIFT_W, KEY));
    for (idx, label) in ["A", "S", "D", "F"].iter().enumerate() {
        keycaps.insert(
            (*label).to_string(),
            Rect::new(alpha_x + idx as f64 * (KEY + GAP), y, KEY, KEY),
        );
    }
    y += KEY + GAP;

    keycaps.insert("CTRL".to_string(), Rect::new(PAD, y, CTRL_W, KEY));
    if show_extra_keys {
        keycaps.insert(
            "ALT".to_string(),
            Rect::new(PAD + CTRL_W + GAP, y, ALT_W, KEY),
        );
        let space_x = PAD + CTRL_W + GAP + ALT_W + GAP;
        let space_w = left_width - (CTRL_W + GAP + ALT_W + GAP);
        keycaps.insert("SPACE".to_string(), Rect::new(space_x, y, space_w, KEY));
    } else {
        let space_x = PAD + CTRL_W + GAP;
        let space_w = left_width - (CTRL_W + GAP);
        keycaps.insert("SPACE".to_string(), Rect::new(space_x, y, space_w, KEY));
    }
    y += KEY;

    let mut card_height = y + PAD;
    let mouse_top = if show_numbers { PAD } else { 6.0 };

    let mut mouse_body = None;
    let mut mouse_sides = BTreeMap::new();
    let mut compass_center = (0.0, 0.0);
    let mut compass_radius = 0.0;

    if show_mouse {
        let mouse_x = PAD + left_width + MOUSE_GAP;
        let has_sides = show_m4 || show_m5;
        let body_w = 38.0;
        let body_h = 44.0;
        let body_x = if has_sides {
            mouse_x + 22.0
        } else {
            mouse_x + (MOUSE_W - body_w) / 2.0
        };
        let body_y = mouse_top + 30.0;
        compass_radius = 12.0;
        compass_center = (body_x + body_w / 2.0, mouse_top + compass_radius + 1.0);
        mouse_body = Some(Rect::new(body_x, body_y, body_w, body_h));
        if show_m5 {
            mouse_sides.insert("M5".to_string(), Rect::new(mouse_x, body_y + 4.0, 18.0, 16.0));
        }
        if show_m4 {
            mouse_sides.insert("M4".to_string(), Rect::new(mouse_x, body_y + 24.0, 18.0, 16.0));
        }
        let mut mouse_bottom = body_y + body_h;
        for rect in mouse_sides.values() {
            mouse_bottom = mouse_bottom.max(rect.y + rect.h);
        }
        card_height = card_height.max(mouse_bottom + 6.0);
    }

    let mut close_button = Rect::new(card_width - 18.0, 6.0, 12.0, 12.0);

    if (scale - 1.0).abs() > f64::EPSILON {
        for r in keycaps.values_mut() {
            *r = r.scaled(scale);
        }
        mouse_body = mouse_body.map(|r| r.scaled(scale));
        for r in mouse_sides.values_mut() {
            *r = r.scaled(scale);
        }
        compass_center = (compass_center.0 * scale, compass_center.1 * scale);
        compass_radius *= scale;
        close_button = close_button.scaled(scale);
        card_width *= scale;
        card_height *= scale;
    }

    Layout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        keycaps,
        mouse_body,
        mouse_sides,
        compass_center,
        compass_radius,
        close_button,
    }
}

/// Slim, sleek KBM layout for live HUD rendering: tighter padding, optional LMB/RMB body,
/// and compact compass-first mouse cluster so the card stays unobtrusive during matches.
#[allow(clippy::too_many_arguments)]
pub fn build_kbm_layout(
    scale: f64,
    show_numbers: bool,
    show_mouse: bool,
    show_mouse_buttons: bool,
    show_m4: bool,
    show_m5: bool,
    show_scroll: bool,
    show_extra_keys: bool,
) -> Layout {
    let pad = 7.0;
    let key = 19.0;
    let gap = 3.0;
    let num_h = 13.0;
    let num_gap = 2.5;
    let num_row_gap = 4.0;
    let shift_w = 29.0;
    let ctrl_w = 29.0;
    let alt_w = 25.0;
    let mouse_gap = 7.0;

    let left_width = shift_w + gap + key * 4.0 + gap * 3.0;
    let has_sides = show_m4 || show_m5;
    let mouse_col_w = if !show_mouse {
        0.0
    } else if has_sides {
        44.0
    } else if show_mouse_buttons {
        26.0
    } else {
        28.0
    };

    let mut card_width = pad * 2.0 + left_width;
    if show_mouse {
        card_width += mouse_gap + mouse_col_w;
    }

    let mut y = pad;
    let mut keycaps = BTreeMap::new();

    if show_numbers {
        let num_w = (left_width - num_gap * 4.0) / 5.0;
        for (idx, label) in ["1", "2", "3", "4", "5"].iter().enumerate() {
            let x = pad + idx as f64 * (num_w + num_gap);
            keycaps.insert((*label).to_string(), Rect::new(x, y, num_w, num_h));
        }
        y += num_h + num_row_gap;
    }

    let alpha_x = pad + shift_w + gap;
    if show_extra_keys {
        for (idx, label) in ["Q", "W", "E", "R"].iter().enumerate() {
            keycaps.insert(
                (*label).to_string(),
                Rect::new(alpha_x + idx as f64 * (key + gap), y, key, key),
            );
        }
    } else {
        keycaps.insert("W".to_string(), Rect::new(alpha_x + (key + gap), y, key, key));
        keycaps.insert(
            "E".to_string(),
            Rect::new(alpha_x + (key + gap) * 2.0, y, key, key),
        );
    }
    y += key + gap;

    keycaps.insert("SHIFT".to_string(), Rect::new(pad, y, shift_w, key));
    for (idx, label) in ["A", "S", "D", "F"].iter().enumerate() {
        keycaps.insert(
            (*label).to_string(),
            Rect::new(alpha_x + idx as f64 * (key + gap), y, key, key),
        );
    }
    y += key + gap;

    keycaps.insert("CTRL".to_string(), Rect::new(pad, y, ctrl_w, key));
    if show_extra_keys {
        keycaps.insert(
            "ALT".to_string(),
            Rect::new(pad + ctrl_w + gap, y, alt_w, key),
        );
        let space_x = pad + ctrl_w + gap + alt_w + gap;
        let space_w = left_width - (ctrl_w + gap + alt_w + gap);
        keycaps.insert("SPACE".to_string(), Rect::new(space_x, y, space_w, key));
    } else {
        let space_x = pad + ctrl_w + gap;
        let space_w = left_width - (ctrl_w + gap);
        keycaps.insert("SPACE".to_string(), Rect::new(space_x, y, space_w, key));
    }
    y += key;

    let mut card_height = y + pad;
    let mut mouse_body = None;
    let mut mouse_sides = BTreeMap::new();
    let mut compass_center = (0.0, 0.0);
    let mut compass_radius = 0.0;

    if show_mouse {
        let mouse_x = pad + left_width + mouse_gap;
        if show_mouse_buttons {
            let body_w = 24.0;
            let body_h = if show_scroll { 34.0 } else { 28.0 };
            let body_x = if has_sides {
                mouse_x + 19.0
            } else {
                mouse_x + (mouse_col_w - body_w) / 2.0
            };
            compass_radius = 10.5;
            let top_y = pad + 1.0;
            compass_center = (body_x + body_w / 2.0, top_y + compass_radius);
            let body_y = top_y + compass_radius * 2.0 + 4.0;
            mouse_body = Some(Rect::new(body_x, body_y, body_w, body_h));
            if show_m5 {
                mouse_sides.insert("M5".to_string(), Rect::new(mouse_x, body_y + 1.0, 16.0, 14.0));
            }
            if show_m4 {
                mouse_sides.insert("M4".to_string(), Rect::new(mouse_x, body_y + 17.0, 16.0, 14.0));
            }
            let mut mouse_bottom = body_y + body_h;
            for rect in mouse_sides.values() {
                mouse_bottom = mouse_bottom.max(rect.y + rect.h);
            }
            card_height = card_height.max(mouse_bottom + pad);
        } else {
            // Sleek compass-only mouse (no chunky LMB/RMB block!)
            compass_radius = 12.0;
            let comp_cx = if has_sides {
                mouse_x + 19.0 + 12.5
            } else {
                mouse_x + mouse_col_w / 2.0
            };
            let comp_cy = if show_scroll {
                pad + compass_radius + 4.0
            } else {
                card_height / 2.0
            };
            compass_center = (comp_cx, comp_cy);
            if show_m5 {
                let sy = (card_height / 2.0 - 16.0).max(pad);
                mouse_sides.insert("M5".to_string(), Rect::new(mouse_x, sy, 16.0, 14.0));
            }
            if show_m4 {
                let sy = (card_height / 2.0 + 2.0).max(pad + 17.0);
                mouse_sides.insert("M4".to_string(), Rect::new(mouse_x, sy, 16.0, 14.0));
            }
            let mut mouse_bottom = comp_cy + compass_radius + if show_scroll { 22.0 } else { 0.0 };
            for rect in mouse_sides.values() {
                mouse_bottom = mouse_bottom.max(rect.y + rect.h);
            }
            card_height = card_height.max(mouse_bottom + pad);
        }
    }

    let mut close_button = Rect::new(card_width - 15.0, 4.0, 11.0, 11.0);

    if (scale - 1.0).abs() > f64::EPSILON {
        for r in keycaps.values_mut() {
            *r = r.scaled(scale);
        }
        mouse_body = mouse_body.map(|r| r.scaled(scale));
        for r in mouse_sides.values_mut() {
            *r = r.scaled(scale);
        }
        compass_center = (compass_center.0 * scale, compass_center.1 * scale);
        compass_radius *= scale;
        close_button = close_button.scaled(scale);
        card_width *= scale;
        card_height *= scale;
    }

    Layout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        keycaps,
        mouse_body,
        mouse_sides,
        compass_center,
        compass_radius,
        close_button,
    }
}

pub fn build_gamepad_layout(style: &str, scale: f64) -> GamepadLayout {
    let norm_style = if style.trim().eq_ignore_ascii_case("playstation") {
        "playstation"
    } else {
        "xbox"
    };
    let mut card_width = 228.0;
    let mut card_height = 118.0;

    let mut shoulders = BTreeMap::from([
        ("LT".to_string(), Rect::new(22.0, 10.0, 30.0, 15.0)),
        ("LB".to_string(), Rect::new(55.0, 10.0, 29.0, 15.0)),
        ("RB".to_string(), Rect::new(144.0, 10.0, 29.0, 15.0)),
        ("RT".to_string(), Rect::new(176.0, 10.0, 30.0, 15.0)),
    ]);
    let mut center_buttons = BTreeMap::from([
        ("BACK".to_string(), Rect::new(96.0, 12.0, 15.0, 11.0)),
        ("START".to_string(), Rect::new(117.0, 12.0, 15.0, 11.0)),
    ]);
    let mut face_buttons = BTreeMap::from([
        ("NORTH".to_string(), Rect::new(180.5, 32.0, 15.0, 15.0)),
        ("SOUTH".to_string(), Rect::new(180.5, 65.0, 15.0, 15.0)),
        ("WEST".to_string(), Rect::new(164.0, 48.5, 15.0, 15.0)),
        ("EAST".to_string(), Rect::new(197.0, 48.5, 15.0, 15.0)),
    ]);

    let (mut left_stick, mut right_stick, mut dpad_center, mut dpad, mut touchpad) =
        if norm_style == "playstation" {
            let arm = 14.0;
            let (dcx, dcy) = (33.0, 49.0);
            let dpad = BTreeMap::from([
                ("DPAD_UP".to_string(), Rect::new(dcx, dcy - arm, arm, arm)),
                ("DPAD_DOWN".to_string(), Rect::new(dcx, dcy + arm, arm, arm)),
                ("DPAD_LEFT".to_string(), Rect::new(dcx - arm, dcy, arm, arm)),
                ("DPAD_RIGHT".to_string(), Rect::new(dcx + arm, dcy, arm, arm)),
            ]);
            (
                Rect::new(70.0, 69.0, 36.0, 36.0),
                Rect::new(122.0, 69.0, 36.0, 36.0),
                Rect::new(dcx, dcy, arm, arm),
                dpad,
                Some(Rect::new(92.0, 34.0, 44.0, 21.0)),
            )
        } else {
            let arm = 13.0;
            let (dcx, dcy) = (73.0, 80.0);
            let dpad = BTreeMap::from([
                ("DPAD_UP".to_string(), Rect::new(dcx, dcy - arm, arm, arm)),
                ("DPAD_DOWN".to_string(), Rect::new(dcx, dcy + arm, arm, arm)),
                ("DPAD_LEFT".to_string(), Rect::new(dcx - arm, dcy, arm, arm)),
                ("DPAD_RIGHT".to_string(), Rect::new(dcx + arm, dcy, arm, arm)),
            ]);
            (
                Rect::new(16.0, 35.0, 36.0, 36.0),
                Rect::new(126.0, 69.0, 36.0, 36.0),
                Rect::new(dcx, dcy, arm, arm),
                dpad,
                None,
            )
        };

    let mut close_button = Rect::new(card_width - 16.0, 5.0, 11.0, 11.0);

    if (scale - 1.0).abs() > f64::EPSILON {
        for r in shoulders.values_mut() {
            *r = r.scaled(scale);
        }
        for r in center_buttons.values_mut() {
            *r = r.scaled(scale);
        }
        for r in face_buttons.values_mut() {
            *r = r.scaled(scale);
        }
        for r in dpad.values_mut() {
            *r = r.scaled(scale);
        }
        dpad_center = dpad_center.scaled(scale);
        left_stick = left_stick.scaled(scale);
        right_stick = right_stick.scaled(scale);
        touchpad = touchpad.map(|r| r.scaled(scale));
        close_button = close_button.scaled(scale);
        card_width *= scale;
        card_height *= scale;
    }

    GamepadLayout {
        style: norm_style.to_string(),
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        shoulders,
        center_buttons,
        face_buttons,
        dpad,
        dpad_center,
        left_stick,
        right_stick,
        touchpad,
        close_button,
    }
}

pub fn build_input_layout(config: &Config, scale: f64) -> InputLayout {
    if matches!(config.input_mode.as_str(), "xbox" | "playstation") {
        InputLayout::Gamepad(build_gamepad_layout(&config.input_mode, scale))
    } else {
        InputLayout::Kbm(build_layout(
            scale,
            config.show_numbers,
            config.show_mouse,
            config.show_m4,
            config.show_m5,
            config.show_extra_keys,
        ))
    }
}

pub fn build_history_layout(
    cells: &[HistoryCell],
    scale: f64,
    show_header: bool,
) -> HistoryLayout {
    let mut y = HIST_PAD_Y;
    let mut header_y = None;
    if show_header {
        header_y = Some(y + HIST_HEAD_H / 2.0);
        y += HIST_HEAD_H + HIST_HEAD_GAP;
    }
    let mut cell_y = y;
    let mut rects = Vec::new();
    let mut dividers = Vec::new();

    let mut card_width = if !cells.is_empty() {
        let mut x = HIST_PAD_X;
        let mut prev_day = None;
        for (idx, cell) in cells.iter().enumerate() {
            if idx > 0 {
                if prev_day.is_some() && cell.day.is_some() && cell.day != prev_day {
                    let div_x = x + HIST_DIV_PAD;
                    dividers.push(div_x);
                    x = div_x + HIST_DIV_PAD;
                } else {
                    x += HIST_GAP;
                }
            }
            rects.push(Rect::new(x, cell_y, HIST_CELL, HIST_CELL));
            x += HIST_CELL;
            prev_day = cell.day;
        }
        let min_width: f64 = if show_header { 188.0 } else { 0.0 };
        min_width.max(x + HIST_PAD_X)
    } else {
        236.0
    };

    let mut card_height = cell_y + HIST_CELL + HIST_PAD_Y;
    let mut cell_size = HIST_CELL;

    if (scale - 1.0).abs() > f64::EPSILON {
        for r in &mut rects {
            *r = r.scaled(scale);
        }
        for d in &mut dividers {
            *d *= scale;
        }
        cell_y *= scale;
        cell_size *= scale;
        header_y = header_y.map(|h| h * scale);
        card_width *= scale;
        card_height *= scale;
    }

    HistoryLayout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        cells: rects,
        dividers,
        cell_y,
        cell_size,
        header_y,
    }
}

pub fn build_stats_layout(
    show_overall: bool,
    show_survivor: bool,
    show_killer: bool,
    show_session: bool,
    show_recent_roles: bool,
    scale: f64,
) -> StatsLayout {
    build_stats_layout_ext(
        show_overall,
        show_survivor,
        show_killer,
        show_session,
        show_recent_roles,
        false,
        scale,
    )
}

pub fn build_stats_layout_ext(
    show_overall: bool,
    show_survivor: bool,
    show_killer: bool,
    show_session: bool,
    show_recent_roles: bool,
    show_matchups: bool,
    scale: f64,
) -> StatsLayout {
    build_stats_layout_custom(
        show_overall,
        show_survivor,
        show_killer,
        show_session,
        show_recent_roles,
        show_recent_roles,
        show_matchups,
        scale,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn build_stats_layout_custom(
    show_overall: bool,
    show_survivor: bool,
    show_killer: bool,
    show_session: bool,
    show_recent_survivor: bool,
    show_recent_killer: bool,
    show_matchups: bool,
    scale: f64,
) -> StatsLayout {
    let mut keys = Vec::new();
    if show_overall {
        keys.push("overall".to_string());
    }
    if show_survivor {
        keys.push("survivor".to_string());
    }
    if show_killer {
        keys.push("killer".to_string());
    }
    if show_session {
        keys.push("session".to_string());
    }
    let any_strip = show_recent_survivor || show_recent_killer || show_matchups;
    if keys.is_empty() && !any_strip {
        keys.push("overall".to_string());
    }

    let count = keys.len();
    let raw_top_w = if count > 0 {
        count as f64 * STATS_CARD_W + (count - 1) as f64 * STATS_GAP
    } else {
        0.0
    };
    let inner_w = if (show_recent_survivor && show_recent_killer) || show_matchups {
        raw_top_w.max(STATS_MIN_INNER_W)
    } else if show_recent_survivor || show_recent_killer {
        raw_top_w.max(186.0)
    } else {
        raw_top_w.max(STATS_CARD_W)
    };

    let mut y = STATS_PAD;
    let mut card_rects = Vec::new();
    if count > 0 {
        let tile_w = (inner_w - (count - 1) as f64 * STATS_GAP) / count as f64;
        for idx in 0..count {
            let cx = STATS_PAD + idx as f64 * (tile_w + STATS_GAP);
            card_rects.push(Rect::new(cx, y, tile_w, STATS_CARD_H));
        }
        y += STATS_CARD_H;
    }

    let mut surv_strip = None;
    let mut kill_strip = None;
    if show_recent_survivor || show_recent_killer {
        if count > 0 {
            y += STATS_GAP;
        }
        if show_recent_survivor && show_recent_killer {
            let half_w = (inner_w - STATS_GAP) / 2.0;
            surv_strip = Some(Rect::new(STATS_PAD, y, half_w, STATS_STRIP_H));
            kill_strip = Some(Rect::new(
                STATS_PAD + half_w + STATS_GAP,
                y,
                half_w,
                STATS_STRIP_H,
            ));
        } else if show_recent_survivor {
            surv_strip = Some(Rect::new(STATS_PAD, y, inner_w, STATS_STRIP_H));
        } else {
            kill_strip = Some(Rect::new(STATS_PAD, y, inner_w, STATS_STRIP_H));
        }
        y += STATS_STRIP_H;
    }

    let mut matchup_strip = None;
    if show_matchups {
        if count > 0 || show_recent_survivor || show_recent_killer {
            y += STATS_GAP;
        }
        matchup_strip = Some(Rect::new(STATS_PAD, y, inner_w, 22.0));
        y += 22.0;
    }

    let mut card_width = inner_w + STATS_PAD * 2.0;
    let mut card_height = y + STATS_PAD;

    if (scale - 1.0).abs() > f64::EPSILON {
        for r in &mut card_rects {
            *r = r.scaled(scale);
        }
        surv_strip = surv_strip.map(|r| r.scaled(scale));
        kill_strip = kill_strip.map(|r| r.scaled(scale));
        matchup_strip = matchup_strip.map(|r| r.scaled(scale));
        card_width *= scale;
        card_height *= scale;
    }

    StatsLayout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        card_keys: keys,
        card_rects,
        survivor_strip_rect: surv_strip,
        killer_strip_rect: kill_strip,
        matchup_strip_rect: matchup_strip,
    }
}

/// Minimal DBD Wiggle Skill-Check layout for the Moonwalk Coach (`228 × 46`).
pub fn build_moonwalk_layout(scale: f64) -> MoonwalkLayout {
    let cw = 228.0;
    let ch = 46.0;
    let pad = 6.0;
    let tile_w = 22.0;
    let tile_h = 22.0;
    let top_y = 6.0;
    let left_tile = Rect::new(pad, top_y, tile_w, tile_h);
    let right_tile = Rect::new(cw - pad - tile_w, top_y, tile_w, tile_h);
    let track_x = pad + tile_w + 5.0;
    let track_w = cw - (pad + tile_w + 5.0) * 2.0;
    let meter_rect = Rect::new(track_x, top_y + 2.0, track_w, 18.0);
    let header_rect = Rect::new(pad, top_y, cw - pad * 2.0, 0.0);
    let cue_rect = Rect::new(track_x, top_y + 2.0, track_w, 18.0);
    let footer_rect = Rect::new(pad, top_y + tile_h + 3.0, cw - pad * 2.0, 11.0);

    let s = scale.clamp(0.5, 2.5);
    let card_width = cw * s;
    let card_height = ch * s;
    MoonwalkLayout {
        scale: s,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * s,
        window_height: card_height + SHADOW * 2.0 * s,
        header_rect: header_rect.scaled(s),
        left_tile: left_tile.scaled(s),
        right_tile: right_tile.scaled(s),
        meter_rect: meter_rect.scaled(s),
        cue_rect: cue_rect.scaled(s),
        footer_rect: footer_rect.scaled(s),
    }
}

pub fn build_chase_layout(chip_count: usize, scale: f64, show_info: bool) -> ChaseLayout {
    let mut timer_rect = Rect::new(CHASE_PAD_X, CHASE_PAD_Y, CHASE_TIMER_W, CHASE_TIMER_H);
    let mut top_right = timer_rect.x + timer_rect.w;
    let mut info_rect = None;
    if show_info {
        let ir = Rect::new(
            top_right + CHASE_INFO_GAP,
            CHASE_PAD_Y + 1.5,
            CHASE_INFO_W,
            CHASE_TIMER_H - 3.0,
        );
        top_right = ir.x + ir.w;
        info_rect = Some(ir);
    }

    let mut chips = Vec::new();
    let mut bottom = CHASE_PAD_Y + CHASE_TIMER_H;
    let mut chips_right = 0.0;
    if chip_count > 0 {
        let chip_y = bottom + CHASE_ROW_GAP;
        for idx in 0..chip_count {
            let chip_x = CHASE_PAD_X + idx as f64 * (CHASE_CHIP_W + CHASE_CHIP_GAP);
            chips.push(Rect::new(chip_x, chip_y, CHASE_CHIP_W, CHASE_CHIP_H));
        }
        if let Some(last) = chips.last() {
            chips_right = last.x + last.w;
        }
        bottom = chip_y + CHASE_CHIP_H;
    }

    let mut card_width = top_right.max(chips_right) + CHASE_PAD_X;
    let mut card_height = bottom + CHASE_PAD_Y;

    if (scale - 1.0).abs() > f64::EPSILON {
        timer_rect = timer_rect.scaled(scale);
        info_rect = info_rect.map(|r| r.scaled(scale));
        for r in &mut chips {
            *r = r.scaled(scale);
        }
        card_width *= scale;
        card_height *= scale;
    }

    ChaseLayout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        timer_rect,
        info_rect,
        chips,
    }
}

pub fn build_record_layout(scale: f64, show_badge: bool) -> RecordLayout {
    let mut pill_rect = Rect::new(REC_PAD_X, REC_PAD_Y, REC_PILL_W, REC_PILL_H);
    let mut right = pill_rect.x + pill_rect.w;
    let mut badge_rect = None;
    if show_badge {
        let br = Rect::new(
            right + REC_BADGE_GAP,
            REC_PAD_Y + 1.5,
            REC_BADGE_W,
            REC_PILL_H - 3.0,
        );
        right = br.x + br.w;
        badge_rect = Some(br);
    }

    let mut card_width = right + REC_PAD_X;
    let mut card_height = REC_PAD_Y * 2.0 + REC_PILL_H;

    if (scale - 1.0).abs() > f64::EPSILON {
        pill_rect = pill_rect.scaled(scale);
        badge_rect = badge_rect.map(|r| r.scaled(scale));
        card_width *= scale;
        card_height *= scale;
    }

    RecordLayout {
        scale,
        card_width,
        card_height,
        window_width: card_width + SHADOW * 2.0 * scale,
        window_height: card_height + SHADOW * 2.0 * scale,
        pill_rect,
        badge_rect,
    }
}

pub fn build_map_layout(
    mode: &str,
    floor_count: usize,
    picker_open: bool,
    scale: f64,
    picker_rows: usize,
    display_mode: &str,
) -> MapCalloutLayout {
    let dm = match display_mode {
        "clock" | "minimal" | "zen" => display_mode,
        _ => "box",
    };

    if mode == "hidden" && !picker_open {
        let card_w = 2.0;
        let card_h = 2.0;
        return MapCalloutLayout {
            mode: "hidden".to_string(),
            scale,
            card_width: card_w * scale,
            card_height: card_h * scale,
            window_width: (card_w + SHADOW * 2.0) * scale,
            window_height: (card_h + SHADOW * 2.0) * scale,
            pill_rect: None,
            header_rect: None,
            floor_rects: Vec::new(),
            picker_input_rect: None,
            picker_row_rects: Vec::new(),
        };
    }

    let mut pill_rect = None;
    let mut header_rect = None;
    let mut floors = Vec::new();
    let mut picker_input_rect = None;
    let mut picker_rects = Vec::new();

    let (mut card_w, bottom) = if mode != "active" {
        let cw = if picker_open { MAP_SINGLE_W } else { MAP_IDLE_W };
        pill_rect = Some(Rect::new(8.0, 7.0, cw - 16.0, 24.0));
        (cw, MAP_IDLE_H)
    } else {
        let dual = floor_count >= 2;
        if dm == "minimal" || dm == "zen" {
            let cw = if dual {
                MAP_MINIMAL_DUAL_W
            } else {
                MAP_MINIMAL_SINGLE_W
            };
            if dual {
                let floor_w = (cw - 8.0) / 2.0;
                let floor_h = MAP_MINIMAL_DUAL_H - 8.0;
                floors.push(Rect::new(2.0, 4.0, floor_w, floor_h));
                floors.push(Rect::new(2.0 + floor_w + 4.0, 4.0, floor_w, floor_h));
                (cw, MAP_MINIMAL_DUAL_H)
            } else {
                floors.push(Rect::new(2.0, 2.0, cw - 4.0, MAP_MINIMAL_SINGLE_H - 4.0));
                (cw, MAP_MINIMAL_SINGLE_H)
            }
        } else if dm == "clock" {
            let cw = if dual {
                MAP_CLOCK_DUAL_W
            } else {
                MAP_CLOCK_SINGLE_W
            };
            header_rect = Some(Rect::new(4.0, 4.0, cw - 8.0, 18.0));
            if dual {
                let floor_w = (cw - 12.0) / 2.0;
                let floor_h = MAP_CLOCK_DUAL_H - 28.0;
                floors.push(Rect::new(4.0, 24.0, floor_w, floor_h));
                floors.push(Rect::new(4.0 + floor_w + 4.0, 24.0, floor_w, floor_h));
                (cw, MAP_CLOCK_DUAL_H)
            } else {
                floors.push(Rect::new(4.0, 24.0, cw - 8.0, MAP_CLOCK_SINGLE_H - 28.0));
                (cw, MAP_CLOCK_SINGLE_H)
            }
        } else {
            let cw = if dual { MAP_DUAL_W } else { MAP_SINGLE_W };
            header_rect = Some(Rect::new(10.0, 8.0, cw - 20.0, 32.0));
            if dual {
                let floor_w = (cw - 20.0 - 10.0) / 2.0;
                let floor_h = 198.0;
                floors.push(Rect::new(10.0, 46.0, floor_w, floor_h));
                floors.push(Rect::new(10.0 + floor_w + 10.0, 46.0, floor_w, floor_h));
                (cw, MAP_DUAL_H)
            } else {
                floors.push(Rect::new(12.0, 46.0, cw - 24.0, 206.0));
                (cw, MAP_SINGLE_H)
            }
        }
    };

    let mut card_h = if picker_open {
        let rows = picker_rows.clamp(1, 5);
        let px = if dm == "box" { 10.0 } else { 4.0 };
        let pw = card_w - px * 2.0;
        let py = bottom - 2.0;
        picker_input_rect = Some(Rect::new(px, py, pw, MAP_PICKER_INPUT_H));
        let mut ry = py + MAP_PICKER_INPUT_H + 4.0;
        for _ in 0..rows {
            picker_rects.push(Rect::new(px, ry, pw, MAP_PICKER_ROW_H));
            ry += MAP_PICKER_ROW_H + MAP_PICKER_ROW_GAP;
        }
        ry + 6.0
    } else {
        bottom
    };

    if (scale - 1.0).abs() > f64::EPSILON {
        pill_rect = pill_rect.map(|r| r.scaled(scale));
        header_rect = header_rect.map(|r| r.scaled(scale));
        for r in &mut floors {
            *r = r.scaled(scale);
        }
        picker_input_rect = picker_input_rect.map(|r| r.scaled(scale));
        for r in &mut picker_rects {
            *r = r.scaled(scale);
        }
        card_w *= scale;
        card_h *= scale;
    }

    MapCalloutLayout {
        mode: mode.to_string(),
        scale,
        card_width: card_w,
        card_height: card_h,
        window_width: card_w + SHADOW * 2.0 * scale,
        window_height: card_h + SHADOW * 2.0 * scale,
        pill_rect,
        header_rect,
        floor_rects: floors,
        picker_input_rect,
        picker_row_rects: picker_rects,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stats_layout_supports_any_mix_and_match_combination() {
        // 1. Only Recent Killer strip (no streak cards forced!)
        let killer_only =
            build_stats_layout_custom(false, false, false, false, false, true, false, 1.0);
        assert!(killer_only.card_keys.is_empty());
        assert!(killer_only.survivor_strip_rect.is_none());
        let kr = killer_only.killer_strip_rect.expect("killer strip");
        assert!(kr.w >= 186.0);
        assert!(killer_only.matchup_strip_rect.is_none());

        // 2. Only Survivor card + Recent Survivor strip + Top Matchups
        let mix = build_stats_layout_custom(false, true, false, false, true, false, true, 1.0);
        assert_eq!(mix.card_keys, vec!["survivor"]);
        let sr = mix.survivor_strip_rect.expect("survivor strip");
        let mr = mix.matchup_strip_rect.expect("matchup strip");
        assert!((sr.w - mr.w).abs() < 0.01);
        assert!(mix.killer_strip_rect.is_none());

        // 3. All 7 off falls back to Overall card so board is never empty
        let fallback =
            build_stats_layout_custom(false, false, false, false, false, false, false, 1.0);
        assert_eq!(fallback.card_keys, vec!["overall"]);
    }
}
