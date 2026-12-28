//! Silence-gated AutoRecordEngine, SteamOverlayTracker, RecordState, and audio dBFS math (1:1 parity with recorder.py).

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::chase::is_valid_f_key;

pub const DEFAULT_MIC_SOURCE: &str = "default_input";
pub const DEFAULT_WARN_MINUTES: i32 = 10;
pub const DEFAULT_IDLE_REMIND_SECONDS: i32 = 120;
pub const DEFAULT_MIN_RECORD_SECONDS: i32 = 180;
pub const PULSE_PERIOD_SECONDS: f64 = 2.2;
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "mov", "webm"];

pub const AUTO_START_MODES: &[&str] = &["prelobby", "loadscreen"];
pub const SILENCE_DB: f64 = -62.0;
pub const ACTIVE_DB: f64 = -55.0;
pub const MIN_MENU_AUDIO_SEC: f64 = 2.5;
pub const PRELOBBY_START_SEC: f64 = 1.25;
pub const LOADSCREEN_START_SEC: f64 = 6.0;
pub const TRIAL_ARM_STOP_SEC: f64 = 20.0;
pub const TRIAL_LOBBY_RETURN_ARM_SEC: f64 = 10.0;
pub const MANUAL_MIDMATCH_ARM_SEC: f64 = 60.0;
pub const UNLOAD_STOP_SEC: f64 = 2.5;
pub const GAME_EXIT_STOP_SEC: f64 = 3.0;
pub const STEAM_OVERLAY_UNMUTE_GRACE_SEC: f64 = 0.75;
pub const STEAM_OVERLAY_ACTIVE_AUDIO_RESET_SEC: f64 = 2.0;
pub const STEAM_OVERLAY_SEED_BYTES: u64 = 65536;
pub const STEAM_OVERLAY_MAX_READ_BYTES: u64 = 262144;

pub fn format_clock(seconds: f64) -> String {
    let total = (seconds.max(0.0)) as u64;
    let minutes = total / 60;
    let secs = total % 60;
    format!("{minutes:02}:{secs:02}")
}

pub fn format_min_threshold_badge(min_seconds: i32) -> String {
    let sec = min_seconds.max(0);
    if sec <= 0 {
        return String::new();
    }
    if sec % 60 == 0 {
        return format!("DEL <{}M", sec / 60);
    }
    if sec >= 60 && sec % 30 == 0 {
        return format!("DEL <{:.1}M", sec as f64 / 60.0);
    }
    format!("DEL <{sec}S")
}

pub fn default_dbd_video_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Videos")
        .join("DBD")
}

pub fn default_state_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local")
        .join("state")
        .join("entity-tracker-hud")
}

pub fn count_queued_uploads(queue_dir: &Path) -> usize {
    let Ok(rd) = fs::read_dir(queue_dir) else {
        return 0;
    };
    rd.flatten()
        .filter(|e| {
            let path = e.path();
            if !path.is_file() {
                return false;
            }
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with('.') {
                return false;
            }
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            VIDEO_EXTENSIONS.contains(&ext.as_str())
        })
        .count()
}

pub fn rms_dbfs_s16le(pcm_bytes: &[u8]) -> f64 {
    let sample_count = pcm_bytes.len() / 2;
    if sample_count == 0 {
        return -96.0;
    }
    let mut sum_sq: f64 = 0.0;
    for chunk in pcm_bytes.chunks_exact(2) {
        let s = i16::from_le_bytes([chunk[0], chunk[1]]) as f64;
        sum_sq += s * s;
    }
    let mean_sq = sum_sq / sample_count as f64;
    if mean_sq <= 1.0 {
        return -96.0;
    }
    (20.0 * (mean_sq.sqrt() / 32768.0).log10()).max(-96.0)
}

pub fn peak_to_dbfs(peak: f64) -> f64 {
    if peak <= 1e-5 {
        return -96.0;
    }
    (20.0 * peak.log10()).max(-96.0)
}

