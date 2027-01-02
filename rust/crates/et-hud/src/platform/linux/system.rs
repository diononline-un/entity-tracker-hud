//! Linux OS integrations: libsecret keyring (`secret-tool`), multi-compositor monitor/focus,
//! passive PipeWire audio monitor (`parec`), passive banner OCR (`grim`/`import` + `tesseract`),
//! `gpu-screen-recorder`, desktop launcher installer, and `--doctor`.

use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use et_core::map_callout::{
    compute_banner_crop_rect, compute_banner_exclude_rects, png_average_luma,
    prepare_raw_banner_png_for_ocr, preprocess_banner_png_for_ocr,
};
use et_core::obs_recorder::ObsRecorder;
use et_core::recorder::{default_dbd_video_dir, rms_dbfs_s16le, SteamOverlayTracker};

use crate::platform::linux::evdev_input;
use crate::platform::{MonitorInfo, OcrCaptureResult, PlatformEvent, PlatformSystem};

fn is_executable_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|meta| meta.is_file() && (meta.permissions().mode() & 0o111) != 0)
        .unwrap_or(false)
}

fn which(cmd: &str) -> bool {
    if cmd.is_empty() {
        return false;
    }
    if cmd.contains('/') {
        return is_executable_file(Path::new(cmd));
    }
    let Some(path_var) = env::var_os("PATH") else {
        return false;
    };
    env::split_paths(&path_var).any(|dir| is_executable_file(&dir.join(cmd)))
}

fn matches_dbd(s: &str) -> bool {
    let low = s.to_lowercase();
    low.contains("381210") || low.contains("deadbydaylight") || low.contains("dead by daylight")
}

struct GsrSession {
    child: Child,
    output_path: PathBuf,
    started_at: Instant,
    has_script_hook: bool,
    has_gdrive_queue: bool,
}

pub struct LinuxSystem {
    recorder: Mutex<Option<GsrSession>>,
    obs: Mutex<ObsRecorder>,
}

impl Default for LinuxSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl LinuxSystem {
    pub fn new() -> Self {
        Self {
            recorder: Mutex::new(None),
            obs: Mutex::new(ObsRecorder::new(None, None, None)),
        }
    }
}

impl PlatformSystem for LinuxSystem {
    fn is_linux(&self) -> bool {
        true
    }

    fn read_token(&self) -> (String, bool) {
        if let Ok(env_tok) = env::var("ENTITY_TRACKER_TOKEN") {
            let t = env_tok.trim().to_string();
            if !t.is_empty() {
                return (t, true);
            }
        }
        if !which("secret-tool") {
            return (String::new(), false);
        }
        let lookup = |args: &[&str]| -> Option<String> {
            let out = Command::new("secret-tool").args(args).output().ok()?;
            if !out.status.success() {
                return None;
            }
            let raw = String::from_utf8_lossy(&out.stdout).trim().to_string();
            let clean = raw
                .strip_prefix("Bearer ")
                .or_else(|| raw.strip_prefix("bearer "))
                .unwrap_or(&raw)
                .trim()
                .to_string();
            (!clean.is_empty()).then_some(clean)
        };

        // 1. Canonical Rust v2 libsecret entry
        if let Some(tok) = lookup(&[
            "lookup",
            "service",
            "entity-tracker-hud",
            "account",
            "api-token",
        ]) {
            return (tok, true);
        }

        // 2. Seamless migration from Python v0.6–v0.10 libsecret entries
        let legacy_queries: &[&[&str]] = &[
            &[
                "lookup",
                "xdg:schema",
                "io.github.entitytracker.EntityTrackerHud",
                "service",
                "entity-tracker",
            ],
            &[
                "lookup",
                "xdg:schema",
                "io.github.diononline.DbdInputOverlay",
                "service",
                "entity-tracker",
            ],
            &["lookup", "service", "entity-tracker"],
        ];
        for q in legacy_queries {
            if let Some(tok) = lookup(q) {
                // Mirror into Rust v2 entry non-destructively so future lookups are instant
                let _ = self.save_token(&tok);
                return (tok, true);
            }
        }
        (String::new(), true)
    }

