//! TOML configuration loader & writer (100% file-format compatible with Python v0.10.0 config.toml).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::chase::F_KEYS;
use crate::history::{DEFAULT_API_URL, HISTORY_ROLES, PALETTES, STATS_PERIODS};
use crate::position::is_valid_anchor;
use crate::recorder::{
    AUTO_START_MODES, DEFAULT_IDLE_REMIND_SECONDS, DEFAULT_MIC_SOURCE, DEFAULT_MIN_RECORD_SECONDS,
    DEFAULT_WARN_MINUTES,
};

pub const MAP_DISPLAY_MODES: &[&str] = &["box", "clock", "minimal", "zen"];
pub const INPUT_MODES: &[&str] = &["kbm", "xbox", "playstation"];

/// Return true if `key` is a valid bindable global/callout hotkey (or `""` = unbound).
pub fn is_valid_hotkey(key: &str) -> bool {
    let k = key.trim();
    if k.is_empty() {
        return true;
    }
    if F_KEYS.contains(&k) {
        return true;
    }
    if k.len() == 1 {
        let b = k.as_bytes()[0];
        return b.is_ascii_uppercase()
            || b.is_ascii_digit()
            || matches!(
                b,
                b'-' | b'=' | b'[' | b']' | b';' | b'\'' | b',' | b'.' | b'/' | b'\\' | b'`'
            );
    }
    matches!(
        k,
        "KP0"
            | "KP1"
            | "KP2"
            | "KP3"
            | "KP4"
            | "KP5"
            | "KP6"
            | "KP7"
            | "KP8"
            | "KP9"
            | "KPDOT"
            | "KPENTER"
            | "KPPLUS"
            | "KPMINUS"
            | "KPMULT"
            | "KPDIV"
            | "INSERT"
            | "DELETE"
            | "HOME"
            | "END"
            | "PGUP"
            | "PGDN"
            | "UP"
            | "DOWN"
            | "LEFT"
            | "RIGHT"
            | "PAUSE"
            | "SCROLLLOCK"
            | "PRINT"
            | "TAB"
            | "CAPS"
            | "SPACE"
            | "BACKSPACE"
            | "ENTER"
            | "M4"
            | "M5"
    )
}

/// Human-readable short keycap label for UI badges & overlays.
pub fn format_hotkey_label(key: &str) -> String {
    let k = key.trim();
    if k.is_empty() {
        return "Unbound".to_string();
    }
    match k {
        "KPDOT" => "KP.".to_string(),
        "KPENTER" => "KP↵".to_string(),
        "KPPLUS" => "KP+".to_string(),
        "KPMINUS" => "KP-".to_string(),
        "KPMULT" => "KP*".to_string(),
        "KPDIV" => "KP/".to_string(),
        "INSERT" => "Ins".to_string(),
        "DELETE" => "Del".to_string(),
        "PGUP" => "PgUp".to_string(),
        "PGDN" => "PgDn".to_string(),
        "SCROLLLOCK" => "ScrLk".to_string(),
        "BACKSPACE" => "Bksp".to_string(),
        other => other.to_string(),
    }
}

fn parse_hotkey_value(raw: &str, default: &str) -> String {
    let k = raw.trim().to_uppercase();
    if k.is_empty() || k == "NONE" {
        String::new()
    } else if is_valid_hotkey(&k) {
        k
    } else {
        default.to_string()
    }
}

pub const REBINDABLE_SLOTS: &[&str] = &["Q", "E", "R", "F", "SHIFT", "CTRL", "ALT", "SPACE"];

pub const BINDABLE_KEYS: &[&str] = &[
    "Q", "W", "E", "R", "T", "Y", "A", "S", "D", "F", "G", "H", "Z", "X", "C", "V", "B", "N", "M",
    "TAB", "CAPS", "SHIFT", "CTRL", "ALT", "SPACE", "1", "2", "3", "4", "5", "M1", "M2", "M3",
    "M4", "M5",
];

const BASE_KEY_TARGETS: &[&str] = &[
    "Q", "W", "E", "R", "A", "S", "D", "F", "SPACE", "SHIFT", "CTRL", "ALT", "1", "2", "3", "4",
    "5", "M1", "M2", "M3", "M4", "M5",
];

pub fn is_valid_bind_target(target: &str) -> bool {
    if BINDABLE_KEYS.contains(&target) {
        return true;
    }
    if target.len() == 1 {
        let b = target.as_bytes()[0];
        return b.is_ascii_uppercase() || b.is_ascii_digit();
    }
    false
}

pub fn normalize_key_bindings(raw: &BTreeMap<String, String>) -> BTreeMap<String, String> {
    let mut clean = BTreeMap::new();
    for (slot, target) in raw {
        let slot_norm = slot.trim().to_uppercase();
        let target_norm = target.trim().to_uppercase();
        if !REBINDABLE_SLOTS.contains(&slot_norm.as_str()) {
            continue;
        }
        if !is_valid_bind_target(&target_norm) {
            continue;
        }
        if target_norm != slot_norm {
            clean.insert(slot_norm, target_norm);
        }
    }
    clean
}