pub fn default_steam_webhelper_log() -> Option<PathBuf> {
    if let Ok(override_path) = std::env::var("DBD_STEAM_WEBHELPER_LOG") {
        let trimmed = override_path.trim();
        if !trimmed.is_empty() {
            let p = PathBuf::from(trimmed);
            return if p.is_file() { Some(p) } else { None };
        }
    }

    let mut candidates = Vec::new();
    if cfg!(windows) {
        for (env_key, fallback) in [
            ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            ("ProgramFiles", r"C:\Program Files"),
        ] {
            let base = std::env::var(env_key).unwrap_or_else(|_| fallback.to_string());
            candidates.push(PathBuf::from(base).join("Steam").join("logs").join("webhelper.txt"));
        }
    } else if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".local/share/Steam/logs/webhelper.txt"));
        candidates.push(home.join(".steam/steam/logs/webhelper.txt"));
        candidates.push(home.join(".steam/root/logs/webhelper.txt"));
        candidates.push(home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/logs/webhelper.txt"));
    }

    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for p in candidates {
        if let Ok(resolved) = fs::canonicalize(&p) {
            if let Ok(meta) = fs::metadata(&resolved) {
                if meta.is_file() {
                    if let Ok(mt) = meta.modified() {
                        if best.as_ref().map(|(b, _)| mt > *b).unwrap_or(true) {
                            best = Some((mt, resolved));
                        }
                    }
                }
            }
        }
    }
    best.map(|(_, p)| p)
}

#[derive(Debug)]
pub struct SteamOverlayTracker {
    explicit_path: Option<PathBuf>,
    auto_discover: bool,
    log_path: Option<PathBuf>,
    last_discover: f64,
    file_id: Option<u64>,
    offset: u64,
    partial: String,
    open_uids: HashSet<String>,
    opened_at: f64,
    unmute_grace_until: f64,
}

impl SteamOverlayTracker {
    pub fn new(log_path: Option<PathBuf>, auto_discover: bool) -> Self {
        Self {
            explicit_path: log_path.clone(),
            auto_discover,
            log_path,
            last_discover: -10.0,
            file_id: None,
            offset: 0,
            partial: String::new(),
            open_uids: HashSet::new(),
            opened_at: 0.0,
            unmute_grace_until: 0.0,
        }
    }

    pub fn notify_active_audio(&mut self, now: f64) {
        self.unmute_grace_until = 0.0;
        if !self.open_uids.is_empty()
            && (now - self.opened_at) >= STEAM_OVERLAY_ACTIVE_AUDIO_RESET_SEC
        {
            self.open_uids.clear();
        }
    }

    pub fn is_active(&mut self, now: f64) -> bool {
        self.poll(now);
        !self.open_uids.is_empty() || now < self.unmute_grace_until
    }

    fn resolve_path(&mut self, ts: f64) -> Option<PathBuf> {
        if let Some(ref p) = self.explicit_path {
            return if p.is_file() { Some(p.clone()) } else { None };
        }
        if let Some(ref p) = self.log_path {
            if p.is_file() {
                return Some(p.clone());
            }
        }
        if !self.auto_discover || (ts - self.last_discover) < 5.0 {
            return None;
        }
        self.last_discover = ts;
        self.log_path = default_steam_webhelper_log();
        self.log_path.clone()
    }

    fn poll(&mut self, ts: f64) {
        let Some(path) = self.resolve_path(ts) else {
            return;
        };
        let Ok(meta) = fs::metadata(&path) else {
            return;
        };
        let size = meta.len();
        #[cfg(unix)]
        let fid = {
            use std::os::unix::fs::MetadataExt;
            meta.ino()
        };
        #[cfg(not(unix))]
        let fid = size; // fallback rotation check via size < offset on Windows

        let seeding = self.file_id.is_none();
        if seeding {
            let start = size.saturating_sub(STEAM_OVERLAY_SEED_BYTES);
            self.file_id = Some(fid);
            self.offset = start;
            self.partial.clear();
        } else if (cfg!(unix) && self.file_id != Some(fid)) || size < self.offset {
            self.file_id = Some(fid);
            self.offset = 0;
            self.partial.clear();
        }

        if size <= self.offset {
            return;
        }

        let mut drop_first_partial = seeding && self.offset > 0;
        if size - self.offset > STEAM_OVERLAY_MAX_READ_BYTES {
            self.offset = size.saturating_sub(STEAM_OVERLAY_SEED_BYTES);
            self.partial.clear();
            drop_first_partial = true;
        }

        let Ok(mut fh) = File::open(&path) else {
            return;
        };
        if fh.seek(SeekFrom::Start(self.offset)).is_err() {
            return;
        }
        let mut raw = vec![0u8; (size - self.offset) as usize];
        let Ok(n) = fh.read(&mut raw) else {
            return;
        };
        raw.truncate(n);
        self.offset += n as u64;

        let mut text = format!("{}{}", self.partial, String::from_utf8_lossy(&raw));
        if drop_first_partial {
            if let Some(nl) = text.find('\n') {
                text = text[nl + 1..].to_string();
            } else {
                self.partial.clear();
                return;
            }
        }
        if !text.contains('\n') {
            let keep = text.len().saturating_sub(4096);
            self.partial = text[keep..].to_string();
            return;
        }

        let mut parts: Vec<&str> = text.split('\n').collect();
        let tail = parts.pop().unwrap_or("");
        let lines: Vec<String> = parts.into_iter().map(String::from).collect();
        self.partial = tail.to_string();

        for line in lines {
            if !line.contains("desktopoverlay_uid") {
                continue;
            }
            if line.contains("CreatingPopup") && line.contains("name:desktopoverlay_uid") {
                self.open_uids.clear();
                continue;
            }
            if let Some((uid, hidden_opt, dims)) = parse_steam_vis_line(&line) {
                if hidden_opt == Some(false) {
                    if let Some((w, h)) = dims {
                        if w > 0 && h > 0 {
                            self.open_uids.insert(uid);
                            self.opened_at = ts;
                            self.unmute_grace_until = 0.0;
                        }
                    }
                } else {
                    let was_open = !self.open_uids.is_empty();
                    self.open_uids.remove(&uid);
                    if was_open && self.open_uids.is_empty() && !seeding {
                        self.unmute_grace_until = ts + STEAM_OVERLAY_UNMUTE_GRACE_SEC;
                    }
                }
            }
        }
    }
}

