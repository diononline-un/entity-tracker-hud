//! Manual chase stopwatch & session statistics (1:1 parity with chase.py).

use std::collections::{HashMap, HashSet};

pub const F_KEYS: &[&str] = &[
    "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12",
];

pub const MIN_CHASE_SECONDS: f64 = 0.2;

pub fn is_valid_f_key(key: &str) -> bool {
    F_KEYS.contains(&key)
}

pub fn format_duration(seconds: f64) -> String {
    let tenths = (seconds * 10.0).round_ties_even().max(0.0) as u64;
    let minutes = tenths / 600;
    let rem_tenths = tenths % 600;
    let secs = rem_tenths / 10;
    let tenth = rem_tenths % 10;
    format!("{minutes}:{secs:02}.{tenth}")
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChaseSnapshot {
    pub running: bool,
    pub elapsed: f64,
    pub last_duration: f64,
    pub chases: Vec<f64>,
}

impl Default for ChaseSnapshot {
    fn default() -> Self {
        Self {
            running: false,
            elapsed: 0.0,
            last_duration: 0.0,
            chases: Vec::new(),
        }
    }
}

impl ChaseSnapshot {
    pub fn count(&self) -> usize {
        self.chases.len()
    }

    pub fn average(&self) -> f64 {
        if self.chases.is_empty() {
            0.0
        } else {
            self.chases.iter().sum::<f64>() / self.chases.len() as f64
        }
    }

    pub fn best(&self) -> f64 {
        self.chases
            .iter()
            .copied()
            .fold(0.0_f64, |acc, v| acc.max(v))
    }
}

#[derive(Debug, Default)]
pub struct ChaseState {
    started_at: Option<f64>,
    last_duration: f64,
    chases: Vec<f64>,
    hotkey_sources: HashMap<String, HashSet<String>>,
    mod_sources: HashMap<String, HashSet<String>>,
}

impl ChaseState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn handle_modifier(&mut self, name: &str, pressed: bool, source: &str) {
        if pressed {
            self.mod_sources
                .entry(name.to_string())
                .or_default()
                .insert(source.to_string());
            return;
        }
        if let Some(sources) = self.mod_sources.get_mut(name) {
            sources.remove(source);
            if sources.is_empty() {
                self.mod_sources.remove(name);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn handle_hotkey(
        &mut self,
        key: &str,
        pressed: bool,
        source: &str,
        toggle_key: &str,
        cancel_key: &str,
        reset_key: &str,
        now: f64,
    ) -> Option<&'static str> {
        if key.is_empty() {
            return None;
        }
        if !pressed {
            if let Some(sources) = self.hotkey_sources.get_mut(key) {
                sources.remove(source);
                if sources.is_empty() {
                    self.hotkey_sources.remove(key);
                }
            }
            return None;
        }

        let sources = self.hotkey_sources.entry(key.to_string()).or_default();
        let was_down = !sources.is_empty();
        sources.insert(source.to_string());
        if was_down || !self.mod_sources.is_empty() {
            return None;
        }

        if !toggle_key.is_empty() && key == toggle_key {
            return Some(self.toggle(now));
        }
        if !cancel_key.is_empty() && key == cancel_key {
            return self.cancel();
        }
        if !reset_key.is_empty() && key == reset_key {
            return Some(self.reset());
        }
        None
    }

    pub fn toggle(&mut self, now: f64) -> &'static str {
        match self.started_at {
            None => {
                self.started_at = Some(now);
                "start"
            }
            Some(started) => {
                let duration = (now - started).max(0.0);
                self.started_at = None;
                if duration >= MIN_CHASE_SECONDS {
                    self.last_duration = duration;
                    self.chases.insert(0, duration);
                    "stop"
                } else {
                    "cancel"
                }
            }
        }
    }

    pub fn cancel(&mut self) -> Option<&'static str> {
        self.started_at?;
        self.started_at = None;
        Some("cancel")
    }

    pub fn reset(&mut self) -> &'static str {
        self.started_at = None;
        self.last_duration = 0.0;
        self.chases.clear();
        "reset"
    }

    pub fn seed_demo(&mut self, now: f64) {
        self.chases = vec![48.2, 74.5, 21.0, 36.8];
        self.last_duration = 48.2;
        self.started_at = Some(now - 12.4);
    }

    pub fn snapshot(&self, now: f64) -> ChaseSnapshot {
        let running = self.started_at.is_some();
        let elapsed = self.started_at.map(|s| (now - s).max(0.0)).unwrap_or(0.0);
        ChaseSnapshot {
            running,
            elapsed,
            last_duration: self.last_duration,
            chases: self.chases.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chase_timer_format_and_hotkeys() {
        assert_eq!(format_duration(0.0), "0:00.0");
        assert_eq!(format_duration(74.54), "1:14.5");

        let mut st = ChaseState::new();
        assert_eq!(st.handle_hotkey("F1", true, "kb1", "F1", "F2", "F3", 10.0), Some("start"));
        // Deduplicate second keyboard
        assert_eq!(st.handle_hotkey("F1", true, "kb2", "F1", "F2", "F3", 10.1), None);
        st.handle_hotkey("F1", false, "kb1", "F1", "F2", "F3", 10.2);
        st.handle_hotkey("F1", false, "kb2", "F1", "F2", "F3", 10.2);

        assert_eq!(st.handle_hotkey("F1", true, "kb1", "F1", "F2", "F3", 22.5), Some("stop"));
        let snap = st.snapshot(25.0);
        assert!(!snap.running);
        assert_eq!(snap.count(), 1);
        assert!((snap.best() - 12.5).abs() < 1e-6);
    }
}