/// Resolve canonical Entity Tracker HUD config.toml, migrating legacy dbd-input-overlay non-destructively.
pub fn resolve_default_config_path(
    win32: bool,
    home_override: Option<&Path>,
    appdata_override: Option<&str>,
) -> PathBuf {
    let base_home = home_override
        .map(PathBuf::from)
        .or_else(dirs::home_dir)
        .unwrap_or_else(|| PathBuf::from("."));
    let win_appdata = appdata_override
        .map(String::from)
        .or_else(|| std::env::var("APPDATA").ok())
        .unwrap_or_default();

    let root = if win32 && !win_appdata.is_empty() {
        PathBuf::from(win_appdata)
    } else {
        base_home.join(".config")
    };

    let new_dir = root.join("entity-tracker-hud");
    let old_dir = root.join("dbd-input-overlay");
    let new_cfg = new_dir.join("config.toml");
    let old_cfg = old_dir.join("config.toml");

    if !new_cfg.exists() && old_cfg.is_file() {
        if fs::create_dir_all(&new_dir).is_ok() && fs::copy(&old_cfg, &new_cfg).is_ok() {
            let old_env = old_dir.join("upload.env");
            let new_env = new_dir.join("upload.env");
            if !new_env.exists() && old_env.is_file() {
                let _ = fs::copy(&old_env, &new_env);
            }
        } else {
            return old_cfg;
        }
    }
    new_cfg
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Config {
    pub output: String,
    pub master_scale: f64,
    pub anchor: String,
    pub scale: f64,
    pub margin: i32,
    pub pos_x: Option<f64>,
    pub pos_y: Option<f64>,
    pub panel_alpha: f64,
    pub accent: String,
    pub font: String,
    pub show_input: bool,
    pub input_mode: String,
    pub show_numbers: bool,
    pub show_extra_keys: bool,
    pub show_mouse: bool,
    pub show_mouse_buttons: bool,
    pub show_m4: bool,
    pub show_m5: bool,
    pub show_scroll: bool,
    pub key_bindings: BTreeMap<String, String>,
    pub mouse_device: String,
    pub keyboard_device: String,
    pub controller_device: String,
    pub settings_hotkey: String,
    pub quit_hotkey: String,
    pub input_alpha: Option<f64>,
    pub history_alpha: Option<f64>,
    pub stats_alpha: Option<f64>,
    pub chase_alpha: Option<f64>,
    pub record_alpha: Option<f64>,
    pub moonwalk_alpha: Option<f64>,
    pub show_history: bool,
    pub history_anchor: String,
    pub history_scale: f64,
    pub history_margin: i32,
    pub history_pos_x: Option<f64>,
    pub history_pos_y: Option<f64>,
    pub history_limit: i32,
    pub history_palette: String,
    pub history_header: bool,
    pub history_role: String,
    pub history_api_url: String,
    pub show_stats: bool,
    pub stats_anchor: String,
    pub stats_scale: f64,
    pub stats_margin: i32,
    pub stats_pos_x: Option<f64>,
    pub stats_pos_y: Option<f64>,
    pub stats_period: String,
    pub stats_show_overall: bool,
    pub stats_show_survivor: bool,
    pub stats_show_killer: bool,
    pub stats_show_recent_roles: bool,
    pub stats_show_recent_survivor: bool,
    pub stats_show_recent_killer: bool,
    pub stats_show_session: bool,
    pub show_chase: bool,
    pub chase_anchor: String,
    pub chase_scale: f64,
    pub chase_margin: i32,
    pub chase_pos_x: Option<f64>,
    pub chase_pos_y: Option<f64>,
    pub chase_limit: i32,
    pub chase_stats: bool,
    pub chase_toggle_key: String,
    pub chase_cancel_key: String,
    pub chase_reset_key: String,
    pub show_recording: bool,
    pub record_anchor: String,
    pub record_scale: f64,
    pub record_margin: i32,
    pub record_pos_x: Option<f64>,
    pub record_pos_y: Option<f64>,
    pub record_toggle_key: String,
    pub record_warn_minutes: i32,
    pub record_idle_remind_sec: i32,
    pub record_min_seconds: i32,
    pub record_mic: String,
    pub record_auto_audio: bool,
    pub record_auto_start: String,
    pub show_map: bool,
    pub map_anchor: String,
    pub map_scale: f64,
    pub map_margin: i32,
    pub map_pos_x: Option<f64>,
    pub map_pos_y: Option<f64>,
    pub map_alpha: f64,
    pub map_clock_alpha: f64,
    pub map_display_mode: String,
    pub map_picker_key: String,
    pub map_picker_alt_key: String,
    pub map_mode_cycle_key: String,
    pub map_flip_key: String,
    pub map_hide_key: String,
    pub map_rescan_key: String,
    pub map_idle_key: String,
    pub map_prev_realm_key: String,
    pub map_next_realm_key: String,
    pub map_prev_map_key: String,
    pub map_next_map_key: String,
    pub map_prev_variant_key: String,
    pub map_next_variant_key: String,
    pub map_auto_detect: bool,
    pub map_custom_variants: bool,
    pub map_show_api_stats: bool,
    pub stats_show_matchups: bool,
    pub show_moonwalk: bool,
    pub moonwalk_anchor: String,
    pub moonwalk_scale: f64,
    pub moonwalk_margin: i32,
    pub moonwalk_pos_x: Option<f64>,
    pub moonwalk_pos_y: Option<f64>,
    pub moonwalk_target_ms: i32,
    pub moonwalk_auto_hide: bool,
    pub moonwalk_only_with_s: bool,
    pub highlight_bookmark_key: String,
    pub record_auto_tag_clips: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            output: String::new(),
            master_scale: 1.0,
            anchor: "top-right".to_string(),
            scale: 1.0,
            margin: 16,
            pos_x: None,
            pos_y: None,
            panel_alpha: 0.28,
            accent: "#ff334b".to_string(),
            font: "Sans".to_string(),
            show_input: true,
            input_mode: "kbm".to_string(),
            show_numbers: true,
            show_extra_keys: true,
            show_mouse: true,
            show_mouse_buttons: false,
            show_m4: true,
            show_m5: true,
            show_scroll: true,
            key_bindings: BTreeMap::new(),
            mouse_device: String::new(),
            keyboard_device: String::new(),
            controller_device: String::new(),
            settings_hotkey: "F8".to_string(),
            quit_hotkey: "F10".to_string(),
            input_alpha: None,
            history_alpha: None,
            stats_alpha: None,
            chase_alpha: None,
            record_alpha: None,
            moonwalk_alpha: None,
            show_history: false,
            history_anchor: "top-left".to_string(),
            history_scale: 1.0,
            history_margin: 16,
            history_pos_x: None,
            history_pos_y: None,
            history_limit: 20,
            history_palette: "website".to_string(),
            history_header: false,
            history_role: "all".to_string(),
            history_api_url: DEFAULT_API_URL.to_string(),
            show_stats: false,
            stats_anchor: "top-left".to_string(),
            stats_scale: 1.0,
            stats_margin: 16,
            stats_pos_x: None,
            stats_pos_y: None,
            stats_period: "all".to_string(),
            stats_show_overall: true,
            stats_show_survivor: true,
            stats_show_killer: true,
            stats_show_recent_roles: true,
            stats_show_recent_survivor: true,
            stats_show_recent_killer: true,
            stats_show_session: false,
            show_chase: false,
            chase_anchor: "top-right".to_string(),
            chase_scale: 1.0,
            chase_margin: 16,
            chase_pos_x: None,
            chase_pos_y: None,
            chase_limit: 5,
            chase_stats: true,
            chase_toggle_key: "F1".to_string(),
            chase_cancel_key: "F2".to_string(),
            chase_reset_key: "F3".to_string(),
            show_recording: false,
            record_anchor: "top-right".to_string(),
            record_scale: 1.0,
            record_margin: 16,
            record_pos_x: None,
            record_pos_y: None,
            record_toggle_key: "F4".to_string(),
            record_warn_minutes: DEFAULT_WARN_MINUTES,
            record_idle_remind_sec: DEFAULT_IDLE_REMIND_SECONDS,
            record_min_seconds: DEFAULT_MIN_RECORD_SECONDS,
            record_mic: DEFAULT_MIC_SOURCE.to_string(),
            record_auto_audio: false,
            record_auto_start: "prelobby".to_string(),
            show_map: false,
            map_anchor: "bottom-right".to_string(),
            map_scale: 1.0,
            map_margin: 16,
            map_pos_x: None,
            map_pos_y: None,
            map_alpha: 0.52,
            map_clock_alpha: 0.90,
            map_display_mode: "box".to_string(),
            map_picker_key: "F5".to_string(),
            map_picker_alt_key: "KPDOT".to_string(),
            map_mode_cycle_key: "F6".to_string(),
            map_flip_key: "KP5".to_string(),
            map_hide_key: "KP0".to_string(),
            map_rescan_key: "KP8".to_string(),
            map_idle_key: "KP2".to_string(),
            map_prev_realm_key: "KP7".to_string(),
            map_next_realm_key: "KP9".to_string(),
            map_prev_map_key: "KP4".to_string(),
            map_next_map_key: "KP6".to_string(),
            map_prev_variant_key: "KP1".to_string(),
            map_next_variant_key: "KP3".to_string(),
            map_auto_detect: true,
            map_custom_variants: true,
            map_show_api_stats: true,
            stats_show_matchups: false,
            show_moonwalk: false,
            moonwalk_anchor: "bottom-center".to_string(),
            moonwalk_scale: 1.0,
            moonwalk_margin: 16,
            moonwalk_pos_x: None,
            moonwalk_pos_y: None,
            moonwalk_target_ms: crate::moonwalk::DEFAULT_MOONWALK_TARGET_MS,
            moonwalk_auto_hide: false,
            moonwalk_only_with_s: true,
            highlight_bookmark_key: "F7".to_string(),
            record_auto_tag_clips: true,
        }
    }
}

