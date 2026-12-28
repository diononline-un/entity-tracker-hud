//! Shared KBM + Mouse + Gamepad (Xbox & PlayStation) input state (1:1 parity with state.py).

use std::collections::{BTreeSet, HashMap, HashSet};

pub const BUTTON_NAMES: &[&str] = &["M1", "M2", "M3", "M4", "M5", "M6"];

pub const GAMEPAD_BUTTONS: &[&str] = &[
    "SOUTH",
    "EAST",
    "WEST",
    "NORTH",
    "LB",
    "RB",
    "LT",
    "RT",
    "L3",
    "R3",
    "DPAD_UP",
    "DPAD_DOWN",
    "DPAD_LEFT",
    "DPAD_RIGHT",
    "BACK",
    "START",
];

pub const STICK_DEADZONE: f64 = 0.12;
pub const TRIGGER_ACTIVE_THRESHOLD: f64 = 0.18;

pub fn is_valid_key_name(name: &str) -> bool {
    if name.len() == 1 {
        let b = name.as_bytes()[0];
        return b.is_ascii_uppercase() || b.is_ascii_digit();
    }
    matches!(
        name,
        "SPACE" | "TAB" | "CAPS" | "SHIFT_L" | "SHIFT_R" | "CTRL_L" | "CTRL_R" | "ALT_L" | "ALT_R"
    )
}

pub fn is_valid_button_name(name: &str) -> bool {
    BUTTON_NAMES.contains(&name)
}

pub fn is_valid_gamepad_button(name: &str) -> bool {
    GAMEPAD_BUTTONS.contains(&name)
}

#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub keys: BTreeSet<String>,
    pub buttons: BTreeSet<String>,
    pub motion: (f64, f64),
    pub scroll: i32,
    pub visible: bool,
    pub gamepad_buttons: BTreeSet<String>,
    pub left_stick: (f64, f64),
    pub right_stick: (f64, f64),
    pub lt: f64,
    pub rt: f64,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            keys: BTreeSet::new(),
            buttons: BTreeSet::new(),
            motion: (0.0, 0.0),
            scroll: 0,
            visible: true,
            gamepad_buttons: BTreeSet::new(),
            left_stick: (0.0, 0.0),
            right_stick: (0.0, 0.0),
            lt: 0.0,
            rt: 0.0,
        }
    }
}

impl Snapshot {
    pub fn is_active(&self, name: &str) -> bool {
        match name {
            "SHIFT" => self.keys.contains("SHIFT_L") || self.keys.contains("SHIFT_R"),
            "CTRL" => self.keys.contains("CTRL_L") || self.keys.contains("CTRL_R"),
            "ALT" => self.keys.contains("ALT_L") || self.keys.contains("ALT_R"),
            _ => self.keys.contains(name) || self.buttons.contains(name),
        }
    }

    pub fn gamepad_active(&self, name: &str) -> bool {
        match name {
            "LT" => self.gamepad_buttons.contains("LT") || self.lt >= TRIGGER_ACTIVE_THRESHOLD,
            "RT" => self.gamepad_buttons.contains("RT") || self.rt >= TRIGGER_ACTIVE_THRESHOLD,
            _ => self.gamepad_buttons.contains(name),
        }
    }
}

#[derive(Debug)]
pub struct OverlayState {
    key_sources: HashMap<String, HashSet<String>>,
    button_sources: HashMap<String, HashSet<String>>,
    gamepad_sources: HashMap<String, HashSet<String>>,
    lx: f64,
    ly: f64,
    rx: f64,
    ry: f64,
    lt: f64,
    rt: f64,
    motion: [f64; 2],
    pending_motion: [f64; 2],
    scroll: i32,
    scroll_age: f64,
    visible: bool,
    motion_tau: f64,
    scroll_hold: f64,
}

impl Default for OverlayState {
    fn default() -> Self {
        Self::new(0.16, 0.28)
    }
}

