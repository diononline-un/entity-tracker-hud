//! Pure-Rust DbD Moonwalk Teacher / Rhythm Coach engine (100% passive, EAC-safe).
//!
//! Tracks passive keyboard (`A`/`D` + `S`, respecting custom keybindings) or controller
//! left-stick rear-hemisphere wobble at sub-millisecond resolution (`now: f64` injected
//! for deterministic testing). Provides live "switch now" side cues, hold-duration
//! timing against a configurable target window, and real-time break diagnostics
//! (`OVERHOLD`, `OVERLAP`, `GAP`, `SPIN OUT`).

use std::collections::{BTreeMap, HashSet, VecDeque};

use serde::Serialize;

pub const DEFAULT_MOONWALK_TARGET_MS: i32 = 90;
pub const MIN_MOONWALK_TARGET_MS: i32 = 55;
pub const MAX_MOONWALK_TARGET_MS: i32 = 140;

const OVERLAP_WARN_MS: f64 = 35.0;
const GAP_WARN_MS: f64 = 38.0;
const GAP_BREAK_MS: f64 = 165.0;
const FORWARD_ARM_WINDOW_MS: f64 = 360.0;
const AUTO_HIDE_GRACE_SEC: f64 = 1.9;
const RECENT_SAMPLE_CAP: usize = 10;

/// Controller left-stick thresholds for rear- or front-looking moonwalk wobble.
const STICK_AXIS_MIN_Y: f64 = 0.45;
const STICK_WOBBLE_TRIGGER_DEG: f64 = 11.0;
const STICK_SPINOUT_DEG: f64 = 52.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MoonwalkSide {
    Left,
    Right,
}