impl Config {
    pub fn effective_scale(&self, item_scale: f64) -> f64 {
        let scaled = ((item_scale * self.master_scale) * 1000.0).round_ties_even() / 1000.0;
        scaled.clamp(0.5, 2.5)
    }

    /// Resolve per-overlay background opacity (falling back to global `panel_alpha`).
    pub fn effective_alpha(&self, item_id: &str) -> f64 {
        let raw = match item_id {
            "input" => self.input_alpha.unwrap_or(self.panel_alpha),
            "history" => self.history_alpha.unwrap_or(self.panel_alpha),
            "stats" => self.stats_alpha.unwrap_or(self.panel_alpha),
            "chase" => self.chase_alpha.unwrap_or(self.panel_alpha),
            "record" => self.record_alpha.unwrap_or(self.panel_alpha),
            "map" => self.map_alpha,
            "moonwalk" => self.moonwalk_alpha.unwrap_or(self.panel_alpha),
            _ => self.panel_alpha,
        };
        raw.clamp(0.0, 1.0)
    }

    pub fn set_item_alpha(&mut self, item_id: &str, alpha: f64) -> &'static str {
        let val = (alpha.clamp(0.0, 1.0) * 100.0).round() / 100.0;
        match item_id {
            "input" => {
                self.input_alpha = Some(val);
                "input_alpha"
            }
            "history" => {
                self.history_alpha = Some(val);
                "history_alpha"
            }
            "stats" => {
                self.stats_alpha = Some(val);
                "stats_alpha"
            }
            "chase" => {
                self.chase_alpha = Some(val);
                "chase_alpha"
            }
            "record" => {
                self.record_alpha = Some(val);
                "record_alpha"
            }
            "map" => {
                self.map_alpha = val;
                "map_alpha"
            }
            "moonwalk" => {
                self.moonwalk_alpha = Some(val);
                "moonwalk_alpha"
            }
            _ => {
                self.panel_alpha = val;
                "panel_alpha"
            }
        }
    }

    pub fn clear_per_item_alphas(&mut self) {
        self.input_alpha = None;
        self.history_alpha = None;
        self.stats_alpha = None;
        self.chase_alpha = None;
        self.record_alpha = None;
        self.moonwalk_alpha = None;
    }

    pub fn bound_key(&self, slot: &str) -> String {
        let slot_norm = slot.to_uppercase();
        if let Some(target) = self.key_bindings.get(&slot_norm) {
            if is_valid_bind_target(target) {
                return target.clone();
            }
        }
        slot_norm
    }

    pub fn custom_extra_key_names(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .key_bindings
            .values()
            .filter(|t| is_valid_bind_target(t) && !BASE_KEY_TARGETS.contains(&t.as_str()))
            .cloned()
            .collect();
        out.sort();
        out.dedup();
        out
    }

    pub fn cycle_map_display_mode(&mut self) -> &'static str {
        let idx = MAP_DISPLAY_MODES
            .iter()
            .position(|&m| m == self.map_display_mode)
            .unwrap_or(0);
        let next = MAP_DISPLAY_MODES[(idx + 1) % MAP_DISPLAY_MODES.len()];
        self.map_display_mode = next.to_string();
        next
    }

    pub fn reset_all_hotkeys(&mut self) {
        let d = Self::default();
        self.settings_hotkey = d.settings_hotkey;
        self.quit_hotkey = d.quit_hotkey;
        self.chase_toggle_key = d.chase_toggle_key;
        self.chase_cancel_key = d.chase_cancel_key;
        self.chase_reset_key = d.chase_reset_key;
        self.record_toggle_key = d.record_toggle_key;
        self.highlight_bookmark_key = d.highlight_bookmark_key;
        self.map_picker_key = d.map_picker_key;
        self.map_picker_alt_key = d.map_picker_alt_key;
        self.map_mode_cycle_key = d.map_mode_cycle_key;
        self.map_flip_key = d.map_flip_key;
        self.map_hide_key = d.map_hide_key;
        self.map_rescan_key = d.map_rescan_key;
        self.map_idle_key = d.map_idle_key;
        self.map_prev_realm_key = d.map_prev_realm_key;
        self.map_next_realm_key = d.map_next_realm_key;
        self.map_prev_map_key = d.map_prev_map_key;
        self.map_next_map_key = d.map_next_map_key;
        self.map_prev_variant_key = d.map_prev_variant_key;
        self.map_next_variant_key = d.map_next_variant_key;
    }

    pub fn hotkey_field(&self, field: &str) -> &str {
        match field {
            "settings_hotkey" => &self.settings_hotkey,
            "quit_hotkey" => &self.quit_hotkey,
            "chase_toggle_key" => &self.chase_toggle_key,
            "chase_cancel_key" => &self.chase_cancel_key,
            "chase_reset_key" => &self.chase_reset_key,
            "record_toggle_key" => &self.record_toggle_key,
            "highlight_bookmark_key" => &self.highlight_bookmark_key,
            "map_picker_key" => &self.map_picker_key,
            "map_picker_alt_key" => &self.map_picker_alt_key,
            "map_mode_cycle_key" => &self.map_mode_cycle_key,
            "map_flip_key" => &self.map_flip_key,
            "map_hide_key" => &self.map_hide_key,
            "map_rescan_key" => &self.map_rescan_key,
            "map_idle_key" => &self.map_idle_key,
            "map_prev_realm_key" => &self.map_prev_realm_key,
            "map_next_realm_key" => &self.map_next_realm_key,
            "map_prev_map_key" => &self.map_prev_map_key,
            "map_next_map_key" => &self.map_next_map_key,
            "map_prev_variant_key" => &self.map_prev_variant_key,
            "map_next_variant_key" => &self.map_next_variant_key,
            _ => "",
        }
    }

    pub fn set_hotkey_field(&mut self, field: &str, key: &str) -> bool {
        let norm = key.trim().to_uppercase();
        if !norm.is_empty() && !is_valid_hotkey(&norm) {
            return false;
        }
        let slot = match field {
            "settings_hotkey" => &mut self.settings_hotkey,
            "quit_hotkey" => &mut self.quit_hotkey,
            "chase_toggle_key" => &mut self.chase_toggle_key,
            "chase_cancel_key" => &mut self.chase_cancel_key,
            "chase_reset_key" => &mut self.chase_reset_key,
            "record_toggle_key" => &mut self.record_toggle_key,
            "highlight_bookmark_key" => &mut self.highlight_bookmark_key,
            "map_picker_key" => &mut self.map_picker_key,
            "map_picker_alt_key" => &mut self.map_picker_alt_key,
            "map_mode_cycle_key" => &mut self.map_mode_cycle_key,
            "map_flip_key" => &mut self.map_flip_key,
            "map_hide_key" => &mut self.map_hide_key,
            "map_rescan_key" => &mut self.map_rescan_key,
            "map_idle_key" => &mut self.map_idle_key,
            "map_prev_realm_key" => &mut self.map_prev_realm_key,
            "map_next_realm_key" => &mut self.map_next_realm_key,
            "map_prev_map_key" => &mut self.map_prev_map_key,
            "map_next_map_key" => &mut self.map_next_map_key,
            "map_prev_variant_key" => &mut self.map_prev_variant_key,
            "map_next_variant_key" => &mut self.map_next_variant_key,
            _ => return false,
        };
        *slot = norm;
        true
    }
}