impl OverlayState {
    pub fn new(motion_tau: f64, scroll_hold: f64) -> Self {
        Self {
            key_sources: HashMap::new(),
            button_sources: HashMap::new(),
            gamepad_sources: HashMap::new(),
            lx: 0.0,
            ly: 0.0,
            rx: 0.0,
            ry: 0.0,
            lt: 0.0,
            rt: 0.0,
            motion: [0.0, 0.0],
            pending_motion: [0.0, 0.0],
            scroll: 0,
            scroll_age: 0.0,
            visible: true,
            motion_tau,
            scroll_hold,
        }
    }

    pub fn motion(&self) -> (f64, f64) {
        (self.motion[0], self.motion[1])
    }

    pub fn left_stick(&self) -> (f64, f64) {
        (self.lx, self.ly)
    }

    pub fn right_stick(&self) -> (f64, f64) {
        (self.rx, self.ry)
    }

    pub fn lt_value(&self) -> f64 {
        if self.gamepad_sources.contains_key("LT") {
            self.lt.max(1.0)
        } else {
            self.lt
        }
    }

    pub fn rt_value(&self) -> f64 {
        if self.gamepad_sources.contains_key("RT") {
            self.rt.max(1.0)
        } else {
            self.rt
        }
    }

    pub fn press_key(&mut self, name: &str, source: &str) {
        if !is_valid_key_name(name) {
            return;
        }
        self.key_sources
            .entry(name.to_string())
            .or_default()
            .insert(source.to_string());
    }

    pub fn release_key(&mut self, name: &str, source: &str) {
        if let Some(sources) = self.key_sources.get_mut(name) {
            sources.remove(source);
            if sources.is_empty() {
                self.key_sources.remove(name);
            }
        }
    }

    pub fn press_button(&mut self, name: &str, source: &str) {
        if !is_valid_button_name(name) {
            return;
        }
        self.button_sources
            .entry(name.to_string())
            .or_default()
            .insert(source.to_string());
    }

    pub fn release_button(&mut self, name: &str, source: &str) {
        if let Some(sources) = self.button_sources.get_mut(name) {
            sources.remove(source);
            if sources.is_empty() {
                self.button_sources.remove(name);
            }
        }
    }

    pub fn press_gamepad_button(&mut self, name: &str, source: &str) {
        if !is_valid_gamepad_button(name) {
            return;
        }
        self.gamepad_sources
            .entry(name.to_string())
            .or_default()
            .insert(source.to_string());
    }

    pub fn release_gamepad_button(&mut self, name: &str, source: &str) {
        if let Some(sources) = self.gamepad_sources.get_mut(name) {
            sources.remove(source);
            if sources.is_empty() {
                self.gamepad_sources.remove(name);
            }
        }
    }

    pub fn set_gamepad_axis(&mut self, axis: &str, value: f64) {
        match axis {
            "LT" => {
                let v = value.clamp(0.0, 1.0);
                self.lt = if v < 0.04 { 0.0 } else { v };
            }
            "RT" => {
                let v = value.clamp(0.0, 1.0);
                self.rt = if v < 0.04 { 0.0 } else { v };
            }
            "LX" | "LY" | "RX" | "RY" => {
                let v = value.clamp(-1.0, 1.0);
                let out = if v.abs() < STICK_DEADZONE { 0.0 } else { v };
                match axis {
                    "LX" => self.lx = out,
                    "LY" => self.ly = out,
                    "RX" => self.rx = out,
                    "RY" => self.ry = out,
                    _ => {}
                }
            }
            _ => {}
        }
    }

    pub fn set_gamepad_stick(&mut self, side: &str, x: f64, y: f64) {
        let mut fx = x.clamp(-1.0, 1.0);
        let mut fy = y.clamp(-1.0, 1.0);
        let mag = fx.hypot(fy);
        if mag < STICK_DEADZONE {
            fx = 0.0;
            fy = 0.0;
        } else if mag > 1.0 {
            fx /= mag;
            fy /= mag;
        }
        match side {
            "L" => {
                self.lx = fx;
                self.ly = fy;
            }
            "R" => {
                self.rx = fx;
                self.ry = fy;
            }
            _ => {}
        }
    }

