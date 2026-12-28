//! Scripted demo input source (1:1 parity with demo.py).

use std::collections::HashSet;

use crate::state::{OverlayState, GAMEPAD_BUTTONS};

#[derive(Debug, Default)]
pub struct DemoSource {
    pub time: f64,
    last_second: i64,
}

impl DemoSource {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn tick(&mut self, dt: f64, state: &mut OverlayState) {
        self.time += dt;
        let cycle = [
            "Q", "W", "E", "R", "A", "S", "D", "F", "SPACE", "SHIFT_L", "CTRL_L", "ALT_L", "1",
            "2", "3", "4", "5",
        ];
        let mut active: HashSet<&str> = HashSet::new();
        active.insert(cycle[((self.time / 0.55) as usize) % cycle.len()]);
        if ((self.time / 2.1) as i64) % 2 == 0 {
            active.insert("W");
        }
        if ((self.time / 1.7) as i64) % 3 == 0 {
            active.insert("D");
        }

        for key in cycle {
            if active.contains(key) {
                state.press_key(key, "demo");
            } else {
                state.release_key(key, "demo");
            }
        }

        state.add_motion(
            1100.0 * (self.time * 2.4).cos(),
            800.0 * (self.time * 3.2).sin(),
        );

        let buttons = ["M1", "M2", "M3", "M4", "M5"];
        for (index, button) in buttons.iter().enumerate() {
            let phase = ((self.time * 2.0 + index as f64 * 0.7) as i64) % 9;
            if phase == 0 {
                state.press_button(button, "demo");
            } else {
                state.release_button(button, "demo");
            }
        }

        let second = self.time as i64;
        if second != self.last_second {
            self.last_second = second;
            if second % 4 == 0 {
                state.add_scroll(1);
            } else if second % 4 == 2 {
                state.add_scroll(-1);
            }
        }

        state.set_gamepad_stick(
            "L",
            0.82 * (self.time * 1.9).cos(),
            0.82 * (self.time * 1.9).sin(),
        );
        state.set_gamepad_stick(
            "R",
            0.70 * (self.time * 2.6).sin(),
            0.55 * (self.time * 2.1).cos(),
        );
        state.set_gamepad_axis("LT", (self.time * 1.6).sin().max(0.0));
        state.set_gamepad_axis("RT", (self.time * 1.4).cos().max(0.0));

        let gp_cycle = [
            "SOUTH",
            "EAST",
            "WEST",
            "NORTH",
            "LB",
            "RB",
            "DPAD_UP",
            "DPAD_RIGHT",
            "DPAD_DOWN",
            "DPAD_LEFT",
            "L3",
            "R3",
        ];
        let mut gp_active: HashSet<&str> = HashSet::new();
        gp_active.insert(gp_cycle[((self.time / 0.65) as usize) % gp_cycle.len()]);
        if ((self.time / 1.8) as i64) % 2 == 0 {
            gp_active.insert("RB");
        }
        for &btn in GAMEPAD_BUTTONS {
            if gp_active.contains(btn) {
                state.press_gamepad_button(btn, "demo");
            } else {
                state.release_gamepad_button(btn, "demo");
            }
        }
    }
}