impl MoonwalkSide {
    pub fn opposite(self) -> Self {
        match self {
            MoonwalkSide::Left => MoonwalkSide::Right,
            MoonwalkSide::Right => MoonwalkSide::Left,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HoldGrade {
    Clean,
    Fast,
    Overhold,
    Overlap,
    Gap,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MoonwalkVerdict {
    Idle,
    Holding,
    SwitchNow,
    Clean,
    TooFast,
    Overhold,
    Overlap,
    Gap,
    SpinOut,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HoldSample {
    pub side: MoonwalkSide,
    pub hold_ms: f64,
    pub grade: HoldGrade,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct MoonwalkSnapshot {
    pub active: bool,
    pub visible: bool,
    pub controller_mode: bool,
    pub back_held: bool,
    pub left_held: bool,
    pub right_held: bool,
    pub active_side: Option<MoonwalkSide>,
    pub next_side: Option<MoonwalkSide>,
    pub switch_now: bool,
    pub hold_ms: f64,
    pub target_ms: f64,
    pub sweet_min_ms: f64,
    pub sweet_max_ms: f64,
    pub overhold_ms: f64,
    pub last_overlap_ms: f64,
    pub last_gap_ms: f64,
    pub streak: u32,
    pub best_streak: u32,
    pub duration_sec: f64,
    pub best_duration_sec: f64,
    pub avg_hold_ms: f64,
    pub consistency_pct: u8,
    pub verdict: MoonwalkVerdict,
    pub cue_text: String,
    pub left_key_label: String,
    pub right_key_label: String,
    pub back_key_label: String,
    pub direction_label: String,
    pub slip_label: String,
    /// Normalized DBD wiggle skill-check needle position in `-1.0..=1.0` (`-1` = Left edge, `+1` = Right edge).
    pub needle_pos: f64,
    pub stick_x: f64,
    pub stick_y: f64,
    pub stick_angle_deg: f64,
    pub recent_holds: Vec<HoldSample>,
}

pub struct MoonwalkCoach {
    target_ms: f64,
    auto_hide: bool,
    only_with_s: bool,
    controller_mode: bool,

    left_key: String,
    right_key: String,
    back_key: String,
    forward_key: String,

    back_sources: HashSet<String>,
    forward_sources: HashSet<String>,
    left_sources: HashSet<String>,
    right_sources: HashSet<String>,
    /// True once a rapid A↔D flip was detected while holding W (prevents normal W+A running noise).
    forward_armed: bool,
    pending_forward_side: Option<(MoonwalkSide, f64)>,

    active_side: Option<MoonwalkSide>,
    active_started_at: Option<f64>,
    overlap_started_at: Option<f64>,
    released_at: Option<f64>,
    last_released_side: Option<MoonwalkSide>,

    streak: u32,
    best_streak: u32,
    run_started_at: Option<f64>,
    duration_sec: f64,
    best_duration_sec: f64,

    last_overlap_ms: f64,
    last_gap_ms: f64,
    verdict: MoonwalkVerdict,
    cue_text: String,
    last_activity_at: Option<f64>,
    overhold_fired: bool,

    recent_holds: VecDeque<HoldSample>,

    // Controller state
    stick_x: f64,
    stick_y: f64,
    stick_angle_deg: f64,
    stick_back_active: bool,
}

impl Default for MoonwalkCoach {
    fn default() -> Self {
        Self::new(DEFAULT_MOONWALK_TARGET_MS, false, true, false)
    }
}

impl MoonwalkCoach {
    pub fn new(target_ms: i32, auto_hide: bool, only_with_s: bool, controller_mode: bool) -> Self {
        let clamped = target_ms.clamp(MIN_MOONWALK_TARGET_MS, MAX_MOONWALK_TARGET_MS) as f64;
        let mut coach = Self {
            target_ms: clamped,
            auto_hide,
            only_with_s,
            controller_mode,
            left_key: "A".to_string(),
            right_key: "D".to_string(),
            back_key: "S".to_string(),
            forward_key: "W".to_string(),
            back_sources: HashSet::new(),
            forward_sources: HashSet::new(),
            left_sources: HashSet::new(),
            right_sources: HashSet::new(),
            forward_armed: false,
            pending_forward_side: None,
            active_side: None,
            active_started_at: None,
            overlap_started_at: None,
            released_at: None,
            last_released_side: None,
            streak: 0,
            best_streak: 0,
            run_started_at: None,
            duration_sec: 0.0,
            best_duration_sec: 0.0,
            last_overlap_ms: 0.0,
            last_gap_ms: 0.0,
            verdict: MoonwalkVerdict::Idle,
            cue_text: String::new(),
            last_activity_at: None,
            overhold_fired: false,
            recent_holds: VecDeque::with_capacity(RECENT_SAMPLE_CAP + 2),
            stick_x: 0.0,
            stick_y: 0.0,
            stick_angle_deg: 0.0,
            stick_back_active: false,
        };
        coach.cue_text = coach.idle_cue();
        coach
    }

    pub fn configure(
        &mut self,
        target_ms: i32,
        auto_hide: bool,
        only_with_s: bool,
        controller_mode: bool,
        key_bindings: &BTreeMap<String, String>,
    ) {
        self.target_ms = target_ms.clamp(MIN_MOONWALK_TARGET_MS, MAX_MOONWALK_TARGET_MS) as f64;
        self.auto_hide = auto_hide;
        self.only_with_s = only_with_s;
        let mode_changed = self.controller_mode != controller_mode;
        self.controller_mode = controller_mode;

        self.left_key = key_bindings
            .get("A")
            .cloned()
            .unwrap_or_else(|| "A".to_string());
        self.right_key = key_bindings
            .get("D")
            .cloned()
            .unwrap_or_else(|| "D".to_string());
        self.back_key = key_bindings
            .get("S")
            .cloned()
            .unwrap_or_else(|| "S".to_string());
        self.forward_key = key_bindings
            .get("W")
            .cloned()
            .unwrap_or_else(|| "W".to_string());

        if mode_changed || self.verdict == MoonwalkVerdict::Idle {
            if mode_changed {
                self.reset_active_attempt(None);
            }
            if self.verdict == MoonwalkVerdict::Idle {
                self.cue_text = self.idle_cue();
            }
        }
    }

    pub fn reset_session(&mut self) {
        self.best_streak = 0;
        self.best_duration_sec = 0.0;
        self.recent_holds.clear();
        self.reset_active_attempt(None);
        self.verdict = MoonwalkVerdict::Idle;
        self.cue_text = self.idle_cue();
        self.last_activity_at = None;
    }

    /// Populate a crisp live preview state for `--demo` and headless PNG renders.
    pub fn seed_demo(&mut self, controller_mode: bool) {
        self.controller_mode = controller_mode;
        self.auto_hide = false;
        self.streak = 14;
        self.best_streak = 22;
        self.duration_sec = 2.4;
        self.best_duration_sec = 4.1;
        self.last_overlap_ms = 12.0;
        self.last_gap_ms = 8.0;
        self.recent_holds.clear();
        let samples = [
            (MoonwalkSide::Left, 92.0, HoldGrade::Clean),
            (MoonwalkSide::Right, 87.0, HoldGrade::Clean),
            (MoonwalkSide::Left, 96.0, HoldGrade::Clean),
            (MoonwalkSide::Right, 58.0, HoldGrade::Fast),
            (MoonwalkSide::Left, 89.0, HoldGrade::Clean),
            (MoonwalkSide::Right, 94.0, HoldGrade::Clean),
            (MoonwalkSide::Left, 134.0, HoldGrade::Overhold),
            (MoonwalkSide::Right, 88.0, HoldGrade::Clean),
            (MoonwalkSide::Left, 91.0, HoldGrade::Clean),
            (MoonwalkSide::Right, 86.0, HoldGrade::Clean),
        ];
        for (side, hold_ms, grade) in samples {
            self.recent_holds.push_back(HoldSample {
                side,
                hold_ms,
                grade,
            });
        }

        if controller_mode {
            self.stick_x = -0.38;
            self.stick_y = 0.90;
            self.stick_angle_deg = self.stick_x.atan2(self.stick_y).to_degrees();
            self.stick_back_active = true;
            self.active_side = Some(MoonwalkSide::Left);
            self.active_started_at = Some(100.0 - 0.084);
            self.run_started_at = Some(100.0 - 2.4);
            self.last_activity_at = Some(100.0);
            self.verdict = MoonwalkVerdict::SwitchNow;
            self.cue_text = "SWEEP RIGHT →".to_string();
        } else {
            self.back_sources.clear();
            self.left_sources.clear();
            self.right_sources.clear();
            self.back_sources.insert("demo".to_string());
            self.left_sources.insert("demo".to_string());
            self.active_side = Some(MoonwalkSide::Left);
            self.active_started_at = Some(100.0 - 0.086);
            self.run_started_at = Some(100.0 - 2.4);
            self.last_activity_at = Some(100.0);
            self.verdict = MoonwalkVerdict::SwitchNow;
            self.cue_text = format!("PRESS {} →", self.right_key);
        }
    }

    fn sweet_min_ms(&self) -> f64 {
        (self.target_ms * 0.62).max(40.0)
    }

    fn sweet_max_ms(&self) -> f64 {
        self.target_ms * 1.24
    }

    fn switch_cue_ms(&self) -> f64 {
        self.target_ms * 0.78
    }

    fn overhold_ms(&self) -> f64 {
        self.target_ms * 1.45
    }

    fn idle_cue(&self) -> String {
        if self.controller_mode {
            "HOLD STICK + WOBBLE".to_string()
        } else if self.only_with_s {
            format!(
                "{}/{} + {}/{}",
                self.back_key, self.forward_key, self.left_key, self.right_key
            )
        } else {
            format!("{} ↔ {}", self.left_key, self.right_key)
        }
    }

    fn switch_cue(&self, next: MoonwalkSide) -> String {
        if self.controller_mode {
            match next {
                MoonwalkSide::Left => "← SWEEP LEFT".to_string(),
                MoonwalkSide::Right => "SWEEP RIGHT →".to_string(),
            }
        } else {
            match next {
                MoonwalkSide::Left => format!("← PRESS {}", self.left_key),
                MoonwalkSide::Right => format!("PRESS {} →", self.right_key),
            }
        }
    }

    fn back_engaged(&self) -> bool {
        if self.controller_mode {
            self.stick_back_active
        } else if !self.only_with_s {
            true
        } else {
            let s_held = !self.back_sources.is_empty();
            let w_held = !self.forward_sources.is_empty();
            (s_held && !w_held) || (w_held && !s_held && self.forward_armed)
        }
    }

    fn direction_label(&self) -> String {
        if self.controller_mode {
            if self.stick_y < -STICK_AXIS_MIN_Y {
                "FWD".to_string()
            } else {
                "STICK".to_string()
            }
        } else if !self.forward_sources.is_empty() && self.back_sources.is_empty() {
            self.forward_key.clone()
        } else if !self.back_sources.is_empty() && self.forward_sources.is_empty() {
            self.back_key.clone()
        } else {
            format!("{}/{}", self.back_key, self.forward_key)
        }
    }

    fn push_sample(&mut self, side: MoonwalkSide, hold_ms: f64, grade: HoldGrade) {
        if self.recent_holds.len() >= RECENT_SAMPLE_CAP {
            self.recent_holds.pop_front();
        }
        self.recent_holds.push_back(HoldSample {
            side,
            hold_ms,
            grade,
        });
    }

    fn reset_active_attempt(&mut self, now: Option<f64>) {
        if let (Some(start), Some(t)) = (self.run_started_at, now) {
            let dur = (t - start).max(0.0);
            if dur > self.best_duration_sec {
                self.best_duration_sec = dur;
            }
        }
        self.active_side = None;
        self.active_started_at = None;
        self.overlap_started_at = None;
        self.released_at = None;
        self.last_released_side = None;
        self.streak = 0;
        self.run_started_at = None;
        self.duration_sec = 0.0;
        self.overhold_fired = false;
    }

    /// Feed a passive keyboard key press/release (`A`, `D`, `S`, `W`, or rebound equivalents).
    pub fn on_key(&mut self, key: &str, pressed: bool, source: &str, now: f64) -> bool {
        if self.controller_mode {
            return false;
        }
        let norm = key.trim().to_uppercase();
        let is_back = norm == self.back_key;
        let is_forward = norm == self.forward_key;
        let is_left = norm == self.left_key;
        let is_right = norm == self.right_key;
        if !is_back && !is_forward && !is_left && !is_right {
            return false;
        }

        let prev_back = !self.back_sources.is_empty();
        let prev_fwd = !self.forward_sources.is_empty();
        let prev_left = !self.left_sources.is_empty();
        let prev_right = !self.right_sources.is_empty();

        let target_set = if is_back {
            &mut self.back_sources
        } else if is_forward {
            &mut self.forward_sources
        } else if is_left {
            &mut self.left_sources
        } else {
            &mut self.right_sources
        };
        if pressed {
            target_set.insert(source.to_string());
        } else {
            target_set.remove(source);
        }

        let cur_back = !self.back_sources.is_empty();
        let cur_fwd = !self.forward_sources.is_empty();
        let cur_left = !self.left_sources.is_empty();
        let cur_right = !self.right_sources.is_empty();

        if prev_back == cur_back
            && prev_fwd == cur_fwd
            && prev_left == cur_left
            && prev_right == cur_right
        {
            return false;
        }

        // Handle S (backward) or W (forward-looking) hold transitions
        if is_back || is_forward {
            // Holding both S and W cancels out
            if cur_back && cur_fwd {
                self.forward_armed = false;
                self.pending_forward_side = None;
                self.reset_active_attempt(Some(now));
                self.verdict = MoonwalkVerdict::Idle;
                self.cue_text = self.idle_cue();
                return true;
            }
            if is_forward {
                if !cur_fwd {
                    let was_armed = self.forward_armed;
                    self.forward_armed = false;
                    self.pending_forward_side = None;
                    if self.only_with_s && !cur_back {
                        self.reset_active_attempt(Some(now));
                        self.verdict = MoonwalkVerdict::Idle;
                        self.cue_text = self.idle_cue();
                        return was_armed;
                    }
                    return false;
                }
                // W just pressed: do NOT wake overlay yet (wait for rapid A↔D flip so normal running stays silent)
                self.pending_forward_side = if cur_left ^ cur_right {
                    Some((
                        if cur_left {
                            MoonwalkSide::Left
                        } else {
                            MoonwalkSide::Right
                        },
                        now,
                    ))
                } else {
                    None
                };
                return false;
            }
            // S transition
            if !cur_back && self.only_with_s && !(cur_fwd && self.forward_armed) {
                self.reset_active_attempt(Some(now));
                self.verdict = MoonwalkVerdict::Idle;
                self.cue_text = self.idle_cue();
                return true;
            }
            if cur_back {
                self.forward_armed = false;
                self.pending_forward_side = None;
                self.last_activity_at = Some(now);
                if cur_left ^ cur_right {
                    let side = if cur_left {
                        MoonwalkSide::Left
                    } else {
                        MoonwalkSide::Right
                    };
                    self.begin_side_hold(side, now);
                } else {
                    self.verdict = MoonwalkVerdict::Idle;
                    self.cue_text = format!("{} ↔ {}", self.left_key, self.right_key);
                }
            }
            return true;
        }

        let side = if is_left {
            MoonwalkSide::Left
        } else {
            MoonwalkSide::Right
        };

        // Forward-looking moonwalk (W + A↔D): arm silently only on an actual rapid A↔D alternation
        if self.only_with_s && cur_fwd && !cur_back && !self.forward_armed {
            if pressed {
                if let Some((prev_side, prev_t)) = self.pending_forward_side {
                    let elapsed_ms = (now - prev_t).max(0.0) * 1000.0;
                    if prev_side != side && elapsed_ms <= FORWARD_ARM_WINDOW_MS {
                        self.forward_armed = true;
                        self.pending_forward_side = None;
                        self.last_activity_at = Some(now);
                        // Score the initial side hold into streak #1 and begin the new side cleanly
                        self.run_started_at = Some(prev_t);
                        self.record_completed_hold(prev_side, elapsed_ms, now, false);
                        self.begin_side_hold(side, now);
                        return true;
                    }
                }
                self.pending_forward_side = Some((side, now));
            }
            return false;
        }

        if !self.back_engaged() {
            return false;
        }

        self.last_activity_at = Some(now);
        if pressed {
            self.handle_side_down(side, now);
        } else {
            self.handle_side_up(side, cur_left, cur_right, now);
        }
        true
    }

    fn begin_side_hold(&mut self, side: MoonwalkSide, now: f64) {
        self.active_side = Some(side);
        self.active_started_at = Some(now);
        self.overlap_started_at = None;
        self.released_at = None;
        self.overhold_fired = false;
        if self.run_started_at.is_none() {
            self.run_started_at = Some(now);
        }
        self.verdict = MoonwalkVerdict::Holding;
        let lbl = match side {
            MoonwalkSide::Left => &self.left_key,
            MoonwalkSide::Right => &self.right_key,
        };
        self.cue_text = format!("HOLDING {lbl}…");
    }

    fn handle_side_down(&mut self, side: MoonwalkSide, now: f64) {
        // Case 1: Opposite key is currently held -> Overlap starts!
        if let Some(prev_side) = self.active_side {
            if prev_side != side {
                // Score the previous side right at transition time (when player began switching)
                let hold_ms = self
                    .active_started_at
                    .map(|t0| (now - t0).max(0.0) * 1000.0)
                    .unwrap_or(0.0);
                self.record_completed_hold(prev_side, hold_ms, now, true);
                // Track overlap duration until prev_side is actually released
                self.overlap_started_at = Some(now);
                self.active_side = Some(side);
                self.active_started_at = Some(now);
                self.overhold_fired = false;
                return;
            }
        }

        // Case 2: Pressing after a release -> measure gap
        if let (Some(rel_at), Some(prev_side)) = (self.released_at, self.last_released_side) {
            let gap_ms = (now - rel_at).max(0.0) * 1000.0;
            self.last_gap_ms = gap_ms;
            self.released_at = None;
            if prev_side == side {
                // Pressed the same side twice in a row -> breaks alternation
                self.streak = 0;
                self.run_started_at = Some(now);
                self.verdict = MoonwalkVerdict::Gap;
                self.cue_text = self.switch_cue(side.opposite());
                self.active_side = Some(side);
                self.active_started_at = Some(now);
                self.overhold_fired = false;
                return;
            }
            if gap_ms > GAP_BREAK_MS {
                self.reset_active_attempt(Some(now));
                self.verdict = MoonwalkVerdict::Gap;
                self.cue_text = format!("GAP {:.0}ms", gap_ms);
                self.push_sample(prev_side, gap_ms, HoldGrade::Gap);
                self.begin_side_hold(side, now);
                self.verdict = MoonwalkVerdict::Gap;
                self.cue_text = format!("GAP {:.0}ms", gap_ms);
                return;
            } else if gap_ms > GAP_WARN_MS {
                self.verdict = MoonwalkVerdict::Gap;
                self.cue_text = format!("GAP {:.0}ms", gap_ms);
                self.active_side = Some(side);
                self.active_started_at = Some(now);
                self.overhold_fired = false;
                return;
            }
        }

        self.begin_side_hold(side, now);
    }

    fn handle_side_up(&mut self, side: MoonwalkSide, cur_left: bool, cur_right: bool, now: f64) {
        // Case 1: Releasing the previous key after an overlap transition
        if let Some(ov_start) = self.overlap_started_at {
            if self.active_side != Some(side) {
                let ov_ms = (now - ov_start).max(0.0) * 1000.0;
                self.last_overlap_ms = ov_ms;
                self.overlap_started_at = None;
                if ov_ms > OVERLAP_WARN_MS {
                    self.streak = 0;
                    self.run_started_at = Some(now);
                    self.verdict = MoonwalkVerdict::Overlap;
                    self.cue_text = format!("OVERLAP {:.0}ms", ov_ms);
                    if let Some(last) = self.recent_holds.back_mut() {
                        last.grade = HoldGrade::Overlap;
                    }
                }
                return;
            }
        }

        // Case 2: Releasing the currently active side
        if self.active_side == Some(side) {
            let hold_ms = self
                .active_started_at
                .map(|t0| (now - t0).max(0.0) * 1000.0)
                .unwrap_or(0.0);
            self.record_completed_hold(side, hold_ms, now, false);
            self.active_side = None;
            self.active_started_at = None;
            self.released_at = Some(now);
            self.last_released_side = Some(side);
            self.overhold_fired = false;

            // If opposite key somehow remained held, promote it immediately
            if cur_left ^ cur_right {
                let other = if cur_left {
                    MoonwalkSide::Left
                } else {
                    MoonwalkSide::Right
                };
                self.begin_side_hold(other, now);
            }
        }
    }

    fn record_completed_hold(
        &mut self,
        side: MoonwalkSide,
        hold_ms: f64,
        now: f64,
        had_overlap_transition: bool,
    ) {
        if hold_ms < 8.0 {
            return;
        }
        let sweet_min = self.sweet_min_ms();
        let sweet_max = self.sweet_max_ms();
        let overhold = self.overhold_ms();

        let grade = if hold_ms > overhold {
            HoldGrade::Overhold
        } else if hold_ms < sweet_min {
            HoldGrade::Fast
        } else {
            HoldGrade::Clean
        };
        self.push_sample(side, hold_ms, grade);

        match grade {
            HoldGrade::Clean => {
                self.streak = self.streak.saturating_add(1);
                if self.streak > self.best_streak {
                    self.best_streak = self.streak;
                }
                if let Some(start) = self.run_started_at {
                    let dur = (now - start).max(0.0);
                    self.duration_sec = dur;
                    if dur > self.best_duration_sec {
                        self.best_duration_sec = dur;
                    }
                }
                self.verdict = MoonwalkVerdict::Clean;
                if !had_overlap_transition {
                    self.cue_text = format!("CLEAN · {:.0}ms", hold_ms);
                } else if hold_ms > sweet_max {
                    self.cue_text = format!("TIGHT · {:.0}ms", hold_ms);
                } else {
                    self.cue_text = format!("CLEAN · {:.0}ms", hold_ms);
                }
            }
            HoldGrade::Fast => {
                // Slightly fast is still survivable in DbD, keep streak alive if >= 35 ms
                if hold_ms >= 35.0 {
                    self.streak = self.streak.saturating_add(1);
                    if self.streak > self.best_streak {
                        self.best_streak = self.streak;
                    }
                }
                self.verdict = MoonwalkVerdict::TooFast;
                self.cue_text = format!("FAST · {:.0}ms", hold_ms);
            }
            HoldGrade::Overhold | HoldGrade::Overlap | HoldGrade::Gap => {
                self.streak = 0;
                self.run_started_at = Some(now);
                self.duration_sec = 0.0;
                self.verdict = MoonwalkVerdict::Overhold;
                self.cue_text = format!("OVERHOLD {:.0}ms", hold_ms);
            }
        }
    }

    /// Feed passive controller left-stick `(lx, ly)` in `-1.0..=1.0` (supports BOTH rear `+ly` and forward-looking `-ly`).
    pub fn on_stick(&mut self, lx: f64, ly: f64, now: f64) -> bool {
        if !self.controller_mode {
            return false;
        }
        self.stick_x = lx.clamp(-1.0, 1.0);
        self.stick_y = ly.clamp(-1.0, 1.0);
        let mag = (self.stick_x * self.stick_x + self.stick_y * self.stick_y).sqrt();
        if mag < 0.20 || self.stick_y.abs() < STICK_AXIS_MIN_Y {
            let was_active = self.stick_back_active;
            self.stick_back_active = false;
            self.stick_angle_deg = 0.0;
            if was_active {
                self.reset_active_attempt(Some(now));
                self.verdict = MoonwalkVerdict::Idle;
                self.cue_text = self.idle_cue();
            }
            return was_active;
        }

        self.stick_back_active = true;
        self.last_activity_at = Some(now);
        // Angle relative to straight back or straight forward (0° = center, -deg = left, +deg = right)
        let angle_deg = self.stick_x.atan2(self.stick_y.abs()).to_degrees();
        self.stick_angle_deg = angle_deg;

        if angle_deg.abs() >= STICK_SPINOUT_DEG {
            self.streak = 0;
            self.run_started_at = Some(now);
            self.duration_sec = 0.0;
            self.verdict = MoonwalkVerdict::SpinOut;
            self.cue_text = format!("SPIN OUT {:+.0}°", angle_deg);
            self.active_side = None;
            self.active_started_at = None;
            return true;
        }

        let side_opt = if angle_deg <= -STICK_WOBBLE_TRIGGER_DEG {
            Some(MoonwalkSide::Left)
        } else if angle_deg >= STICK_WOBBLE_TRIGGER_DEG {
            Some(MoonwalkSide::Right)
        } else {
            None
        };

        if let Some(side) = side_opt {
            match self.active_side {
                None => {
                    self.begin_side_hold(side, now);
                }
                Some(prev) if prev != side => {
                    let hold_ms = self
                        .active_started_at
                        .map(|t0| (now - t0).max(0.0) * 1000.0)
                        .unwrap_or(0.0);
                    self.record_completed_hold(prev, hold_ms, now, false);
                    self.active_side = Some(side);
                    self.active_started_at = Some(now);
                    self.overhold_fired = false;
                }
                Some(_) => {}
            }
        }
        true
    }

    /// Periodic frame tick so live hold-duration bar & switch-now / overhold cues animate smoothly.
    pub fn tick(&mut self, now: f64) -> bool {
        let mut changed = false;
        if let Some(side) = self.active_side {
            if let Some(t0) = self.active_started_at {
                let hold_ms = (now - t0).max(0.0) * 1000.0;
                if let Some(start) = self.run_started_at {
                    let dur = (now - start).max(0.0);
                    self.duration_sec = dur;
                    if dur > self.best_duration_sec {
                        self.best_duration_sec = dur;
                    }
                }
                if hold_ms >= self.overhold_ms() {
                    if !self.overhold_fired {
                        self.overhold_fired = true;
                        self.streak = 0;
                        self.run_started_at = Some(now);
                        self.duration_sec = 0.0;
                    }
                    self.verdict = MoonwalkVerdict::Overhold;
                    self.cue_text = format!("OVERHOLD {:.0}ms", hold_ms);
                    changed = true;
                } else if hold_ms >= self.switch_cue_ms() {
                    self.verdict = MoonwalkVerdict::SwitchNow;
                    self.cue_text = self.switch_cue(side.opposite());
                    changed = true;
                } else {
                    changed = true;
                }
            }
        } else if let Some(rel_at) = self.released_at {
            let gap_ms = (now - rel_at).max(0.0) * 1000.0;
            if gap_ms > GAP_BREAK_MS * 2.0 && self.streak > 0 {
                self.reset_active_attempt(Some(now));
                self.verdict = MoonwalkVerdict::Idle;
                self.cue_text = self.idle_cue();
                changed = true;
            }
        }
        changed
    }

    pub fn snapshot(&self, now: f64) -> MoonwalkSnapshot {
        let hold_ms = match (self.active_side, self.active_started_at) {
            (Some(_), Some(t0)) => (now - t0).max(0.0) * 1000.0,
            _ => 0.0,
        };
        let switch_now = self.active_side.is_some() && hold_ms >= self.switch_cue_ms();
        let next_side = if let Some(cur) = self.active_side {
            Some(cur.opposite())
        } else {
            self.last_released_side.map(|s| s.opposite())
        };

        let active_recent = self
            .last_activity_at
            .map(|t| (now - t) <= AUTO_HIDE_GRACE_SEC)
            .unwrap_or(false);
        let active = self.back_engaged() || active_recent;
        let visible = !self.auto_hide || active;

        let (avg_hold_ms, consistency_pct) = compute_rhythm_metrics(&self.recent_holds, self.target_ms);
        let overhold_ms = self.overhold_ms();
        let needle_pos = if self.controller_mode {
            (self.stick_angle_deg / STICK_SPINOUT_DEG).clamp(-1.0, 1.0)
        } else if let Some(side) = self.active_side {
            let progress = (hold_ms / overhold_ms.max(1.0)).clamp(0.0, 1.0);
            match side {
                MoonwalkSide::Left => -progress,
                MoonwalkSide::Right => progress,
            }
        } else {
            0.0
        };
        let slip_label = match self.verdict {
            MoonwalkVerdict::TooFast => "EARLY".to_string(),
            MoonwalkVerdict::Overhold => "LATE".to_string(),
            MoonwalkVerdict::Overlap => "OVERLAP".to_string(),
            MoonwalkVerdict::Gap => "GAP".to_string(),
            MoonwalkVerdict::SpinOut => "SPIN".to_string(),
            _ => String::new(),
        };

        MoonwalkSnapshot {
            active,
            visible,
            controller_mode: self.controller_mode,
            back_held: self.back_engaged(),
            left_held: if self.controller_mode {
                self.active_side == Some(MoonwalkSide::Left)
            } else {
                !self.left_sources.is_empty()
            },
            right_held: if self.controller_mode {
                self.active_side == Some(MoonwalkSide::Right)
            } else {
                !self.right_sources.is_empty()
            },
            active_side: self.active_side,
            next_side,
            switch_now,
            hold_ms,
            target_ms: self.target_ms,
            sweet_min_ms: self.sweet_min_ms(),
            sweet_max_ms: self.sweet_max_ms(),
            overhold_ms,
            last_overlap_ms: self.last_overlap_ms,
            last_gap_ms: self.last_gap_ms,
            streak: self.streak,
            best_streak: self.best_streak,
            duration_sec: self.duration_sec,
            best_duration_sec: self.best_duration_sec,
            avg_hold_ms,
            consistency_pct,
            verdict: self.verdict,
            cue_text: self.cue_text.clone(),
            left_key_label: self.left_key.clone(),
            right_key_label: self.right_key.clone(),
            back_key_label: self.back_key.clone(),
            direction_label: self.direction_label(),
            slip_label,
            needle_pos,
            stick_x: self.stick_x,
            stick_y: self.stick_y,
            stick_angle_deg: self.stick_angle_deg,
            recent_holds: self.recent_holds.iter().cloned().collect(),
        }
    }
}

fn compute_rhythm_metrics(samples: &VecDeque<HoldSample>, target_ms: f64) -> (f64, u8) {
    let valid: Vec<&HoldSample> = samples
        .iter()
        .filter(|s| s.grade != HoldGrade::Gap)
        .collect();
    if valid.is_empty() {
        return (0.0, 0);
    }
    let avg = valid.iter().map(|s| s.hold_ms).sum::<f64>() / valid.len() as f64;
    let mut score_sum = 0.0;
    for s in &valid {
        let rel_err = ((s.hold_ms - target_ms).abs() / target_ms.max(1.0)).min(1.0);
        let penalty = match s.grade {
            HoldGrade::Clean => 0.0,
            HoldGrade::Fast => 0.15,
            HoldGrade::Overlap => 0.45,
            HoldGrade::Overhold | HoldGrade::Gap => 0.70,
        };
        score_sum += (1.0 - rel_err * 0.85 - penalty).clamp(0.0, 1.0);
    }
    let pct = ((score_sum / valid.len() as f64) * 100.0).round() as u8;
    (avg, pct.min(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_ad_rhythm_fires_switch_now_and_builds_streak() {
        let mut coach = MoonwalkCoach::new(90, false, true, false);
        let mut t = 10.0;

        // Hold S to engage rear walking
        assert!(coach.on_key("S", true, "kb1", t));

        // 4 clean 90ms switches: A -> D -> A -> D -> A
        let keys = ["A", "D", "A", "D", "A"];
        for (idx, k) in keys.iter().enumerate() {
            coach.on_key(k, true, "kb1", t);
            // Mid-hold at 40ms -> not yet switch_now
            coach.tick(t + 0.040);
            let mid = coach.snapshot(t + 0.040);
            assert!(!mid.switch_now);

            // At 80ms -> switch_now lights up opposite key!
            coach.tick(t + 0.080);
            let cue = coach.snapshot(t + 0.080);
            assert!(cue.switch_now);
            assert_eq!(
                cue.next_side,
                Some(if *k == "A" {
                    MoonwalkSide::Right
                } else {
                    MoonwalkSide::Left
                })
            );
            assert_eq!(cue.verdict, MoonwalkVerdict::SwitchNow);

            // Release at 90ms
            t += 0.090;
            coach.on_key(k, false, "kb1", t);
            let after = coach.snapshot(t);
            assert_eq!(after.streak, (idx + 1) as u32);
            assert_eq!(after.verdict, MoonwalkVerdict::Clean);

            // Small 10ms transition gap before opposite press
            t += 0.010;
        }

        let snap = coach.snapshot(t);
        assert_eq!(snap.best_streak, 5);
        assert!((snap.avg_hold_ms - 90.0).abs() < 1.0);
        assert!(snap.consistency_pct >= 90);
    }

    #[test]
    fn detects_overhold_overlap_and_gap_diagnostics() {
        let mut coach = MoonwalkCoach::new(90, false, true, false);
        coach.on_key("S", true, "kb1", 1.0);

        // 1. Overhold (150ms > 130.5ms)
        coach.on_key("A", true, "kb1", 1.0);
        coach.tick(1.150);
        let oh = coach.snapshot(1.150);
        assert_eq!(oh.verdict, MoonwalkVerdict::Overhold);
        assert_eq!(oh.streak, 0);
        coach.on_key("A", false, "kb1", 1.155);

        // 2. Clean A (85ms) then press D while A stays held for 50ms -> OVERLAP
        coach.on_key("A", true, "kb1", 2.000);
        coach.on_key("D", true, "kb1", 2.085);
        coach.on_key("A", false, "kb1", 2.135);
        let ov = coach.snapshot(2.135);
        assert_eq!(ov.verdict, MoonwalkVerdict::Overlap);
        assert!((ov.last_overlap_ms - 50.0).abs() < 1.0);
        assert_eq!(ov.streak, 0);
        coach.on_key("D", false, "kb1", 2.200);

        // 3. Gap of 60ms between D release and A press -> GAP warning
        coach.on_key("A", true, "kb1", 2.260);
        let gap = coach.snapshot(2.260);
        assert_eq!(gap.verdict, MoonwalkVerdict::Gap);
        assert!((gap.last_gap_ms - 60.0).abs() < 1.0);
    }

    #[test]
    fn controller_rear_wobble_and_spinout_work() {
        let mut coach = MoonwalkCoach::new(90, false, true, true);
        // Sweep rear-left (-22 deg) for 90ms then rear-right (+22 deg)
        coach.on_stick(-0.37, 0.92, 5.000);
        coach.tick(5.080);
        let s1 = coach.snapshot(5.080);
        assert!(s1.switch_now);
        assert_eq!(s1.next_side, Some(MoonwalkSide::Right));

        coach.on_stick(0.37, 0.92, 5.090);
        let s2 = coach.snapshot(5.090);
        assert_eq!(s2.streak, 1);

        // Push past 55 deg -> SpinOut!
        coach.on_stick(0.90, 0.50, 5.150);
        let s3 = coach.snapshot(5.150);
        assert_eq!(s3.verdict, MoonwalkVerdict::SpinOut);
        assert_eq!(s3.streak, 0);
    }

    #[test]
    fn forward_looking_w_ad_moonwalk_arms_without_false_triggering_normal_running() {
        let mut coach = MoonwalkCoach::new(90, true, true, false);
        // Normal running (W + A held alone): must NOT wake auto-hide overlay!
        assert!(!coach.on_key("W", true, "kb1", 10.0));
        assert!(!coach.on_key("A", true, "kb1", 10.05));
        let running = coach.snapshot(10.10);
        assert!(!running.visible);

        // Now rapid switch to D (90ms later) while still holding W -> arms forward moonwalk!
        coach.on_key("A", false, "kb1", 10.14);
        assert!(coach.on_key("D", true, "kb1", 10.145));
        let mw = coach.snapshot(10.22);
        assert!(mw.visible);
        assert_eq!(mw.direction_label, "W");
        assert!(mw.streak >= 1);
        assert!(mw.needle_pos > 0.4);

        // Releasing W disarms cleanly
        coach.on_key("D", false, "kb1", 10.235);
        assert!(coach.on_key("W", false, "kb1", 10.24));
        assert_eq!(coach.snapshot(10.25).verdict, MoonwalkVerdict::Idle);
    }
}