    pub fn clear_gamepad_source(&mut self, source: &str) {
        let names: Vec<String> = self.gamepad_sources.keys().cloned().collect();
        for name in names {
            self.release_gamepad_button(&name, source);
        }
    }

    pub fn add_motion(&mut self, dx: f64, dy: f64) {
        self.pending_motion[0] += dx;
        self.pending_motion[1] += dy;
    }

    pub fn add_scroll(&mut self, direction: i32) {
        if direction == 0 {
            return;
        }
        self.scroll = if direction > 0 { 1 } else { -1 };
        self.scroll_age = 0.0;
    }

    pub fn update(&mut self, dt: f64) {
        if dt <= 0.0 {
            return;
        }
        if self.pending_motion[0] != 0.0 || self.pending_motion[1] != 0.0 {
            let instant_x = self.pending_motion[0] / dt;
            let instant_y = self.pending_motion[1] / dt;
            let smoothing = 1.0 - (-dt / 0.03).exp();
            self.motion[0] += (instant_x - self.motion[0]) * smoothing;
            self.motion[1] += (instant_y - self.motion[1]) * smoothing;
            self.pending_motion = [0.0, 0.0];
        } else {
            let decay = (-dt / self.motion_tau).exp();
            self.motion[0] *= decay;
            self.motion[1] *= decay;
        }
        self.scroll_age += dt;
        if self.scroll_age > self.scroll_hold {
            self.scroll = 0;
        }
    }

    pub fn is_active(&self, name: &str) -> bool {
        match name {
            "SHIFT" => {
                self.key_sources.contains_key("SHIFT_L") || self.key_sources.contains_key("SHIFT_R")
            }
            "CTRL" => {
                self.key_sources.contains_key("CTRL_L") || self.key_sources.contains_key("CTRL_R")
            }
            "ALT" => {
                self.key_sources.contains_key("ALT_L") || self.key_sources.contains_key("ALT_R")
            }
            _ => self.key_sources.contains_key(name) || self.button_sources.contains_key(name),
        }
    }

    pub fn gamepad_active(&self, name: &str) -> bool {
        match name {
            "LT" => {
                self.gamepad_sources.contains_key("LT") || self.lt >= TRIGGER_ACTIVE_THRESHOLD
            }
            "RT" => {
                self.gamepad_sources.contains_key("RT") || self.rt >= TRIGGER_ACTIVE_THRESHOLD
            }
            _ => self.gamepad_sources.contains_key(name),
        }
    }

    pub fn toggle_visible(&mut self) {
        self.visible = !self.visible;
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            keys: self.key_sources.keys().cloned().collect(),
            buttons: self.button_sources.keys().cloned().collect(),
            motion: self.motion(),
            scroll: self.scroll,
            visible: self.visible,
            gamepad_buttons: self.gamepad_sources.keys().cloned().collect(),
            left_stick: self.left_stick(),
            right_stick: self.right_stick(),
            lt: self.lt_value(),
            rt: self.rt_value(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refcount_deadzone_and_motion_match_python() {
        let mut st = OverlayState::default();
        st.press_key("W", "kb1");
        st.press_key("W", "kb2");
        st.release_key("W", "kb1");
        assert!(st.is_active("W"));
        st.release_key("W", "kb2");
        assert!(!st.is_active("W"));

        st.set_gamepad_stick("L", 0.05, 0.05);
        assert_eq!(st.left_stick(), (0.0, 0.0));
        st.set_gamepad_stick("L", 1.0, 1.0);
        let (lx, ly) = st.left_stick();
        assert!((lx.hypot(ly) - 1.0).abs() < 1e-6);

        st.set_gamepad_axis("RT", 0.25);
        assert!(st.gamepad_active("RT"));
    }
}