fn parse_steam_vis_line(line: &str) -> Option<(String, Option<bool>, Option<(u32, u32)>)> {
    let idx = line.find("desktopoverlay_uid")?;
    let after_prefix = &line[idx + "desktopoverlay_uid".len()..];
    let uid_len = after_prefix
        .bytes()
        .take_while(|b| b.is_ascii_digit())
        .count();
    if uid_len == 0 {
        return None;
    }
    let uid = after_prefix[..uid_len].to_string();
    let rest = &after_prefix[uid_len..];
    let colon = rest.find(':')?;
    let body = rest[colon + 1..].trim_start();
    if body.contains("Applying safe browser shutdown") {
        return Some((uid, None, None));
    }
    if let Some(wh) = body.strip_prefix("WasHidden") {
        let wh = wh.trim_start();
        let hidden = if wh.starts_with('0') {
            false
        } else if wh.starts_with('1') {
            true
        } else {
            return None;
        };
        if let Some(close_paren) = wh.find(')') {
            let after_paren = wh[close_paren + 1..].trim();
            let token = after_paren.split_whitespace().next()?;
            let (ws, hs) = token.split_once('x')?;
            let w = ws.parse::<u32>().ok()?;
            let h = hs.parse::<u32>().ok()?;
            return Some((uid, Some(hidden), Some((w, h))));
        }
    }
    None
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct RecordSnapshot {
    pub running: bool,
    pub elapsed: f64,
    pub over_warn: bool,
    pub idle_elapsed: f64,
    pub idle_pulsing: bool,
    pub pulse: f64,
    pub queued_uploads: usize,
    pub auto_mode: bool,
    pub auto_armed: bool,
    pub audio_hint: String,
    pub status: String,
}

impl Default for RecordSnapshot {
    fn default() -> Self {
        Self {
            running: false,
            elapsed: 0.0,
            over_warn: false,
            idle_elapsed: 0.0,
            idle_pulsing: false,
            pulse: 0.0,
            queued_uploads: 0,
            auto_mode: false,
            auto_armed: false,
            audio_hint: String::new(),
            status: String::new(),
        }
    }
}

#[derive(Debug)]
pub struct RecordState {
    started_at: Option<f64>,
    stopped_at: f64,
    hotkey_sources: HashMap<String, HashSet<String>>,
    mod_sources: HashMap<String, HashSet<String>>,
    pub queued_uploads: usize,
    pub auto_armed: bool,
    pub audio_hint: String,
    pub status: String,
    flash_text: String,
    flash_until: f64,
}

impl RecordState {
    pub fn new(now: f64) -> Self {
        Self {
            started_at: None,
            stopped_at: now,
            hotkey_sources: HashMap::new(),
            mod_sources: HashMap::new(),
            queued_uploads: 0,
            auto_armed: false,
            audio_hint: String::new(),
            status: String::new(),
            flash_text: String::new(),
            flash_until: 0.0,
        }
    }

    /// Briefly display a transient status chip (e.g. `MARKED 02:41`) on the Recording pill.
    pub fn flash_status(&mut self, text: impl Into<String>, now: f64, duration_sec: f64) {
        self.flash_text = text.into();
        self.flash_until = now + duration_sec.max(0.2);
    }

    pub fn running(&self) -> bool {
        self.started_at.is_some()
    }

    pub fn current_elapsed(&self, now: f64) -> f64 {
        self.started_at.map(|s| (now - s).max(0.0)).unwrap_or(0.0)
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

    pub fn handle_hotkey(
        &mut self,
        key: &str,
        pressed: bool,
        source: &str,
        toggle_key: &str,
    ) -> Option<&'static str> {
        if !is_valid_f_key(key) {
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

        if key == toggle_key {
            return Some(if self.running() { "stop" } else { "start" });
        }
        None
    }

    pub fn mark_started(&mut self, now: f64) {
        self.started_at = Some(now);
        self.status.clear();
    }

    pub fn mark_stopped(&mut self, now: f64, status: &str) {
        self.started_at = None;
        self.stopped_at = now;
        self.status = status.to_string();
    }

    pub fn seed_demo(&mut self, now: f64) {
        self.started_at = Some(now - 614.0);
        self.queued_uploads = 1;
    }

    pub fn snapshot(
        &self,
        now: f64,
        warn_minutes: i32,
        idle_remind_seconds: i32,
        auto_mode: bool,
    ) -> RecordSnapshot {
        let warn_sec = warn_minutes.max(1) as f64 * 60.0;
        let remind_sec = idle_remind_seconds.max(5) as f64;

        let effective_status = if !self.flash_text.is_empty() && now < self.flash_until {
            self.flash_text.clone()
        } else {
            self.status.clone()
        };

        if let Some(started) = self.started_at {
            let elapsed = (now - started).max(0.0);
            return RecordSnapshot {
                running: true,
                elapsed,
                over_warn: elapsed >= warn_sec,
                idle_elapsed: 0.0,
                idle_pulsing: false,
                pulse: 0.0,
                queued_uploads: self.queued_uploads,
                auto_mode,
                auto_armed: self.auto_armed,
                audio_hint: self.audio_hint.clone(),
                status: effective_status,
            };
        }

        let idle_elapsed = (now - self.stopped_at).max(0.0);
        let pulsing = !auto_mode && idle_elapsed >= remind_sec;
        let pulse = if pulsing {
            let phase = ((idle_elapsed - remind_sec) / PULSE_PERIOD_SECONDS)
                * 2.0
                * std::f64::consts::PI;
            0.5 - 0.5 * phase.cos()
        } else {
            0.0
        };

        RecordSnapshot {
            running: false,
            elapsed: 0.0,
            over_warn: false,
            idle_elapsed,
            idle_pulsing: pulsing,
            pulse,
            queued_uploads: self.queued_uploads,
            auto_mode,
            auto_armed: self.auto_armed,
            audio_hint: self.audio_hint.clone(),
            status: effective_status,
        }
    }
}

#[derive(Debug, Default)]
pub struct AutoRecordEngine {
    pub seen_game_audio_sec: f64,
    pub silence_sec: f64,
    pub passed_loadscreen: bool,
    pub trial_audio_sec: f64,
    pub loud_match_sec: f64,
    pub stop_armed: bool,
    pub in_trial: bool,
    pub pending_phase: Option<&'static str>,
    pub missing_game_sec: f64,
    pub manual_stop_cooldown: bool,
    ignoring_silence: bool,
}

impl AutoRecordEngine {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn pop_phase(&mut self) -> Option<&'static str> {
        self.pending_phase.take()
    }

    pub fn on_manual_toggle(&mut self, started: bool) {
        self.silence_sec = 0.0;
        self.passed_loadscreen = false;
        self.trial_audio_sec = 0.0;
        self.loud_match_sec = 0.0;
        self.stop_armed = false;
        self.in_trial = false;
        self.missing_game_sec = 0.0;
        self.manual_stop_cooldown = !started;
        self.ignoring_silence = false;
    }

    fn reset_after_stop(&mut self) {
        self.seen_game_audio_sec = 0.0;
        self.silence_sec = 0.0;
        self.passed_loadscreen = false;
        self.trial_audio_sec = 0.0;
        self.loud_match_sec = 0.0;
        self.stop_armed = false;
        self.in_trial = false;
        self.missing_game_sec = 0.0;
        self.manual_stop_cooldown = false;
        self.ignoring_silence = false;
    }

    pub fn step(
        &mut self,
        dbfs: f64,
        dt: f64,
        recording: bool,
        dbd_running: bool,
        ignore_silence: bool,
        start_mode: &str,
    ) -> Option<&'static str> {
        if !dbd_running {
            self.silence_sec = 0.0;
            if self.passed_loadscreen || self.stop_armed || self.in_trial {
                self.missing_game_sec += dt;
                if self.missing_game_sec >= GAME_EXIT_STOP_SEC {
                    let had_trial = self.in_trial || self.passed_loadscreen || self.stop_armed;
                    let was_rec = recording && (self.passed_loadscreen || self.stop_armed);
                    self.reset_after_stop();
                    if had_trial {
                        self.pending_phase = Some("lobby_return");
                    }
                    if was_rec {
                        return Some("stop");
                    }
                }
            }
            return None;
        }

        self.missing_game_sec = 0.0;

        if dbfs > ACTIVE_DB {
            self.ignoring_silence = false;
            self.seen_game_audio_sec += dt;
            self.silence_sec = 0.0;
            self.manual_stop_cooldown = false;
            if self.passed_loadscreen {
                let was_zero = self.trial_audio_sec == 0.0;
                self.trial_audio_sec += dt;
                if was_zero {
                    self.in_trial = true;
                    self.pending_phase = Some("trial_spawn");
                }
                if recording && self.trial_audio_sec >= TRIAL_ARM_STOP_SEC {
                    self.stop_armed = true;
                }
            }
            if recording && dbfs > -33.0 {
                self.loud_match_sec += dt;
                if self.loud_match_sec >= MANUAL_MIDMATCH_ARM_SEC {
                    self.stop_armed = true;
                }
            }
            return None;
        }

        if dbfs < SILENCE_DB {
            if ignore_silence {
                if !self.ignoring_silence && self.silence_sec < PRELOBBY_START_SEC {
                    self.silence_sec = 0.0;
                }
                self.ignoring_silence = true;
                return None;
            }
            self.ignoring_silence = false;
            self.silence_sec += dt;

            if recording && self.stop_armed && self.silence_sec >= UNLOAD_STOP_SEC {
                self.reset_after_stop();
                self.pending_phase = Some("lobby_return");
                return Some("stop");
            }

            if !recording
                && self.in_trial
                && self.trial_audio_sec >= TRIAL_LOBBY_RETURN_ARM_SEC
                && self.silence_sec >= UNLOAD_STOP_SEC
            {
                self.reset_after_stop();
                self.pending_phase = Some("lobby_return");
                return None;
            }

            if self.seen_game_audio_sec >= MIN_MENU_AUDIO_SEC && !self.manual_stop_cooldown {
                if !self.passed_loadscreen && self.silence_sec >= LOADSCREEN_START_SEC {
                    self.passed_loadscreen = true;
                    self.trial_audio_sec = 0.0;
                    self.in_trial = false;
                    if !recording {
                        return Some("start");
                    }
                } else if !self.passed_loadscreen
                    && start_mode == "prelobby"
                    && !recording
                    && self.silence_sec >= PRELOBBY_START_SEC
                {
                    return Some("start");
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_record_engine_full_match_and_steam_mute_immunity() {
        let mut eng = AutoRecordEngine::new();
        // Menu audio
        for _ in 0..12 {
            assert_eq!(eng.step(-35.0, 0.25, false, true, false, "loadscreen"), None);
        }
        // Steam overlay mute must NOT trigger start
        for _ in 0..40 {
            assert_eq!(eng.step(-96.0, 0.25, false, true, true, "prelobby"), None);
        }
        // Loadscreen 6s silence -> starts recording
        let mut started = false;
        for _ in 0..25 {
            if eng.step(-96.0, 0.25, false, true, false, "loadscreen") == Some("start") {
                started = true;
                break;
            }
        }
        assert!(started);
        // Trial audio resumes -> trial_spawn phase fires
        assert_eq!(eng.step(-30.0, 0.25, true, true, false, "loadscreen"), None);
        assert_eq!(eng.pop_phase(), Some("trial_spawn"));
        // 20s trial audio arms stop
        for _ in 0..85 {
            eng.step(-30.0, 0.25, true, true, false, "loadscreen");
        }
        assert!(eng.stop_armed);
        // Post-match unload silence stops & emits lobby_return
        let mut stopped = false;
        for _ in 0..12 {
            if eng.step(-96.0, 0.25, true, true, false, "loadscreen") == Some("stop") {
                stopped = true;
                break;
            }
        }
        assert!(stopped);
        assert_eq!(eng.pop_phase(), Some("lobby_return"));
    }
}