fn val_f64(v: &toml::Value) -> Option<f64> {
    v.as_float().or_else(|| v.as_integer().map(|i| i as f64))
}

fn val_i32(v: &toml::Value) -> Option<i32> {
    v.as_integer()
        .map(|i| i as i32)
        .or_else(|| v.as_float().map(|f| f as i32))
}

fn val_bool(v: &toml::Value) -> Option<bool> {
    v.as_bool()
}

fn val_str(v: &toml::Value) -> Option<String> {
    v.as_str().map(String::from)
}

pub fn load_config(path: &Path) -> Result<Config, String> {
    let raw = match fs::read_to_string(path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(e) => return Err(format!("Config could not be read: {e}")),
    };
    load_config_from_str(&raw)
}

pub fn load_config_from_str(raw: &str) -> Result<Config, String> {
    let root: toml::Value =
        toml::from_str(raw).map_err(|e| format!("Config could not be read: {e}"))?;
    let Some(tbl) = root.as_table() else {
        return Ok(Config::default());
    };

    let mut cfg = Config::default();

    if let Some(s) = tbl.get("output").and_then(val_str) {
        cfg.output = s;
    }
    if let Some(f) = tbl.get("master_scale").and_then(val_f64) {
        cfg.master_scale = f.clamp(0.6, 2.0);
    }
    if let Some(s) = tbl.get("anchor").and_then(val_str) {
        cfg.anchor = if is_valid_anchor(&s) { s } else { "top-right".to_string() };
    }
    if let Some(f) = tbl.get("scale").and_then(val_f64) {
        cfg.scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("margin").and_then(val_i32) {
        cfg.margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("pos_x").and_then(val_f64),
        tbl.get("pos_y").and_then(val_f64),
    ) {
        cfg.pos_x = Some(x.clamp(0.0, 1.0));
        cfg.pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("panel_alpha").and_then(val_f64) {
        cfg.panel_alpha = f.clamp(0.0, 1.0);
    }
    if let Some(s) = tbl.get("accent").and_then(val_str) {
        cfg.accent = s;
    }
    if let Some(s) = tbl.get("font").and_then(val_str) {
        cfg.font = s;
    }
    if let Some(b) = tbl.get("show_input").and_then(val_bool) {
        cfg.show_input = b;
    }
    if let Some(s) = tbl.get("input_mode").and_then(val_str) {
        let norm = s.trim().to_lowercase();
        cfg.input_mode = if INPUT_MODES.contains(&norm.as_str()) {
            norm
        } else {
            "kbm".to_string()
        };
    }
    if let Some(b) = tbl.get("show_numbers").and_then(val_bool) {
        cfg.show_numbers = b;
    }
    if let Some(b) = tbl.get("show_extra_keys").and_then(val_bool) {
        cfg.show_extra_keys = b;
    }
    if let Some(b) = tbl.get("show_mouse").and_then(val_bool) {
        cfg.show_mouse = b;
    }
    if let Some(b) = tbl.get("show_mouse_buttons").and_then(val_bool) {
        cfg.show_mouse_buttons = b;
    }
    if let Some(b) = tbl.get("show_m4").and_then(val_bool) {
        cfg.show_m4 = b;
    }
    if let Some(b) = tbl.get("show_m5").and_then(val_bool) {
        cfg.show_m5 = b;
    }
    if let Some(b) = tbl.get("show_scroll").and_then(val_bool) {
        cfg.show_scroll = b;
    }
    if let Some(kb_tbl) = tbl.get("key_bindings").and_then(|v| v.as_table()) {
        let mut raw_map = BTreeMap::new();
        for (k, v) in kb_tbl {
            if let Some(vs) = val_str(v) {
                raw_map.insert(k.clone(), vs);
            }
        }
        cfg.key_bindings = normalize_key_bindings(&raw_map);
    }
    if let Some(s) = tbl.get("mouse_device").and_then(val_str) {
        cfg.mouse_device = s;
    }
    if let Some(s) = tbl.get("keyboard_device").and_then(val_str) {
        cfg.keyboard_device = s;
    }
    if let Some(s) = tbl.get("controller_device").and_then(val_str) {
        cfg.controller_device = s;
    }
    if let Some(s) = tbl.get("settings_hotkey").and_then(val_str) {
        cfg.settings_hotkey = parse_hotkey_value(&s, "F8");
    }
    if let Some(s) = tbl.get("quit_hotkey").and_then(val_str) {
        cfg.quit_hotkey = parse_hotkey_value(&s, "F10");
    }
    if let Some(f) = tbl.get("input_alpha").and_then(val_f64) {
        cfg.input_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("history_alpha").and_then(val_f64) {
        cfg.history_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("stats_alpha").and_then(val_f64) {
        cfg.stats_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("chase_alpha").and_then(val_f64) {
        cfg.chase_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("record_alpha").and_then(val_f64) {
        cfg.record_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("moonwalk_alpha").and_then(val_f64) {
        cfg.moonwalk_alpha = Some(f.clamp(0.0, 1.0));
    }
    if let Some(b) = tbl.get("show_history").and_then(val_bool) {
        cfg.show_history = b;
    }
    if let Some(s) = tbl.get("history_anchor").and_then(val_str) {
        cfg.history_anchor = if is_valid_anchor(&s) { s } else { "top-left".to_string() };
    }
    if let Some(f) = tbl.get("history_scale").and_then(val_f64) {
        cfg.history_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("history_margin").and_then(val_i32) {
        cfg.history_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("history_pos_x").and_then(val_f64),
        tbl.get("history_pos_y").and_then(val_f64),
    ) {
        cfg.history_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.history_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(i) = tbl.get("history_limit").and_then(val_i32) {
        cfg.history_limit = i.clamp(5, 45);
    }
    if let Some(s) = tbl.get("history_palette").and_then(val_str) {
        cfg.history_palette = if PALETTES.contains(&s.as_str()) {
            s
        } else {
            "website".to_string()
        };
    }
    if let Some(b) = tbl.get("history_header").and_then(val_bool) {
        cfg.history_header = b;
    }
    if let Some(s) = tbl.get("history_role").and_then(val_str) {
        let r = s.trim().to_lowercase();
        cfg.history_role = if HISTORY_ROLES.contains(&r.as_str()) {
            r
        } else {
            "all".to_string()
        };
    }
    if let Some(s) = tbl.get("history_api_url").and_then(val_str) {
        let t = s.trim();
        if !t.is_empty() {
            cfg.history_api_url = t.to_string();
        }
    }
    if let Some(b) = tbl.get("show_stats").and_then(val_bool) {
        cfg.show_stats = b;
    }
    if let Some(s) = tbl.get("stats_anchor").and_then(val_str) {
        cfg.stats_anchor = if is_valid_anchor(&s) { s } else { "top-left".to_string() };
    }
    if let Some(f) = tbl.get("stats_scale").and_then(val_f64) {
        cfg.stats_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("stats_margin").and_then(val_i32) {
        cfg.stats_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("stats_pos_x").and_then(val_f64),
        tbl.get("stats_pos_y").and_then(val_f64),
    ) {
        cfg.stats_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.stats_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(s) = tbl.get("stats_period").and_then(val_str) {
        let p = s.trim().to_lowercase();
        cfg.stats_period = if STATS_PERIODS.contains(&p.as_str()) {
            p
        } else {
            "all".to_string()
        };
    }
    if let Some(b) = tbl.get("stats_show_overall").and_then(val_bool) {
        cfg.stats_show_overall = b;
    }
    if let Some(b) = tbl.get("stats_show_survivor").and_then(val_bool) {
        cfg.stats_show_survivor = b;
    }
    if let Some(b) = tbl.get("stats_show_killer").and_then(val_bool) {
        cfg.stats_show_killer = b;
    }
    if let Some(b) = tbl.get("stats_show_recent_roles").and_then(val_bool) {
        cfg.stats_show_recent_roles = b;
        cfg.stats_show_recent_survivor = b;
        cfg.stats_show_recent_killer = b;
    }
    if let Some(b) = tbl.get("stats_show_recent_survivor").and_then(val_bool) {
        cfg.stats_show_recent_survivor = b;
    }
    if let Some(b) = tbl.get("stats_show_recent_killer").and_then(val_bool) {
        cfg.stats_show_recent_killer = b;
    }
    cfg.stats_show_recent_roles =
        cfg.stats_show_recent_survivor || cfg.stats_show_recent_killer;
    if let Some(b) = tbl.get("stats_show_session").and_then(val_bool) {
        cfg.stats_show_session = b;
    }
    if let Some(b) = tbl.get("show_chase").and_then(val_bool) {
        cfg.show_chase = b;
    }
    if let Some(s) = tbl.get("chase_anchor").and_then(val_str) {
        cfg.chase_anchor = if is_valid_anchor(&s) { s } else { "top-right".to_string() };
    }
    if let Some(f) = tbl.get("chase_scale").and_then(val_f64) {
        cfg.chase_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("chase_margin").and_then(val_i32) {
        cfg.chase_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("chase_pos_x").and_then(val_f64),
        tbl.get("chase_pos_y").and_then(val_f64),
    ) {
        cfg.chase_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.chase_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(i) = tbl.get("chase_limit").and_then(val_i32) {
        cfg.chase_limit = i.clamp(1, 15);
    }
    if let Some(b) = tbl.get("chase_stats").and_then(val_bool) {
        cfg.chase_stats = b;
    }
    if let Some(s) = tbl.get("chase_toggle_key").and_then(val_str) {
        cfg.chase_toggle_key = parse_hotkey_value(&s, "F1");
    }
    if let Some(s) = tbl.get("chase_cancel_key").and_then(val_str) {
        cfg.chase_cancel_key = parse_hotkey_value(&s, "F2");
    }
    if let Some(s) = tbl.get("chase_reset_key").and_then(val_str) {
        cfg.chase_reset_key = parse_hotkey_value(&s, "F3");
    }
    if let Some(b) = tbl.get("show_recording").and_then(val_bool) {
        cfg.show_recording = b;
    }
    if let Some(s) = tbl.get("record_anchor").and_then(val_str) {
        cfg.record_anchor = if is_valid_anchor(&s) { s } else { "top-right".to_string() };
    }
    if let Some(f) = tbl.get("record_scale").and_then(val_f64) {
        cfg.record_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("record_margin").and_then(val_i32) {
        cfg.record_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("record_pos_x").and_then(val_f64),
        tbl.get("record_pos_y").and_then(val_f64),
    ) {
        cfg.record_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.record_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(s) = tbl.get("record_toggle_key").and_then(val_str) {
        cfg.record_toggle_key = parse_hotkey_value(&s, "F4");
    }
    if let Some(i) = tbl.get("record_warn_minutes").and_then(val_i32) {
        cfg.record_warn_minutes = i.clamp(1, 60);
    }
    if let Some(i) = tbl.get("record_idle_remind_sec").and_then(val_i32) {
        cfg.record_idle_remind_sec = i.clamp(15, 900);
    }
    if let Some(i) = tbl.get("record_min_seconds").and_then(val_i32) {
        cfg.record_min_seconds = i.clamp(0, 1800);
    } else if let Some(f) = tbl.get("record_min_minutes").and_then(val_f64) {
        cfg.record_min_seconds = ((f * 60.0).round_ties_even() as i32).clamp(0, 1800);
    }
    if let Some(s) = tbl.get("record_mic").and_then(val_str) {
        let t = s.trim();
        if !t.is_empty() {
            cfg.record_mic = t.to_string();
        }
    }
    if let Some(b) = tbl.get("record_auto_audio").and_then(val_bool) {
        cfg.record_auto_audio = b;
    } else if let Some(b) = tbl.get("record_audio_experiment").and_then(val_bool) {
        cfg.record_auto_audio = b;
    }
    if let Some(s) = tbl.get("record_auto_start").and_then(val_str) {
        let m = s.to_lowercase();
        cfg.record_auto_start = if AUTO_START_MODES.contains(&m.as_str()) {
            m
        } else {
            "prelobby".to_string()
        };
    }
    if let Some(b) = tbl.get("show_map").and_then(val_bool) {
        cfg.show_map = b;
    }
    if let Some(s) = tbl.get("map_anchor").and_then(val_str) {
        cfg.map_anchor = if is_valid_anchor(&s) { s } else { "bottom-right".to_string() };
    }
    if let Some(f) = tbl.get("map_scale").and_then(val_f64) {
        cfg.map_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("map_margin").and_then(val_i32) {
        cfg.map_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("map_pos_x").and_then(val_f64),
        tbl.get("map_pos_y").and_then(val_f64),
    ) {
        cfg.map_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.map_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(f) = tbl.get("map_alpha").and_then(val_f64) {
        cfg.map_alpha = f.clamp(0.0, 1.0);
    }
    if let Some(f) = tbl.get("map_clock_alpha").and_then(val_f64) {
        cfg.map_clock_alpha = f.clamp(0.0, 1.0);
    }
    if let Some(s) = tbl.get("map_display_mode").and_then(val_str) {
        let m = s.to_lowercase();
        cfg.map_display_mode = if MAP_DISPLAY_MODES.contains(&m.as_str()) {
            m
        } else {
            "box".to_string()
        };
    }
    if let Some(s) = tbl.get("map_picker_key").and_then(val_str) {
        cfg.map_picker_key = parse_hotkey_value(&s, "F5");
    }
    if let Some(s) = tbl.get("map_picker_alt_key").and_then(val_str) {
        cfg.map_picker_alt_key = parse_hotkey_value(&s, "KPDOT");
    }
    if let Some(s) = tbl.get("map_mode_cycle_key").and_then(val_str) {
        cfg.map_mode_cycle_key = parse_hotkey_value(&s, "F6");
    }
    if let Some(s) = tbl.get("map_flip_key").and_then(val_str) {
        cfg.map_flip_key = parse_hotkey_value(&s, "KP5");
    }
    if let Some(s) = tbl.get("map_hide_key").and_then(val_str) {
        cfg.map_hide_key = parse_hotkey_value(&s, "KP0");
    }
    if let Some(s) = tbl.get("map_rescan_key").and_then(val_str) {
        cfg.map_rescan_key = parse_hotkey_value(&s, "KP8");
    }
    if let Some(s) = tbl.get("map_idle_key").and_then(val_str) {
        cfg.map_idle_key = parse_hotkey_value(&s, "KP2");
    }
    if let Some(s) = tbl.get("map_prev_realm_key").and_then(val_str) {
        cfg.map_prev_realm_key = parse_hotkey_value(&s, "KP7");
    }
    if let Some(s) = tbl.get("map_next_realm_key").and_then(val_str) {
        cfg.map_next_realm_key = parse_hotkey_value(&s, "KP9");
    }
    if let Some(s) = tbl.get("map_prev_map_key").and_then(val_str) {
        cfg.map_prev_map_key = parse_hotkey_value(&s, "KP4");
    }
    if let Some(s) = tbl.get("map_next_map_key").and_then(val_str) {
        cfg.map_next_map_key = parse_hotkey_value(&s, "KP6");
    }
    if let Some(s) = tbl.get("map_prev_variant_key").and_then(val_str) {
        cfg.map_prev_variant_key = parse_hotkey_value(&s, "KP1");
    }
    if let Some(s) = tbl.get("map_next_variant_key").and_then(val_str) {
        cfg.map_next_variant_key = parse_hotkey_value(&s, "KP3");
    }
    if let Some(b) = tbl.get("map_auto_detect").and_then(val_bool) {
        cfg.map_auto_detect = b;
    }
    if let Some(b) = tbl.get("map_custom_variants").and_then(val_bool) {
        cfg.map_custom_variants = b;
    }
    if let Some(b) = tbl.get("map_show_api_stats").and_then(val_bool) {
        cfg.map_show_api_stats = b;
    }
    if let Some(b) = tbl.get("stats_show_matchups").and_then(val_bool) {
        cfg.stats_show_matchups = b;
    }
    if let Some(b) = tbl.get("show_moonwalk").and_then(val_bool) {
        cfg.show_moonwalk = b;
    }
    if let Some(s) = tbl.get("moonwalk_anchor").and_then(val_str) {
        cfg.moonwalk_anchor = if is_valid_anchor(&s) {
            s
        } else {
            "bottom-center".to_string()
        };
    }
    if let Some(f) = tbl.get("moonwalk_scale").and_then(val_f64) {
        cfg.moonwalk_scale = f.clamp(0.6, 2.0);
    }
    if let Some(i) = tbl.get("moonwalk_margin").and_then(val_i32) {
        cfg.moonwalk_margin = i.max(0);
    }
    if let (Some(x), Some(y)) = (
        tbl.get("moonwalk_pos_x").and_then(val_f64),
        tbl.get("moonwalk_pos_y").and_then(val_f64),
    ) {
        cfg.moonwalk_pos_x = Some(x.clamp(0.0, 1.0));
        cfg.moonwalk_pos_y = Some(y.clamp(0.0, 1.0));
    }
    if let Some(i) = tbl.get("moonwalk_target_ms").and_then(val_i32) {
        cfg.moonwalk_target_ms = i.clamp(
            crate::moonwalk::MIN_MOONWALK_TARGET_MS,
            crate::moonwalk::MAX_MOONWALK_TARGET_MS,
        );
    }
    if let Some(b) = tbl.get("moonwalk_auto_hide").and_then(val_bool) {
        cfg.moonwalk_auto_hide = b;
    }
    if let Some(b) = tbl.get("moonwalk_only_with_s").and_then(val_bool) {
        cfg.moonwalk_only_with_s = b;
    }
    if let Some(s) = tbl.get("highlight_bookmark_key").and_then(val_str) {
        cfg.highlight_bookmark_key = parse_hotkey_value(&s, "F7");
    }
    if let Some(b) = tbl.get("record_auto_tag_clips").and_then(val_bool) {
        cfg.record_auto_tag_clips = b;
    }

    Ok(cfg)
}

fn q(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

pub fn format_config_toml(cfg: &Config) -> String {
    let mut lines: Vec<String> = vec![
        format!("output = {}", q(&cfg.output)),
        format!("master_scale = {}", cfg.master_scale),
        format!("anchor = {}", q(&cfg.anchor)),
        format!("scale = {}", cfg.scale),
        format!("margin = {}", cfg.margin),
    ];
    if let (Some(x), Some(y)) = (cfg.pos_x, cfg.pos_y) {
        lines.push(format!("pos_x = {x:.4}"));
        lines.push(format!("pos_y = {y:.4}"));
    }
    lines.extend([
        format!("panel_alpha = {}", cfg.panel_alpha),
        format!("accent = {}", q(&cfg.accent)),
        format!("font = {}", q(&cfg.font)),
        format!("show_input = {}", cfg.show_input),
        format!("input_mode = {}", q(&cfg.input_mode)),
        format!("show_numbers = {}", cfg.show_numbers),
        format!("show_extra_keys = {}", cfg.show_extra_keys),
        format!("show_mouse = {}", cfg.show_mouse),
        format!("show_mouse_buttons = {}", cfg.show_mouse_buttons),
        format!("show_m4 = {}", cfg.show_m4),
        format!("show_m5 = {}", cfg.show_m5),
        format!("show_scroll = {}", cfg.show_scroll),
        format!("mouse_device = {}", q(&cfg.mouse_device)),
        format!("keyboard_device = {}", q(&cfg.keyboard_device)),
        format!("controller_device = {}", q(&cfg.controller_device)),
        format!("settings_hotkey = {}", q(&cfg.settings_hotkey)),
        format!("quit_hotkey = {}", q(&cfg.quit_hotkey)),
        format!("show_history = {}", cfg.show_history),
        format!("history_anchor = {}", q(&cfg.history_anchor)),
        format!("history_scale = {}", cfg.history_scale),
        format!("history_margin = {}", cfg.history_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.history_pos_x, cfg.history_pos_y) {
        lines.push(format!("history_pos_x = {x:.4}"));
        lines.push(format!("history_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("history_limit = {}", cfg.history_limit),
        format!("history_palette = {}", q(&cfg.history_palette)),
        format!("history_header = {}", cfg.history_header),
        format!("history_role = {}", q(&cfg.history_role)),
        format!("history_api_url = {}", q(&cfg.history_api_url)),
        format!("show_stats = {}", cfg.show_stats),
        format!("stats_anchor = {}", q(&cfg.stats_anchor)),
        format!("stats_scale = {}", cfg.stats_scale),
        format!("stats_margin = {}", cfg.stats_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.stats_pos_x, cfg.stats_pos_y) {
        lines.push(format!("stats_pos_x = {x:.4}"));
        lines.push(format!("stats_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("stats_period = {}", q(&cfg.stats_period)),
        format!("stats_show_overall = {}", cfg.stats_show_overall),
        format!("stats_show_survivor = {}", cfg.stats_show_survivor),
        format!("stats_show_killer = {}", cfg.stats_show_killer),
        format!(
            "stats_show_recent_roles = {}",
            cfg.stats_show_recent_survivor || cfg.stats_show_recent_killer
        ),
        format!(
            "stats_show_recent_survivor = {}",
            cfg.stats_show_recent_survivor
        ),
        format!("stats_show_recent_killer = {}", cfg.stats_show_recent_killer),
        format!("stats_show_session = {}", cfg.stats_show_session),
        format!("stats_show_matchups = {}", cfg.stats_show_matchups),
        format!("show_chase = {}", cfg.show_chase),
        format!("chase_anchor = {}", q(&cfg.chase_anchor)),
        format!("chase_scale = {}", cfg.chase_scale),
        format!("chase_margin = {}", cfg.chase_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.chase_pos_x, cfg.chase_pos_y) {
        lines.push(format!("chase_pos_x = {x:.4}"));
        lines.push(format!("chase_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("chase_limit = {}", cfg.chase_limit),
        format!("chase_stats = {}", cfg.chase_stats),
        format!("chase_toggle_key = {}", q(&cfg.chase_toggle_key)),
        format!("chase_cancel_key = {}", q(&cfg.chase_cancel_key)),
        format!("chase_reset_key = {}", q(&cfg.chase_reset_key)),
        format!("show_recording = {}", cfg.show_recording),
        format!("record_anchor = {}", q(&cfg.record_anchor)),
        format!("record_scale = {}", cfg.record_scale),
        format!("record_margin = {}", cfg.record_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.record_pos_x, cfg.record_pos_y) {
        lines.push(format!("record_pos_x = {x:.4}"));
        lines.push(format!("record_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("record_toggle_key = {}", q(&cfg.record_toggle_key)),
        format!("record_warn_minutes = {}", cfg.record_warn_minutes),
        format!("record_idle_remind_sec = {}", cfg.record_idle_remind_sec),
        format!("record_min_seconds = {}", cfg.record_min_seconds),
        format!("record_mic = {}", q(&cfg.record_mic)),
        format!("record_auto_audio = {}", cfg.record_auto_audio),
        format!("record_auto_start = {}", q(&cfg.record_auto_start)),
        format!("highlight_bookmark_key = {}", q(&cfg.highlight_bookmark_key)),
        format!("record_auto_tag_clips = {}", cfg.record_auto_tag_clips),
        format!("show_map = {}", cfg.show_map),
        format!("map_anchor = {}", q(&cfg.map_anchor)),
        format!("map_scale = {}", cfg.map_scale),
        format!("map_margin = {}", cfg.map_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.map_pos_x, cfg.map_pos_y) {
        lines.push(format!("map_pos_x = {x:.4}"));
        lines.push(format!("map_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("map_alpha = {}", cfg.map_alpha),
        format!("map_clock_alpha = {}", cfg.map_clock_alpha),
        format!("map_display_mode = {}", q(&cfg.map_display_mode)),
        format!("map_picker_key = {}", q(&cfg.map_picker_key)),
        format!("map_picker_alt_key = {}", q(&cfg.map_picker_alt_key)),
        format!("map_mode_cycle_key = {}", q(&cfg.map_mode_cycle_key)),
        format!("map_flip_key = {}", q(&cfg.map_flip_key)),
        format!("map_hide_key = {}", q(&cfg.map_hide_key)),
        format!("map_rescan_key = {}", q(&cfg.map_rescan_key)),
        format!("map_idle_key = {}", q(&cfg.map_idle_key)),
        format!("map_prev_realm_key = {}", q(&cfg.map_prev_realm_key)),
        format!("map_next_realm_key = {}", q(&cfg.map_next_realm_key)),
        format!("map_prev_map_key = {}", q(&cfg.map_prev_map_key)),
        format!("map_next_map_key = {}", q(&cfg.map_next_map_key)),
        format!("map_prev_variant_key = {}", q(&cfg.map_prev_variant_key)),
        format!("map_next_variant_key = {}", q(&cfg.map_next_variant_key)),
        format!("map_auto_detect = {}", cfg.map_auto_detect),
        format!("map_custom_variants = {}", cfg.map_custom_variants),
        format!("map_show_api_stats = {}", cfg.map_show_api_stats),
        format!("show_moonwalk = {}", cfg.show_moonwalk),
        format!("moonwalk_anchor = {}", q(&cfg.moonwalk_anchor)),
        format!("moonwalk_scale = {}", cfg.moonwalk_scale),
        format!("moonwalk_margin = {}", cfg.moonwalk_margin),
    ]);
    if let (Some(x), Some(y)) = (cfg.moonwalk_pos_x, cfg.moonwalk_pos_y) {
        lines.push(format!("moonwalk_pos_x = {x:.4}"));
        lines.push(format!("moonwalk_pos_y = {y:.4}"));
    }
    lines.extend([
        format!("moonwalk_target_ms = {}", cfg.moonwalk_target_ms),
        format!("moonwalk_auto_hide = {}", cfg.moonwalk_auto_hide),
        format!("moonwalk_only_with_s = {}", cfg.moonwalk_only_with_s),
    ]);
    for (k, v) in [
        ("input_alpha", cfg.input_alpha),
        ("history_alpha", cfg.history_alpha),
        ("stats_alpha", cfg.stats_alpha),
        ("chase_alpha", cfg.chase_alpha),
        ("record_alpha", cfg.record_alpha),
        ("moonwalk_alpha", cfg.moonwalk_alpha),
    ] {
        if let Some(a) = v {
            lines.push(format!("{k} = {a:.2}"));
        }
    }

    let clean_binds = normalize_key_bindings(&cfg.key_bindings);
    if !clean_binds.is_empty() {
        lines.push(String::new());
        lines.push("[key_bindings]".to_string());
        for &slot in REBINDABLE_SLOTS {
            if let Some(target) = clean_binds.get(slot) {
                lines.push(format!("{slot} = {}", q(target)));
            }
        }
    }
    let mut out = lines.join("\n");
    out.push('\n');
    out
}

pub fn save_config(path: &Path, cfg: &Config) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed creating config dir: {e}"))?;
    }
    let tmp = path.with_file_name(format!(
        "{}.tmp",
        path.file_name().and_then(|s| s.to_str()).unwrap_or("config.toml")
    ));
    let content = format_config_toml(cfg);
    fs::write(&tmp, content).map_err(|e| format!("Failed writing temp config: {e}"))?;
    fs::rename(&tmp, path).map_err(|e| format!("Failed replacing config: {e}"))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_clamping_match_python() {
        let mut cfg = Config::default();
        assert_eq!(cfg.settings_hotkey, "F8");
        cfg.settings_hotkey = "F7".to_string();
        cfg.show_stats = true;
        cfg.history_role = "survivor".to_string();
        cfg.stats_period = "week".to_string();
        cfg.key_bindings.insert("Q".to_string(), "M4".to_string());

        let txt = format_config_toml(&cfg);
        let parsed = load_config_from_str(&txt).unwrap();
        assert_eq!(parsed, cfg);

        let clamped = load_config_from_str(
            "scale = 99\npanel_alpha = -1\nmargin = -5\nsettings_hotkey = \"F99\"\nhistory_role = \"x\"\nstats_period = \"y\"\n",
        )
        .unwrap();
        assert_eq!(clamped.scale, 2.0);
        assert_eq!(clamped.panel_alpha, 0.0);
        assert_eq!(clamped.margin, 0);
        assert_eq!(clamped.settings_hotkey, "F8");
        assert_eq!(clamped.history_role, "all");
        assert_eq!(clamped.stats_period, "all");

        // Independent mix-and-match recent role strips + legacy compatibility
        let legacy_off = load_config_from_str("stats_show_recent_roles = false\n").unwrap();
        assert!(!legacy_off.stats_show_recent_survivor);
        assert!(!legacy_off.stats_show_recent_killer);
        assert!(!legacy_off.stats_show_recent_roles);

        let custom = Config {
            stats_show_overall: false,
            stats_show_survivor: true,
            stats_show_killer: false,
            stats_show_recent_survivor: false,
            stats_show_recent_killer: true,
            stats_show_recent_roles: true,
            stats_show_matchups: true,
            ..Config::default()
        };
        let roundtrip = load_config_from_str(&format_config_toml(&custom)).unwrap();
        assert_eq!(roundtrip, custom);
    }
}