    fn save_token(&self, token: &str) -> (bool, String) {
        if !which("secret-tool") {
            return (
                false,
                "secret-tool not found — set ENTITY_TRACKER_TOKEN in your environment".to_string(),
            );
        }
        let mut child = match Command::new("secret-tool")
            .args([
                "store",
                "--label=Entity Tracker HUD API Token",
                "service",
                "entity-tracker-hud",
                "account",
                "api-token",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => return (false, format!("Keyring error: {e}")),
        };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(token.as_bytes());
        }
        match child.wait_with_output() {
            Ok(out) if out.status.success() => (
                true,
                "Saved to system keyring via libsecret — never written to config.toml".to_string(),
            ),
            Ok(out) => (
                false,
                format!(
                    "Keyring store failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ),
            ),
            Err(e) => (false, format!("Keyring error: {e}")),
        }
    }

    fn clear_token(&self) -> (bool, String) {
        if !which("secret-tool") {
            return (false, "secret-tool unavailable".to_string());
        }
        let queries: &[&[&str]] = &[
            &[
                "clear",
                "service",
                "entity-tracker-hud",
                "account",
                "api-token",
            ],
            &[
                "clear",
                "xdg:schema",
                "io.github.entitytracker.EntityTrackerHud",
                "service",
                "entity-tracker",
            ],
            &[
                "clear",
                "xdg:schema",
                "io.github.diononline.DbdInputOverlay",
                "service",
                "entity-tracker",
            ],
        ];
        for q in queries {
            let _ = Command::new("secret-tool").args(*q).status();
        }
        (true, "Removed API token from system keyring".to_string())
    }

    fn check_input_access(&self) -> (bool, String) {
        evdev_input::check_input_access()
    }

    fn grant_input_access(&self) -> (bool, String) {
        evdev_input::grant_input_access_udev()
    }

    fn detect_monitors(&self) -> Vec<MonitorInfo> {
        // 1. niri JSON outputs
        if env::var_os("NIRI_SOCKET").is_some() && which("niri") {
            if let Ok(res) = Command::new("niri").args(["msg", "-j", "outputs"]).output() {
                if res.status.success() {
                    if let Ok(val) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        if let Some(map) = val.as_object() {
                            let mut out = Vec::new();
                            for (name, obj) in map {
                                if let Some(logical) = obj.get("logical") {
                                    let w = logical["width"].as_i64().unwrap_or(0) as i32;
                                    let h = logical["height"].as_i64().unwrap_or(0) as i32;
                                    if w > 0 && h > 0 {
                                        out.push(MonitorInfo {
                                            name: name.clone(),
                                            x: logical["x"].as_i64().unwrap_or(0) as i32,
                                            y: logical["y"].as_i64().unwrap_or(0) as i32,
                                            width: w,
                                            height: h,
                                            is_primary: out.is_empty(),
                                        });
                                    }
                                }
                            }
                            if !out.is_empty() {
                                return out;
                            }
                        }
                    }
                }
            }
        }

        // 2. Hyprland JSON monitors (convert physical width/height -> logical via scale & transform)
        if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() && which("hyprctl") {
            if let Ok(res) = Command::new("hyprctl").args(["monitors", "-j"]).output() {
                if res.status.success() {
                    let out = parse_hyprland_monitors_json(&res.stdout);
                    if !out.is_empty() {
                        return out;
                    }
                }
            }
        }

        // 3. Sway JSON outputs (`rect` is already logical)
        if env::var_os("SWAYSOCK").is_some() && which("swaymsg") {
            if let Ok(res) = Command::new("swaymsg").args(["-t", "get_outputs"]).output() {
                if res.status.success() {
                    let out = parse_sway_outputs_json(&res.stdout);
                    if !out.is_empty() {
                        return out;
                    }
                }
            }
        }

        // 4. xrandr fallback (X11 / XWayland / Xvfb)
        if env::var_os("DISPLAY").is_some() && which("xrandr") {
            if let Ok(res) = Command::new("xrandr").arg("--query").output() {
                if res.status.success() {
                    let stdout = String::from_utf8_lossy(&res.stdout);
                    let mut out = Vec::new();
                    for line in stdout.lines() {
                        if !line.contains(" connected") {
                            continue;
                        }
                        let parts: Vec<&str> = line.split_whitespace().collect();
                        let name = parts.first().copied().unwrap_or("Display").to_string();
                        let is_primary = parts.contains(&"primary");
                        for tok in &parts[2..] {
                            if let Some((wh, xy)) = tok.split_once('+') {
                                if let Some((ws, hs)) = wh.split_once('x') {
                                    if let (Ok(w), Ok(h)) = (ws.parse::<i32>(), hs.parse::<i32>()) {
                                        let mut xy_it = xy.split('+');
                                        let x = xy_it
                                            .next()
                                            .and_then(|v| v.parse::<i32>().ok())
                                            .unwrap_or(0);
                                        let y = xy_it
                                            .next()
                                            .and_then(|v| v.parse::<i32>().ok())
                                            .unwrap_or(0);
                                        out.push(MonitorInfo {
                                            name,
                                            x,
                                            y,
                                            width: w,
                                            height: h,
                                            is_primary,
                                        });
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    if !out.is_empty() {
                        return out;
                    }
                }
            }
        }

        vec![MonitorInfo::default()]
    }

    fn active_monitor_name(&self) -> String {
        if env::var_os("NIRI_SOCKET").is_some() && which("niri") {
            if let Ok(res) = Command::new("niri").args(["msg", "-j", "focused-output"]).output() {
                if res.status.success() {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        if let Some(n) = v["name"].as_str() {
                            return n.to_string();
                        }
                    }
                }
            }
        }
        if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() && which("hyprctl") {
            if let Ok(res) = Command::new("hyprctl").args(["monitors", "-j"]).output() {
                if res.status.success() {
                    if let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(&res.stdout) {
                        for m in arr {
                            if m["focused"].as_bool().unwrap_or(false) {
                                if let Some(n) = m["name"].as_str() {
                                    return n.to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
        if env::var_os("SWAYSOCK").is_some() && which("swaymsg") {
            if let Ok(res) = Command::new("swaymsg").args(["-t", "get_outputs"]).output() {
                if res.status.success() {
                    if let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(&res.stdout) {
                        for o in arr {
                            if o["focused"].as_bool().unwrap_or(false) {
                                if let Some(n) = o["name"].as_str() {
                                    return n.to_string();
                                }
                            }
                        }
                    }
                }
            }
        }
        String::new()
    }

    fn dbd_monitor_name(&self) -> Option<String> {
        // 1. niri: locate Dead by Daylight window -> workspace_id -> output name
        if env::var_os("NIRI_SOCKET").is_some() && which("niri") {
            let win_out = Command::new("niri").args(["msg", "-j", "windows"]).output().ok()?;
            if win_out.status.success() {
                if let Ok(windows) = serde_json::from_slice::<Vec<serde_json::Value>>(&win_out.stdout) {
                    let dbd_ws_id = windows.iter().find_map(|w| {
                        let a = w["app_id"].as_str().unwrap_or("");
                        let t = w["title"].as_str().unwrap_or("");
                        if matches_dbd(a) || matches_dbd(t) {
                            w["workspace_id"].as_u64()
                        } else {
                            None
                        }
                    });
                    if let Some(ws_id) = dbd_ws_id {
                        if let Ok(ws_out) = Command::new("niri").args(["msg", "-j", "workspaces"]).output() {
                            if ws_out.status.success() {
                                if let Ok(workspaces) =
                                    serde_json::from_slice::<Vec<serde_json::Value>>(&ws_out.stdout)
                                {
                                    for ws in workspaces {
                                        if ws["id"].as_u64() == Some(ws_id) {
                                            if let Some(out) = ws["output"].as_str() {
                                                if !out.is_empty() {
                                                    return Some(out.to_string());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 2. Hyprland: locate DBD client -> monitor id -> monitor name
        if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() && which("hyprctl") {
            let cli_out = Command::new("hyprctl").args(["clients", "-j"]).output().ok()?;
            if cli_out.status.success() {
                if let Ok(clients) = serde_json::from_slice::<Vec<serde_json::Value>>(&cli_out.stdout) {
                    let mon_id = clients.iter().find_map(|c| {
                        let cls = c["class"].as_str().unwrap_or("");
                        let title = c["title"].as_str().unwrap_or("");
                        if matches_dbd(cls) || matches_dbd(title) {
                            c["monitor"].as_i64()
                        } else {
                            None
                        }
                    });
                    if let Some(mid) = mon_id {
                        if let Ok(mon_out) = Command::new("hyprctl").args(["monitors", "-j"]).output() {
                            if mon_out.status.success() {
                                if let Ok(mons) =
                                    serde_json::from_slice::<Vec<serde_json::Value>>(&mon_out.stdout)
                                {
                                    for m in mons {
                                        if m["id"].as_i64() == Some(mid) {
                                            if let Some(name) = m["name"].as_str() {
                                                if !name.is_empty() {
                                                    return Some(name.to_string());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        // 3. Sway: locate DBD node in tree -> owning output name
        if env::var_os("SWAYSOCK").is_some() && which("swaymsg") {
            if let Ok(res) = Command::new("swaymsg").args(["-t", "get_tree"]).output() {
                if res.status.success() {
                    if let Ok(tree) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        if let Some(out) = find_sway_dbd_output(&tree, None) {
                            return Some(out);
                        }
                    }
                }
            }
        }

        None
    }

    fn read_clipboard_text(&self) -> Option<String> {
        read_linux_clipboard_text()
    }

    fn write_clipboard_text(&self, text: &str) -> bool {
        write_linux_clipboard_text(text)
    }

    fn platform_diagnostics_summary(&self) -> String {
        let comp = if env::var_os("NIRI_SOCKET").is_some() {
            "niri"
        } else if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() {
            "Hyprland"
        } else if env::var_os("SWAYSOCK").is_some() {
            "Sway"
        } else if env::var_os("WAYLAND_DISPLAY").is_some() {
            "Wayland"
        } else {
            "X11"
        };
        let tess = if which("tesseract") {
            format!("ok ({})", detect_tesseract_lang())
        } else {
            "missing".to_string()
        };
        let cap = if env::var_os("WAYLAND_DISPLAY").is_some() && which("grim") {
            "grim"
        } else if env::var_os("DISPLAY").is_some() && which("import") {
            "import"
        } else {
            "missing"
        };
        let dbd_streams = if which("pactl") {
            find_dbd_sink_inputs()
        } else {
            Vec::new()
        };
        format!(
            "OS: Linux ({comp}) | Capture: {cap} | OCR: tesseract {tess}\n\
             Audio: pactl={} parec={} | DBD sink-inputs: {} {:?} | Recorder: {}",
            which("pactl"),
            which("parec"),
            dbd_streams.len(),
            dbd_streams,
            self.recorder_backend_label(),
        )
    }

    fn is_dbd_focused(&self) -> bool {
        if env::var_os("NIRI_SOCKET").is_some() && which("niri") {
            if let Ok(res) = Command::new("niri").args(["msg", "-j", "focused-window"]).output() {
                if res.status.success() {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        let a = v["app_id"].as_str().unwrap_or("");
                        let t = v["title"].as_str().unwrap_or("");
                        return matches_dbd(a) || matches_dbd(t);
                    }
                }
            }
        }
        if env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_some() && which("hyprctl") {
            if let Ok(res) = Command::new("hyprctl").args(["activewindow", "-j"]).output() {
                if res.status.success() {
                    if let Ok(v) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        let c = v["class"].as_str().unwrap_or("");
                        let ic = v["initialClass"].as_str().unwrap_or("");
                        let t = v["title"].as_str().unwrap_or("");
                        return matches_dbd(c) || matches_dbd(ic) || matches_dbd(t);
                    }
                }
            }
        }
        if env::var_os("SWAYSOCK").is_some() && which("swaymsg") {
            if let Ok(res) = Command::new("swaymsg").args(["-t", "get_tree"]).output() {
                if res.status.success() {
                    if let Ok(tree) = serde_json::from_slice::<serde_json::Value>(&res.stdout) {
                        if let Some(is_dbd) = is_sway_focused_dbd(&tree) {
                            return is_dbd;
                        }
                    }
                }
            }
        }
        true
    }

    fn capture_banner_ocr(
        &self,
        monitor: &MonitorInfo,
        exclude_screen_rects: &[(i32, i32, i32, i32)],
    ) -> OcrCaptureResult {
        let (gx, gy, rw, rh, _) =
            compute_banner_crop_rect(monitor.x, monitor.y, monitor.width, monitor.height, None);
        let exclude = compute_banner_exclude_rects(gx, gy, rw, rh, exclude_screen_rects);

        // 1. Passive screen copy of bottom-left banner region ONLY
        let png_bytes = if env::var_os("WAYLAND_DISPLAY").is_some() && which("grim") {
            Command::new("grim")
                .args(["-g", &format!("{gx},{gy} {rw}x{rh}"), "-"])
                .output()
                .ok()
                .filter(|o| o.status.success() && o.stdout.starts_with(b"\x89PNG"))
                .map(|o| o.stdout)
        } else if env::var_os("DISPLAY").is_some() && which("import") {
            let sx = if gx >= 0 { format!("+{gx}") } else { gx.to_string() };
            let sy = if gy >= 0 { format!("+{gy}") } else { gy.to_string() };
            Command::new("import")
                .args([
                    "-window",
                    "root",
                    "-crop",
                    &format!("{rw}x{rh}{sx}{sy}"),
                    "+repage",
                    "png:-",
                ])
                .output()
                .ok()
                .filter(|o| o.status.success() && o.stdout.starts_with(b"\x89PNG"))
                .map(|o| o.stdout)
        } else {
            return OcrCaptureResult {
                error: Some("Screen capture tool missing (install grim on Wayland or imagemagick on X11)".to_string()),
                ..Default::default()
            };
        };

        let Some(png_bytes) = png_bytes else {
            return OcrCaptureResult {
                error: Some("Screen capture failed (grim/import returned empty frame)".to_string()),
                ..Default::default()
            };
        };

        let avg_luma = png_average_luma(&png_bytes);
        if !which("tesseract") {
            return OcrCaptureResult {
                avg_luma,
                error: Some("tesseract not installed (auto map OCR unavailable)".to_string()),
                ..Default::default()
            };
        }

        // Run ALL 3 preprocessing passes (bright-white text mask -> contrast-inverted -> raw 2x)
        // without short-circuiting on random 3D foliage noise so match_ocr_banner checks every pass.
        let lang = detect_tesseract_lang();
        let (mask_png, contrast_png) = preprocess_banner_png_for_ocr(&png_bytes, &exclude);
        let raw_png = prepare_raw_banner_png_for_ocr(&png_bytes, &exclude);

        let mut passes = Vec::with_capacity(3);
        for (img, psm) in [
            (mask_png.as_slice(), "11"),
            (contrast_png.as_slice(), "6"),
            (raw_png.as_slice(), "11"),
        ] {
            if let Some(txt) = run_tesseract_png(img, psm, lang) {
                if !txt.is_empty() {
                    passes.push(txt);
                }
            }
        }
        OcrCaptureResult {
            passes,
            avg_luma,
            error: None,
        }
    }

    fn start_recording(
        &self,
        min_seconds: i32,
        monitor: &str,
        mic_source: &str,
    ) -> Result<String, String> {
        let mut guard = self.recorder.lock().unwrap();
        if guard.is_some() {
            return Ok("Already recording".to_string());
        }
        if !which("gpu-screen-recorder") {
            drop(guard);
            let obs = self.obs.lock().unwrap();
            obs.start()?;
            return Ok("OBS recording started".to_string());
        }
        let base_dir = default_dbd_video_dir();
        let hook_script = resolve_post_save_script();
        let gdrive_active = hook_script.is_some() || has_personal_gdrive_upload_setup();
        let out_dir = if gdrive_active {
            base_dir.join("recording")
        } else {
            base_dir.clone()
        };
        let _ = fs::create_dir_all(&out_dir);
        if gdrive_active {
            let _ = fs::create_dir_all(base_dir.join("queue"));
        }

        let stamp = chrono::Local::now().format("%Y-%m-%d_%H-%M-%S");
        let out_path = out_dir.join(format!("DBD_{stamp}.mp4"));
        let target = {
            let trimmed = monitor.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("primary") {
                "screen".to_string()
            } else {
                trimmed.to_string()
            }
        };
        let mic_arg = resolve_mic_input(mic_source);

        // Track 1 (default): DBD + Discord voice/UI + mic for playback & uploads.
        // Track 2: isolated DBD game audio for calibration & cutting.
        let mixed_track = format!(
            "app:Dead by Daylight|app:WEBRTC VoiceEngine|app:discord|{mic_arg}"
        );
        let mut cmd = Command::new("gpu-screen-recorder");
        cmd.args([
            "-w",
            &target,
            "-s",
            "1920x1080",
            "-f",
            "60",
            "-k",
            "hevc_10bit",
            "-bm",
            "qp",
            "-q",
            "ultra",
            "-c",
            "mp4",
            "-cursor",
            "yes",
            "-a",
            &mixed_track,
            "-a",
            "app:Dead by Daylight",
        ]);
        if let Some(ref script) = hook_script {
            cmd.args(["-sc", &script.to_string_lossy()]);
        }
        cmd.args(["-o", &out_path.to_string_lossy()]);
        cmd.env("DBD_MIN_DURATION_SEC", min_seconds.max(0).to_string());

        let state_dir = resolve_state_dir();
        let _ = fs::create_dir_all(&state_dir);
        let log_file = fs::File::create(state_dir.join("gsr.log")).ok();
        if let Some(f) = log_file {
            if let Ok(f2) = f.try_clone() {
                cmd.stdout(Stdio::from(f));
                cmd.stderr(Stdio::from(f2));
            } else {
                cmd.stdout(Stdio::null());
                cmd.stderr(Stdio::null());
            }
        } else {
            cmd.stdout(Stdio::null());
            cmd.stderr(Stdio::null());
        }
        cmd.stdin(Stdio::null());

        let child = cmd
            .spawn()
            .map_err(|e| format!("Failed starting gpu-screen-recorder: {e}"))?;
        *guard = Some(GsrSession {
            child,
            output_path: out_path.clone(),
            started_at: Instant::now(),
            has_script_hook: hook_script.is_some(),
            has_gdrive_queue: gdrive_active,
        });
        Ok(format!("Recording to {}", out_path.display()))
    }

    fn stop_recording(&self, min_seconds: i32) -> Result<String, String> {
        let mut guard = self.recorder.lock().unwrap();
        let Some(mut sess) = guard.take() else {
            drop(guard);
            let obs = self.obs.lock().unwrap();
            if obs.is_running() {
                let discarded = obs.stop(true, false, min_seconds.max(0) as u64);
                return Ok(if discarded {
                    "Short clip discarded".to_string()
                } else {
                    "OBS recording stopped".to_string()
                });
            }
            return Ok("Not recording".to_string());
        };
        let elapsed = sess.started_at.elapsed().as_secs_f64();
        let should_discard = min_seconds > 0 && elapsed < min_seconds as f64;
        let discard_marker = if should_discard {
            let m = sess.output_path.with_file_name(format!(
                "{}.discard",
                sess.output_path
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or("clip.mp4")
            ));
            let _ = fs::write(&m, b"1");
            Some(m)
        } else {
            None
        };

        unsafe {
            libc::kill(sess.child.id() as libc::pid_t, libc::SIGINT);
        }
        let _ = sess.child.wait();

        let queue_dir = default_dbd_video_dir().join("queue");
        if should_discard {
            let _ = fs::remove_file(&sess.output_path);
            if let Some(ref m) = discard_marker {
                let _ = fs::remove_file(m);
            }
            if let Some(fname) = sess.output_path.file_name() {
                let _ = fs::remove_file(queue_dir.join(fname));
            }
            return Ok(format!(
                "Deleted short clip ({:.0}s < {min_seconds}s)",
                elapsed
            ));
        }

        // Seamless built-in handoff for personal Google Drive upload service even when running
        // the standalone prebuilt Rust binary without a local scripts/dbd-post-save.sh checkout!
        if sess.has_gdrive_queue && !sess.has_script_hook && sess.output_path.is_file() {
            let _ = fs::create_dir_all(&queue_dir);
            if let Some(fname) = sess.output_path.file_name() {
                let target = queue_dir.join(fname);
                if fs::rename(&sess.output_path, &target).is_ok() {
                    let _ = Command::new("systemctl")
                        .args(["--user", "start", "--no-block", "dbd-drive-upload.service"])
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
        }

        Ok(format!("Saved clip ({:.0}s)", elapsed))
    }

    fn is_recording(&self) -> bool {
        let mut guard = self.recorder.lock().unwrap();
        if let Some(sess) = guard.as_mut() {
            if let Ok(Some(_)) = sess.child.try_wait() {
                *guard = None;
                return false;
            }
            return true;
        }
        drop(guard);
        self.obs.lock().unwrap().is_running()
    }

    fn recorder_backend_label(&self) -> String {
        if which("gpu-screen-recorder") {
            "gpu-screen-recorder".to_string()
        } else {
            "OBS WebSocket (127.0.0.1:4455)".to_string()
        }
    }

    fn has_external_post_save_hook(&self) -> bool {
        resolve_post_save_script().is_some() || has_personal_gdrive_upload_setup()
    }

    fn launch_updated_binary(
        &self,
        outcome: &et_core::updater::UpdateApplyOutcome,
    ) -> Result<(), String> {
        match outcome {
            et_core::updater::UpdateApplyOutcome::RestartExe(path) => {
                Command::new(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed restarting {}: {e}", path.display()))?;
                Ok(())
            }
            et_core::updater::UpdateApplyOutcome::LaunchedMsi(_) => {
                Err("MSI installer is Windows-only".to_string())
            }
        }
    }
}

fn linux_home_dir() -> Option<PathBuf> {
    env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .map(PathBuf::from)
}

fn resolve_state_dir() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_STATE_HOME") {
        let p = PathBuf::from(xdg);
        if !p.as_os_str().is_empty() {
            return p.join("entity-tracker-hud");
        }
    }
    linux_home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".local/state/entity-tracker-hud")
}

fn resolve_mic_input(preferred_source: &str) -> String {
    let clean = preferred_source.trim().trim_start_matches("device:");
    if clean.is_empty() || clean == "default_input" {
        return "default_input".to_string();
    }
    if which("pactl") {
        if let Ok(res) = Command::new("pactl")
            .args(["list", "sources", "short"])
            .output()
        {
            if res.status.success() {
                let text = String::from_utf8_lossy(&res.stdout);
                if text.contains(clean) {
                    return format!("device:{clean}");
                }
            }
        }
    }
    "default_input".to_string()
}

/// Detect whether this user has configured the personal Google Drive upload pipeline
/// (`dbd-drive-upload.service` or `upload.env`). Completely invisible to public users!
pub fn has_personal_gdrive_upload_setup() -> bool {
    let Some(home) = linux_home_dir() else {
        return false;
    };
    let markers = [
        home.join(".config/systemd/user/dbd-drive-upload.service"),
        home.join(".config/entity-tracker-hud/upload.env"),
        home.join(".config/dbd-input-overlay/upload.env"),
    ];
    markers.iter().any(|p| p.is_file())
}

/// Resolve user's optional `dbd-post-save.sh` hook without activating it for public users
/// unless explicitly configured or paired with `dbd-drive-upload.service` / `upload.env`.
pub fn resolve_post_save_script() -> Option<PathBuf> {
    if let Ok(explicit) = env::var("DBD_POST_SAVE_SCRIPT") {
        let p = PathBuf::from(explicit.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let home = linux_home_dir()?;
    let user_paths = [
        home.join(".local/bin/dbd-post-save.sh"),
        home.join(".config/entity-tracker-hud/dbd-post-save.sh"),
        home.join(".local/share/entity-tracker-hud/scripts/dbd-post-save.sh"),
        home.join(".local/share/dbd-input-overlay/scripts/dbd-post-save.sh"),
    ];
    for p in user_paths {
        if p.is_file() {
            return Some(p);
        }
    }
    if has_personal_gdrive_upload_setup() {
        if let Ok(exe) = env::current_exe() {
            let mut cur = exe.parent();
            for _ in 0..4 {
                if let Some(dir) = cur {
                    let cand = dir.join("scripts/dbd-post-save.sh");
                    if cand.is_file() {
                        return Some(cand);
                    }
                    cur = dir.parent();
                } else {
                    break;
                }
            }
        }
    }
    None
}

fn detect_tesseract_lang() -> &'static str {
    static LANG: OnceLock<String> = OnceLock::new();
    LANG.get_or_init(|| {
        let Ok(out) = Command::new("tesseract").arg("--list-langs").output() else {
            return "eng".to_string();
        };
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
        let langs: HashSet<String> = combined
            .lines()
            .skip(1)
            .map(|l| l.trim().to_lowercase())
            .filter(|l| !l.is_empty())
            .collect();
        if langs.contains("deu") && langs.contains("eng") {
            "deu+eng".to_string()
        } else if langs.contains("deu") {
            "deu".to_string()
        } else {
            "eng".to_string()
        }
    })
    .as_str()
}

fn run_tesseract_png(png_bytes: &[u8], psm: &str, lang: &str) -> Option<String> {
    let mut child = Command::new("tesseract")
        .args(["stdin", "stdout", "--psm", psm, "-l", lang])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(png_bytes);
    }
    let out = child.wait_with_output().ok()?;
    if out.status.success() {
        Some(String::from_utf8_lossy(&out.stdout).trim().to_string())
    } else {
        None
    }
}

pub(crate) fn parse_hyprland_monitors_json(bytes: &[u8]) -> Vec<MonitorInfo> {
    let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|m| {
            let phys_w = m["width"].as_f64()?;
            let phys_h = m["height"].as_f64()?;
            if phys_w <= 0.0 || phys_h <= 0.0 {
                return None;
            }
            let scale = m["scale"].as_f64().unwrap_or(1.0).max(0.25);
            let transform = m["transform"].as_i64().unwrap_or(0);
            let mut w = (phys_w / scale).round() as i32;
            let mut h = (phys_h / scale).round() as i32;
            if transform.rem_euclid(2) == 1 {
                std::mem::swap(&mut w, &mut h);
            }
            Some(MonitorInfo {
                name: m["name"].as_str().unwrap_or("Monitor").to_string(),
                x: m["x"].as_i64().unwrap_or(0) as i32,
                y: m["y"].as_i64().unwrap_or(0) as i32,
                width: w.max(1),
                height: h.max(1),
                is_primary: m["focused"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn parse_sway_outputs_json(bytes: &[u8]) -> Vec<MonitorInfo> {
    let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else {
        return Vec::new();
    };
    arr.iter()
        .filter_map(|o| {
            if !o["active"].as_bool().unwrap_or(true) {
                return None;
            }
            let rect = o.get("rect")?;
            let w = rect["width"].as_i64()? as i32;
            let h = rect["height"].as_i64()? as i32;
            if w <= 0 || h <= 0 {
                return None;
            }
            Some(MonitorInfo {
                name: o["name"].as_str().unwrap_or("Monitor").to_string(),
                x: rect["x"].as_i64().unwrap_or(0) as i32,
                y: rect["y"].as_i64().unwrap_or(0) as i32,
                width: w,
                height: h,
                is_primary: o["focused"].as_bool().unwrap_or(false),
            })
        })
        .collect()
}

fn find_sway_dbd_output(node: &serde_json::Value, cur_output: Option<&str>) -> Option<String> {
    let next_out = if node["type"].as_str() == Some("output") {
        node["name"].as_str().or(cur_output)
    } else {
        cur_output
    };
    let app_id = node["app_id"].as_str().unwrap_or("");
    let name = node["name"].as_str().unwrap_or("");
    let wclass = node
        .pointer("/window_properties/class")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if matches_dbd(app_id) || matches_dbd(name) || matches_dbd(wclass) {
        if let Some(o) = next_out {
            if !o.is_empty() && o != "__i3" {
                return Some(o.to_string());
            }
        }
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(arr) = node[key].as_array() {
            for child in arr {
                if let Some(found) = find_sway_dbd_output(child, next_out) {
                    return Some(found);
                }
            }
        }
    }
    None
}

fn is_sway_focused_dbd(node: &serde_json::Value) -> Option<bool> {
    if node["focused"].as_bool().unwrap_or(false) && node["type"].as_str() != Some("root") {
        let app_id = node["app_id"].as_str().unwrap_or("");
        let name = node["name"].as_str().unwrap_or("");
        let wclass = node
            .pointer("/window_properties/class")
            .and_then(|v| v.as_str())
            .unwrap_or("");
        return Some(matches_dbd(app_id) || matches_dbd(name) || matches_dbd(wclass));
    }
    for key in ["nodes", "floating_nodes"] {
        if let Some(arr) = node[key].as_array() {
            for child in arr {
                if let Some(found) = is_sway_focused_dbd(child) {
                    return Some(found);
                }
            }
        }
    }
    None
}

/// Passive multi-stream PipeWire per-app audio RMS monitor (`pactl -f json list sink-inputs` +
/// one `parec --monitor-stream` per DBD sink-input, taking `max(dBFS)` across all streams).
///
/// Proton/Wine Dead by Daylight opens multiple PipeWire sink-inputs where the first entries are
/// frequently permanently silent while the live audio runs on a higher-numbered stream. Monitoring
/// every matching stream simultaneously mirrors Python `AudioAutoMonitor` and fixes Auto-Record,
/// trial-spawn OCR triggers, and lobby-return map resets.
pub fn spawn_pipewire_audio_monitor(
    sys: Arc<dyn PlatformSystem>,
    tx: Sender<PlatformEvent>,
    stop: Arc<AtomicBool>,
) {
    if !which("pactl") || !which("parec") {
        return;
    }
    thread::Builder::new()
        .name("et-pipewire-audio".to_string())
        .spawn(move || {
            let mut steam = SteamOverlayTracker::new(None, true);
            let t0 = Instant::now();
            let levels: Arc<Mutex<HashMap<u32, (f64, Instant)>>> =
                Arc::new(Mutex::new(HashMap::new()));

            struct StreamWorker {
                stop_flag: Arc<AtomicBool>,
                alive: Arc<AtomicBool>,
                pid: Arc<Mutex<Option<u32>>>,
            }

            let mut workers: HashMap<u32, StreamWorker> = HashMap::new();
            let mut active_ids: Vec<u32> = Vec::new();
            let mut last_scan = Instant::now() - Duration::from_secs(10);
            let mut last_focus_check = Instant::now() - Duration::from_secs(10);
            let mut cached_focused = true;
            let mut unfocused_has_audio = false;

            let stop_worker = |w: StreamWorker| {
                w.stop_flag.store(true, Ordering::Relaxed);
                if let Some(pid) = *w.pid.lock().unwrap() {
                    unsafe {
                        libc::kill(pid as libc::pid_t, libc::SIGTERM);
                    }
                }
            };

            while !stop.load(Ordering::Relaxed) {
                let now_inst = Instant::now();
                if now_inst.duration_since(last_scan) >= Duration::from_millis(2500) {
                    last_scan = now_inst;
                    active_ids = find_dbd_sink_inputs();
                    let active_set: HashSet<u32> = active_ids.iter().copied().collect();

                    // Stop removed or exited stream workers
                    let stale: Vec<u32> = workers
                        .iter()
                        .filter(|(id, w)| !active_set.contains(id) || !w.alive.load(Ordering::Relaxed))
                        .map(|(&id, _)| id)
                        .collect();
                    for id in stale {
                        if let Some(w) = workers.remove(&id) {
                            stop_worker(w);
                        }
                        levels.lock().unwrap().remove(&id);
                    }

                    // Spawn a lightweight reader thread for every new DBD sink-input
                    for &id in &active_ids {
                        if workers.contains_key(&id) {
                            continue;
                        }
                        let w_stop = Arc::new(AtomicBool::new(false));
                        let w_alive = Arc::new(AtomicBool::new(true));
                        let w_pid: Arc<Mutex<Option<u32>>> = Arc::new(Mutex::new(None));

                        let t_stop = Arc::clone(&stop);
                        let t_wstop = Arc::clone(&w_stop);
                        let t_alive = Arc::clone(&w_alive);
                        let t_pid = Arc::clone(&w_pid);
                        let t_levels = Arc::clone(&levels);

                        let _ = thread::Builder::new()
                            .name(format!("et-parec-{id}"))
                            .spawn(move || {
                                if let Ok(mut child) = Command::new("parec")
                                    .args([
                                        "--monitor-stream",
                                        &id.to_string(),
                                        "--format=s16le",
                                        "--rate=16000",
                                        "--channels=1",
                                        "--latency-msec=40",
                                    ])
                                    .stdout(Stdio::piped())
                                    .stderr(Stdio::null())
                                    .spawn()
                                {
                                    *t_pid.lock().unwrap() = Some(child.id());
                                    if let Some(mut stdout) = child.stdout.take() {
                                        let mut buf = vec![0u8; 3200]; // 100 ms @ 16 kHz mono s16le
                                        while !t_stop.load(Ordering::Relaxed)
                                            && !t_wstop.load(Ordering::Relaxed)
                                        {
                                            match stdout.read_exact(&mut buf) {
                                                Ok(()) => {
                                                    let db = rms_dbfs_s16le(&buf);
                                                    t_levels
                                                        .lock()
                                                        .unwrap()
                                                        .insert(id, (db, Instant::now()));
                                                }
                                                Err(_) => break,
                                            }
                                        }
                                    }
                                    let _ = child.kill();
                                    let _ = child.wait();
                                }
                                *t_pid.lock().unwrap() = None;
                                t_alive.store(false, Ordering::Relaxed);
                            });

                        workers.insert(
                            id,
                            StreamWorker {
                                stop_flag: w_stop,
                                alive: w_alive,
                                pid: w_pid,
                            },
                        );
                    }
                }

                if active_ids.is_empty() {
                    unfocused_has_audio = false;
                    let _ = tx.send(PlatformEvent::AudioSample {
                        dbd_running: false,
                        level_db: -120.0,
                        steam_overlay_open: false,
                    });
                    thread::sleep(Duration::from_millis(500));
                    continue;
                }

                let max_db = {
                    let guard = levels.lock().unwrap();
                    let cutoff = Duration::from_millis(1500);
                    let mut best = -120.0_f64;
                    for &id in &active_ids {
                        if let Some(&(db, ts)) = guard.get(&id) {
                            if ts.elapsed() <= cutoff && db > best {
                                best = db;
                            }
                        }
                    }
                    best
                };

                let now_s = t0.elapsed().as_secs_f64();
                // Check compositor window focus when silent (for Mute-Focus immunity) or periodically
                // during active audio so we auto-learn whether DBD plays audio while unfocused.
                let need_focus = max_db < -62.0
                    || now_inst.duration_since(last_focus_check) >= Duration::from_secs(2);
                if need_focus {
                    cached_focused = sys.is_dbd_focused();
                    last_focus_check = now_inst;
                }

                if max_db > -55.0 {
                    steam.notify_active_audio(now_s);
                    if !cached_focused {
                        unfocused_has_audio = true;
                    }
                }
                let ignore_silence =
                    steam.is_active(now_s) || (!unfocused_has_audio && !cached_focused);

                let _ = tx.send(PlatformEvent::AudioSample {
                    dbd_running: true,
                    level_db: max_db,
                    steam_overlay_open: ignore_silence,
                });
                thread::sleep(Duration::from_millis(250));
            }

            for (_, w) in workers {
                stop_worker(w);
            }
        })
        .ok();
}

pub fn read_linux_clipboard_text() -> Option<String> {
    // 1. Wayland clipboard (`wl-paste`)
    if env::var_os("WAYLAND_DISPLAY").is_some() && which("wl-paste") {
        for args in [
            &["--no-newline"][..],
            &["--no-newline", "--type", "text/plain"][..],
            &["--no-newline", "--primary"][..],
        ] {
            if let Ok(out) = Command::new("wl-paste").args(args).output() {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    // 2. X11 / XWayland clipboard (`xclip` / `xsel`)
    if env::var_os("DISPLAY").is_some() {
        if which("xclip") {
            if let Ok(out) = Command::new("xclip")
                .args(["-o", "-selection", "clipboard"])
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
        if which("xsel") {
            if let Ok(out) = Command::new("xsel")
                .args(["--clipboard", "--output"])
                .output()
            {
                if out.status.success() {
                    let s = String::from_utf8_lossy(&out.stdout).to_string();
                    if !s.is_empty() {
                        return Some(s);
                    }
                }
            }
        }
    }
    None
}

pub fn write_linux_clipboard_text(text: &str) -> bool {
    let try_pipe = |prog: &str, args: &[&str]| -> bool {
        let Ok(mut child) = Command::new(prog)
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            return false;
        };
        if let Some(mut stdin) = child.stdin.take() {
            if stdin.write_all(text.as_bytes()).is_err() {
                return false;
            }
        }
        child.wait().map(|s| s.success()).unwrap_or(false)
    };
    if env::var_os("WAYLAND_DISPLAY").is_some() && which("wl-copy") {
        if try_pipe("wl-copy", &[]) {
            return true;
        }
    }
    if env::var_os("DISPLAY").is_some() {
        if which("xclip") && try_pipe("xclip", &["-in", "-selection", "clipboard"]) {
            return true;
        }
        if which("xsel") && try_pipe("xsel", &["--clipboard", "--input"]) {
            return true;
        }
    }
    false
}

/// Background monitor / Dead by Daylight window output watcher (polls every 1.5 s without stalling UI).
pub fn spawn_monitor_watcher(
    sys: Arc<dyn PlatformSystem>,
    tx: Sender<PlatformEvent>,
    stop: Arc<AtomicBool>,
) {
    let _ = thread::Builder::new()
        .name("et-monitor-watch".to_string())
        .spawn(move || {
            let mut last_state: Option<(Vec<MonitorInfo>, Option<String>, String)> = None;
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1500));
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let monitors = sys.detect_monitors();
                let dbd_monitor = sys.dbd_monitor_name();
                let active_monitor = sys.active_monitor_name();
                let cur = (monitors.clone(), dbd_monitor.clone(), active_monitor.clone());
                if last_state.as_ref() != Some(&cur) {
                    last_state = Some(cur);
                    let _ = tx.send(PlatformEvent::MonitorUpdate {
                        monitors,
                        dbd_monitor,
                        active_monitor,
                    });
                }
            }
        });
}

pub(crate) fn parse_pactl_dbd_sink_inputs_json(bytes: &[u8]) -> Vec<u32> {
    let Ok(arr) = serde_json::from_slice::<Vec<serde_json::Value>>(bytes) else {
        return Vec::new();
    };
    let mut ids = Vec::new();
    for item in arr {
        let Some(idx) = item["index"].as_u64() else {
            continue;
        };
        let props = &item["properties"];
        let candidates = [
            props["application.name"].as_str().unwrap_or(""),
            props["application.process.binary"].as_str().unwrap_or(""),
            props["node.name"].as_str().unwrap_or(""),
            props["media.name"].as_str().unwrap_or(""),
        ];
        if candidates.iter().any(|s| matches_dbd(s)) {
            ids.push(idx as u32);
        }
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn parse_pactl_dbd_sink_inputs_text(text: &str) -> Vec<u32> {
    let mut ids = Vec::new();
    let mut current_id: Option<u32> = None;
    let mut matched = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Sink Input #") {
            current_id = rest.trim().parse::<u32>().ok();
            matched = false;
        } else if let Some(id) = current_id {
            if !matched && matches_dbd(trimmed) {
                ids.push(id);
                matched = true;
            }
        }
    }
    ids.sort_unstable();
    ids.dedup();
    ids
}

pub fn find_dbd_sink_inputs() -> Vec<u32> {
    if let Ok(res) = Command::new("pactl")
        .args(["-f", "json", "list", "sink-inputs"])
        .output()
    {
        if res.status.success() {
            return parse_pactl_dbd_sink_inputs_json(&res.stdout);
        }
    }
    let Ok(res) = Command::new("pactl").args(["list", "sink-inputs"]).output() else {
        return Vec::new();
    };
    if !res.status.success() {
        return Vec::new();
    }
    parse_pactl_dbd_sink_inputs_text(&String::from_utf8_lossy(&res.stdout))
}

pub fn install_desktop_entry() -> Result<PathBuf, String> {
    let exe = env::current_exe().map_err(|e| format!("Failed resolving exe: {e}"))?;
    let home = env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("Cannot locate HOME")?;
    let apps_dir = home.join(".local/share/applications");
    let icon_dir = home.join(".local/share/icons/hicolor/scalable/apps");
    fs::create_dir_all(&apps_dir).map_err(|e| format!("mkdir failed: {e}"))?;
    let _ = fs::create_dir_all(&icon_dir);

    let icon_path = icon_dir.join("entity-tracker-hud.svg");
    let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64">
  <rect width="64" height="64" fill="#09090b"/>
  <rect x="2" y="2" width="60" height="60" fill="none" stroke="#26262c" stroke-width="2"/>
  <path d="M10 32 C18 18 46 18 54 32 C46 46 18 46 10 32 Z" fill="#111114" stroke="#f7f7f9" stroke-width="3"/>
  <circle cx="32" cy="32" r="9" fill="#ff334b"/>
  <ellipse cx="32" cy="32" rx="2.6" ry="7.2" fill="#0b0b0d"/>
</svg>
"##;
    let _ = fs::write(&icon_path, svg);

    let desktop_path = apps_dir.join("entity-tracker-hud.desktop");
    let body = format!(
        "[Desktop Entry]\n\
Type=Application\n\
Version=1.0\n\
Name=Entity Tracker HUD\n\
GenericName=Dead by Daylight HUD\n\
Comment=Passive Dead by Daylight HUD — Input, Moonwalk Coach, Callout Maps, Chase & Form\n\
Exec=\"{}\"\n\
Icon=entity-tracker-hud\n\
Terminal=false\n\
Categories=Game;Utility;\n\
Keywords=dbd;dead by daylight;entity tracker;hud;overlay;moonwalk;callouts;\n\
StartupWMClass=entity-tracker-hud\n",
        exe.display()
    );
    fs::write(&desktop_path, body).map_err(|e| format!("Write desktop file failed: {e}"))?;

    // Best-effort refresh of XDG / KDE / GTK icon & menu caches
    let _ = Command::new("update-desktop-database")
        .arg(&apps_dir)
        .status();
    let _ = Command::new("gtk-update-icon-cache")
        .args(["-f", "-t"])
        .arg(home.join(".local/share/icons/hicolor"))
        .status();
    let _ = Command::new("kbuildsycoca6").status();

    Ok(desktop_path)
}

pub fn run_doctor() {
    println!("=== Entity Tracker HUD v{} (Native Rust · Linux) ===", et_core::VERSION);
    println!("WAYLAND_DISPLAY : {}", env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "(unset)".into()));
    println!("DISPLAY         : {}", env::var("DISPLAY").unwrap_or_else(|_| "(unset)".into()));
    let (ok, msg) = evdev_input::check_input_access();
    println!("Passive evdev   : {} ({msg})", if ok { "OK" } else { "ACTION NEEDED" });
    println!("secret-tool     : {}", if which("secret-tool") { "OK" } else { "missing (use ENTITY_TRACKER_TOKEN)" });
    println!("grim            : {}", if which("grim") { "OK" } else { "missing" });
    println!(
        "tesseract       : {}",
        if which("tesseract") {
            format!("OK (langs: {})", detect_tesseract_lang())
        } else {
            "missing (auto map OCR disabled)".to_string()
        }
    );
    println!(
        "pactl / parec   : {} / {}",
        if which("pactl") { "OK" } else { "missing" },
        if which("parec") { "OK" } else { "missing" }
    );
    if which("pactl") {
        let dbd_streams = find_dbd_sink_inputs();
        println!(
            "DBD audio streams: {}",
            if dbd_streams.is_empty() {
                "none detected (Dead by Daylight not running)".to_string()
            } else {
                format!("{} stream(s) {:?}", dbd_streams.len(), dbd_streams)
            }
        );
    }
    println!(
        "Recorder backend: {}",
        if which("gpu-screen-recorder") {
            "gpu-screen-recorder"
        } else {
            "OBS WebSocket fallback (ws://127.0.0.1:4455)"
        }
    );
    if let Some(script) = resolve_post_save_script() {
        println!("Post-save hook  : ACTIVE ({})", script.display());
    } else if has_personal_gdrive_upload_setup() {
        println!("Post-save hook  : ACTIVE (built-in queue -> dbd-drive-upload.service)");
    } else {
        println!("Post-save hook  : local save only (~/Videos/DBD)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hyprland_monitors_json_applies_fractional_scale_and_portrait_transform() {
        let sample = br#"[
            {"name":"DP-1","x":0,"y":0,"width":2560,"height":1440,"scale":1.25,"transform":0,"focused":true},
            {"name":"DP-2","x":2048,"y":0,"width":2560,"height":1440,"scale":1.0,"transform":1,"focused":false},
            {"name":"HDMI-A-1","x":3488,"y":0,"width":3840,"height":2160,"scale":1.5,"transform":0,"focused":false}
        ]"#;
        let mons = parse_hyprland_monitors_json(sample);
        assert_eq!(mons.len(), 3);
        assert_eq!((mons[0].name.as_str(), mons[0].width, mons[0].height), ("DP-1", 2048, 1152));
        assert_eq!((mons[1].name.as_str(), mons[1].width, mons[1].height), ("DP-2", 1440, 2560));
        assert_eq!((mons[2].name.as_str(), mons[2].width, mons[2].height), ("HDMI-A-1", 2560, 1440));
    }

    #[test]
    fn pactl_json_finds_all_dbd_sink_inputs_not_just_first() {
        let sample = br#"[
            {"index": 4318, "properties": {"application.name": "Dead by Daylight", "application.process.binary": "wine64-preloader"}},
            {"index": 4320, "properties": {"application.name": "Discord", "node.name": "WEBRTC VoiceEngine"}},
            {"index": 4357, "properties": {"application.name": "Dead by Daylight", "node.name": "DeadByDaylight-Win64-Shipping.exe"}},
            {"index": 4381, "properties": {"application.name": "Dead by Daylight", "media.name": "AudioStream"}}
        ]"#;
        assert_eq!(parse_pactl_dbd_sink_inputs_json(sample), vec![4318, 4357, 4381]);
    }

    #[test]
    fn which_resolves_executables_without_shell_injection() {
        assert!(which("sh"));
        assert!(!which("sh;echo_injected"));
        assert!(!which("__nonexistent_et_hud_bin__"));
        assert!(!which(""));
    }
}
