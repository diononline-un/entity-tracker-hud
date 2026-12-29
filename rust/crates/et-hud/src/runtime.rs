//! Unified OS-agnostic HUD live orchestrator driving all 6 overlays, Settings UI, hotkeys,
//! passive audio auto-recording, and passive spawn-banner OCR across Linux and Windows.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use chrono::Utc;
use et_core::bookmarks::{
    append_global_bookmark_log, build_tagged_clip_path, find_latest_recording, write_sidecar_json,
    ClipMetadataSidecar, HighlightBookmark,
};
use et_core::chase::ChaseState;
use et_core::config::{
    load_config, resolve_default_config_path, save_config, Config, MAP_DISPLAY_MODES,
};
use et_core::demo::DemoSource;
use et_core::history::{
    demo_cells, demo_home_stats, demo_platform_insights, HistoryPoller, HistorySnapshot,
    HomeStatsSnapshot, PlatformInsights,
};
use et_core::layout::{
    build_chase_layout, build_gamepad_layout, build_history_layout, build_kbm_layout,
    build_map_layout, build_moonwalk_layout, build_record_layout, build_stats_layout_custom,
    InputLayout,
};
use et_core::map_callout::{
    load_catalog_with_cache, match_ocr_banner, sync_remote_catalog, MapCalloutState, MapCatalog,
    DEFAULT_CATALOG_URL,
};
use et_core::moonwalk::MoonwalkCoach;
use et_core::recorder::{
    count_queued_uploads, default_dbd_video_dir, format_clock, AutoRecordEngine, RecordState,
    MIN_MENU_AUDIO_SEC,
};
use et_core::state::OverlayState;
use et_core::updater::{check_for_update, download_and_apply_update, UpdateApplyOutcome, UpdateInfo};
use et_core::VERSION;
use et_render::canvas::{pixmap_to_bgra_premul, TextEngine};
use et_render::chase_record::{render_chase_overlay, render_record_overlay};
use et_render::history::{render_history_overlay, render_stats_overlay_with_matchups};
use et_render::input::{render_input_overlay, InputAnimator};
use et_render::map_callout::render_map_callout_overlay_with_stats;
use et_render::moonwalk::render_moonwalk_overlay;
use et_render::new_pixmap;
use et_render::settings_canvas::{
    estimate_overlay_dims, item_origin, WINDOW_HEIGHT, WINDOW_WIDTH,
};
use et_settings::events::{SettingsAction, UiEvent};
use et_settings::SettingsUi;
use tiny_skia::Pixmap;

use crate::cli::CliArgs;
use crate::platform::{
    MonitorInfo, OcrCaptureResult, OverlayFrame, OverlayKind, PlatformEvent, PlatformSystem,
};

pub struct HudRuntime {
    pub config: Config,
    pub config_path: PathBuf,
    pub demo_mode: bool,
    pub settings_visible: bool,
    pub settings_focused: bool,
    /// True on Wayland `Layer::Overlay` where Settings always renders above fullscreen apps.
    pub settings_always_on_top: bool,
    pub force_reopen_settings: bool,
    pub quit_requested: bool,
    pub start_window_drag_requested: bool,
    pub quit_after: Option<f64>,

    start_instant: Instant,
    last_tick_sec: f64,
    last_audio_sec: f64,
    last_record_redraw: f64,
    last_record_active: bool,
    last_chase_redraw: f64,
    state: OverlayState,
    animator: InputAnimator,
    chase: ChaseState,
    moonwalk: MoonwalkCoach,
    last_stick_l: (f64, f64),
    record_engine: AutoRecordEngine,
    record_state: RecordState,
    catalog: MapCatalog,
    map_state: MapCalloutState,
    demo: Option<DemoSource>,
    poller: Option<HistoryPoller>,
    history_snap: HistorySnapshot,
    stats_snap: HomeStatsSnapshot,
    insights_snap: PlatformInsights,
    text: TextEngine,
    pub settings_ui: SettingsUi,
    settings_pixmap: Pixmap,
    settings_dirty: bool,
    dirty_overlays: HashSet<OverlayKind>,
    last_dims: HashMap<&'static str, (i32, i32)>,
    last_upload_scan: f64,
    ocr_probe_deadlines: Vec<f64>,
    ocr_in_flight: bool,
    /// Forgiving Map-OCR silence tracker (independent from strict Auto-Record so Alt-Tab during
    /// loadscreens or fast NVMe loadscreens < 6s still trigger trial-spawn OCR cleanly).
    ocr_seen_audio_sec: f64,
    ocr_silence_sec: f64,
    ocr_last_trigger_at: f64,
    ocr_matched_in_trial: bool,
    ocr_post_match_audio_sec: f64,
    ocr_post_match_silence_sec: f64,
    last_audio_db: f64,
    last_audio_dbd_running: bool,
    last_audio_ignored: bool,
    diag_log: VecDeque<String>,
    diag_flash_until: f64,

    monitors: Vec<MonitorInfo>,
    /// Authoritative compositor-native logical monitor geometry (Wayland `xdg-output`).
    compositor_monitors: Option<Vec<MonitorInfo>>,
    active_monitor: MonitorInfo,
    last_dbd_monitor: Option<String>,
    last_active_output: String,
    system: Arc<dyn PlatformSystem>,
    event_tx: Sender<PlatformEvent>,

    settings_hk_sources: HashSet<String>,
    quit_hk_sources: HashSet<String>,
    record_hk_sources: HashSet<String>,
    bookmark_hk_sources: HashSet<String>,
    map_mode_hk_sources: HashSet<String>,
    callout_hk_sources: HashMap<String, HashSet<String>>,
    update_info: Option<UpdateInfo>,
    update_checked: bool,
    pending_restart: Option<UpdateApplyOutcome>,

    active_clip_bookmarks: Vec<HighlightBookmark>,
    clip_started_utc: Option<String>,
    clip_started_at: Option<f64>,
    clip_map_name: Option<String>,
    pending_clip_tag: Option<(PathBuf, ClipMetadataSidecar, f64)>,
    last_seen_match_id: Option<String>,
}

impl HudRuntime {
    pub fn new(
        args: &CliArgs,
        system: Arc<dyn PlatformSystem>,
        event_tx: Sender<PlatformEvent>,
    ) -> Self {
        let config_path = args
            .config_path
            .clone()
            .unwrap_or_else(|| resolve_default_config_path(cfg!(windows), None, None));
        let mut config = load_config(&config_path).unwrap_or_default();
        if let Some(ref mode) = args.input_mode {
            config.input_mode = mode.clone();
        }
        if args.show_map {
            config.show_map = true;
        }
        if args.show_chase {
            config.show_chase = true;
        }
        if args.show_history {
            config.show_history = true;
        }
        if args.show_stats {
            config.show_stats = true;
        }
        if args.show_recording {
            config.show_recording = true;
        }
        if args.show_moonwalk {
            config.show_moonwalk = true;
        }

        let catalog_cache_path = config_path
            .parent()
            .unwrap_or_else(|| std::path::Path::new("."))
            .join("maps_callouts_cache.json");
        let catalog = load_catalog_with_cache(&catalog_cache_path);
        let mut map_state = MapCalloutState::new(catalog.clone(), config.map_custom_variants);
        if args.demo && config.show_map {
            map_state.seed_demo();
        }

        let monitors = {
            let m = system.detect_monitors();
            if m.is_empty() {
                vec![MonitorInfo::default()]
            } else {
                m
            }
        };
        let active_name = system.active_monitor_name();
        let dbd_mon = system.dbd_monitor_name();
        let active_monitor = pick_monitor(&monitors, &config.output, dbd_mon.as_deref(), &active_name);

        let monitor_names: Vec<String> = monitors.iter().map(|m| m.name.clone()).collect();
        let mut settings_ui = SettingsUi::new(&config, monitor_names, system.is_linux());
        settings_ui.record_status_note = format!(
            "Backend: {} · Waiting for Dead by Daylight audio",
            system.recorder_backend_label()
        );
        settings_ui.set_active_monitor_info(
            active_monitor.name.clone(),
            active_monitor.width,
            active_monitor.height,
        );

        let (token, keyring_avail) = system.read_token();
        settings_ui.keyring_available = keyring_avail;
        let has_token = !token.is_empty();
        settings_ui.has_saved_token = has_token;

        let (has_input, input_msg) = system.check_input_access();
        settings_ui.input_access.has_access = has_input;
        if !has_input && !input_msg.is_empty() {
            settings_ui.input_access.message = input_msg;
        }

        let (history_snap, stats_snap, insights_snap, poller) = if args.demo {
            let h = HistorySnapshot {
                cells: demo_cells(config.history_limit as usize, &config.history_role),
                status: "Demo mode".to_string(),
                has_token: true,
            };
            let s = demo_home_stats(&config.stats_period);
            let ins = demo_platform_insights();
            settings_ui.set_history_status("Demo mode".to_string(), true);
            (h, s, ins, None)
        } else {
            let p = HistoryPoller::new(
                &token,
                config.history_limit as usize,
                &config.history_api_url,
                &config.history_role,
                &config.stats_period,
                config.show_stats,
                false,
                None,
            );
            p.start();
            let h = p.snapshot();
            let s = p.stats_snapshot();
            let ins = p.insights_snapshot();
            settings_ui.set_history_status(h.status.clone(), has_token);
            (h, s, ins, Some(p))
        };

        let mut chase = ChaseState::new();
        if args.demo {
            chase.seed_demo(0.0);
        }

        let is_ctrl = matches!(config.input_mode.as_str(), "xbox" | "playstation");
        let mut moonwalk = MoonwalkCoach::new(
            config.moonwalk_target_ms,
            config.moonwalk_auto_hide,
            config.moonwalk_only_with_s,
            is_ctrl,
        );
        moonwalk.configure(
            config.moonwalk_target_ms,
            config.moonwalk_auto_hide,
            config.moonwalk_only_with_s,
            is_ctrl,
            &config.key_bindings,
        );
        if args.demo && config.show_moonwalk {
            moonwalk.seed_demo(is_ctrl);
        }

        let record_engine = AutoRecordEngine::new();
        let mut record_state = RecordState::new(0.0);
        if args.demo && config.show_recording {
            record_state.seed_demo(0.0);
        }

        let demo = if args.demo {
            Some(DemoSource::new())
        } else {
            None
        };

        let mut dirty_overlays = HashSet::new();
        for &k in OverlayKind::ALL {
            dirty_overlays.insert(k);
        }

        let last_dims = estimate_overlay_dims(&config);
        settings_ui.set_overlay_dims(last_dims.clone());

        let last_seen_match_id = insights_snap
            .latest_match
            .as_ref()
            .map(|m| m.match_id.clone());

        Self {
            config,
            config_path,
            demo_mode: args.demo,
            settings_visible: !args.no_settings,
            settings_focused: false,
            settings_always_on_top: false,
            force_reopen_settings: false,
            quit_requested: false,
            start_window_drag_requested: false,
            quit_after: args.quit_after,
            start_instant: Instant::now(),
            last_tick_sec: 0.0,
            last_audio_sec: 0.0,
            last_record_redraw: -10.0,
            last_record_active: false,
            last_chase_redraw: -10.0,
            state: OverlayState::default(),
            animator: InputAnimator::new(),
            chase,
            moonwalk,
            last_stick_l: (0.0, 0.0),
            record_engine,
            record_state,
            catalog,
            map_state,
            demo,
            poller,
            history_snap,
            stats_snap,
            insights_snap,
            text: TextEngine::new(),
            settings_ui,
            settings_pixmap: Pixmap::new(WINDOW_WIDTH, WINDOW_HEIGHT).expect("settings pixmap"),
            settings_dirty: true,
            dirty_overlays,
            last_dims,
            last_upload_scan: -10.0,
            ocr_probe_deadlines: Vec::new(),
            ocr_in_flight: false,
            ocr_seen_audio_sec: 0.0,
            ocr_silence_sec: 0.0,
            ocr_last_trigger_at: -20.0,
            ocr_matched_in_trial: false,
            ocr_post_match_audio_sec: 0.0,
            ocr_post_match_silence_sec: 0.0,
            last_audio_db: -120.0,
            last_audio_dbd_running: false,
            last_audio_ignored: false,
            diag_log: VecDeque::with_capacity(20),
            diag_flash_until: 0.0,
            monitors,
            compositor_monitors: None,
            active_monitor,
            last_dbd_monitor: dbd_mon,
            last_active_output: active_name,
            system,
            event_tx,
            settings_hk_sources: HashSet::new(),
            quit_hk_sources: HashSet::new(),
            record_hk_sources: HashSet::new(),
            bookmark_hk_sources: HashSet::new(),
            map_mode_hk_sources: HashSet::new(),
            callout_hk_sources: HashMap::new(),
            update_info: None,
            update_checked: false,
            pending_restart: None,
            active_clip_bookmarks: Vec::new(),
            clip_started_utc: None,
            clip_started_at: None,
            clip_map_name: None,
            pending_clip_tag: None,
            last_seen_match_id,
        }
    }

    pub fn take_pending_restart(&mut self) -> Option<UpdateApplyOutcome> {
        self.pending_restart.take()
    }

    pub fn elapsed_sec(&self) -> f64 {
        self.start_instant.elapsed().as_secs_f64()
    }

    pub fn active_monitor(&self) -> &MonitorInfo {
        &self.active_monitor
    }

    fn save_config_now(&self) {
        if !self.demo_mode {
            let _ = save_config(&self.config_path, &self.config);
        }
    }

    pub fn mark_all_dirty(&mut self) {
        for &k in OverlayKind::ALL {
            self.dirty_overlays.insert(k);
        }
        self.settings_dirty = true;
    }

    pub fn mark_settings_dirty(&mut self) {
        self.settings_dirty = true;
    }

    fn push_diag(&mut self, now: f64, msg: impl Into<String>) {
        if self.diag_log.len() >= 18 {
            self.diag_log.pop_front();
        }
        self.diag_log.push_back(format!("[{now:6.1}s] {}", msg.into()));
    }

    fn schedule_spawn_ocr_probes(&mut self, now: f64, reason: &str) {
        if !self.config.show_map || !self.config.map_auto_detect {
            return;
        }
        if now - self.ocr_last_trigger_at < 7.0 {
            return;
        }
        self.ocr_last_trigger_at = now;
        self.ocr_probe_deadlines = vec![
            now + 0.9,
            now + 2.0,
            now + 3.3,
            now + 4.8,
            now + 6.2,
        ];
        self.settings_ui.map_status_note =
            "Trial detected — scanning bottom-left map banner…".to_string();
        self.settings_dirty = true;
        self.push_diag(now, format!("OCR burst scheduled ({reason})"));
    }

    fn build_diagnostics_report(&self) -> String {
        let mut lines = Vec::new();
        lines.push(format!("=== Entity Tracker HUD v{VERSION} Diagnostics ==="));
        let plat = self.system.platform_diagnostics_summary();
        if !plat.is_empty() {
            lines.push(plat);
        }
        let mon_list: Vec<String> = self
            .monitors
            .iter()
            .map(|m| {
                format!(
                    "{}({}x{}@{},{}){}",
                    m.name,
                    m.width,
                    m.height,
                    m.x,
                    m.y,
                    if m.is_primary { "*" } else { "" }
                )
            })
            .collect();
        lines.push(format!(
            "Monitors: [{}] | Active: {} ({}x{}) | DBD window: {} | Config output: '{}'",
            mon_list.join(", "),
            self.active_monitor.name,
            self.active_monitor.width,
            self.active_monitor.height,
            self.last_dbd_monitor.as_deref().unwrap_or("none"),
            self.config.output
        ));
        lines.push(format!(
            "Overlays: input={} map={} (auto={}, mode={}) moon={} hist={} stats={} chase={} rec={} (auto_rec={})",
            self.config.show_input,
            self.config.show_map,
            self.config.map_auto_detect,
            self.config.map_display_mode,
            self.config.show_moonwalk,
            self.config.show_history,
            self.config.show_stats,
            self.config.show_chase,
            self.config.show_recording,
            self.config.record_auto_audio
        ));
        lines.push(format!(
            "Audio live: dbd_running={} level={:.1}dB ignore_silence={} | seen={:.1}s silence={:.1}s in_trial={} passed_load={}",
            self.last_audio_dbd_running,
            self.last_audio_db,
            self.last_audio_ignored,
            self.ocr_seen_audio_sec,
            self.ocr_silence_sec,
            self.record_engine.in_trial,
            self.record_engine.passed_loadscreen
        ));
        lines.push(format!(
            "Status notes: map='{}' | rec='{}'",
            self.settings_ui.map_status_note, self.settings_ui.record_status_note
        ));
        lines.push("--- Recent Audio/OCR Events ---".to_string());
        if self.diag_log.is_empty() {
            lines.push("(none yet — launch Dead by Daylight or click Scan OCR)".to_string());
        } else {
            for entry in &self.diag_log {
                lines.push(entry.clone());
            }
        }
        lines.join("\n")
    }

    /// Apply authoritative logical monitor geometry reported by the Wayland compositor (`xdg-output`),
    /// preventing fractional-scale or portrait-rotation drift across Hyprland, niri, Sway, and KDE.
    pub fn apply_compositor_monitors(&mut self, monitors: Vec<MonitorInfo>) {
        if monitors.is_empty() {
            return;
        }
        let names: Vec<String> = monitors.iter().map(|m| m.name.clone()).collect();
        if self.settings_ui.monitor_names != names {
            self.settings_ui.monitor_names = names;
            self.settings_dirty = true;
        }
        self.compositor_monitors = Some(monitors.clone());
        self.monitors = monitors;
        self.refresh_active_monitor();
    }

    fn refresh_active_monitor(&mut self) {
        let next = pick_monitor(
            &self.monitors,
            &self.config.output,
            self.last_dbd_monitor.as_deref(),
            &self.last_active_output,
        );
        if next != self.active_monitor {
            self.active_monitor = next;
            self.settings_ui.set_active_monitor_info(
                self.active_monitor.name.clone(),
                self.active_monitor.width,
                self.active_monitor.height,
            );
            self.mark_all_dirty();
        }
    }

    fn show_and_focus_settings(&mut self) {
        let already_visible = self.settings_visible;
        self.settings_visible = true;
        self.settings_dirty = true;
        if already_visible && !self.settings_focused {
            self.force_reopen_settings = true;
        }
        if !self.update_checked && !self.demo_mode {
            self.update_checked = true;
            self.start_update_check(false);
        }
    }

    fn current_input_layout(&self) -> InputLayout {
        let eff_scale = self.config.effective_scale(self.config.scale);
        match self.config.input_mode.as_str() {
            "xbox" => InputLayout::Gamepad(build_gamepad_layout("xbox", eff_scale)),
            "playstation" => InputLayout::Gamepad(build_gamepad_layout("playstation", eff_scale)),
            _ => InputLayout::Kbm(build_kbm_layout(
                eff_scale,
                self.config.show_numbers,
                self.config.show_mouse,
                self.config.show_mouse_buttons,
                self.config.show_m4,
                self.config.show_m5,
                self.config.show_scroll,
                self.config.show_extra_keys,
            )),
        }
    }

    pub fn handle_event(&mut self, event: PlatformEvent) {
        let now = self.elapsed_sec();
        match event {
            PlatformEvent::Quit => {
                if self.system.is_recording() {
                    let _ = self.system.stop_recording(self.config.record_min_seconds);
                }
                self.quit_requested = true;
            }
            PlatformEvent::ShowSettings => {
                self.show_and_focus_settings();
            }
            PlatformEvent::TrayActivate | PlatformEvent::ToggleSettings => {
                if self.settings_visible && (self.settings_always_on_top || self.settings_focused) {
                    self.settings_visible = false;
                    self.settings_dirty = true;
                } else {
                    self.show_and_focus_settings();
                }
            }
            PlatformEvent::MonitorUpdate {
                monitors,
                dbd_monitor,
                active_monitor,
            } => {
                if self.compositor_monitors.is_none() && !monitors.is_empty() {
                    let names: Vec<String> = monitors.iter().map(|m| m.name.clone()).collect();
                    if self.settings_ui.monitor_names != names {
                        self.settings_ui.monitor_names = names;
                        self.settings_dirty = true;
                    }
                    self.monitors = monitors;
                }
                self.last_dbd_monitor = dbd_monitor;
                if !active_monitor.is_empty() {
                    self.last_active_output = active_monitor;
                }
                self.refresh_active_monitor();
            }
            PlatformEvent::TrayToggleOverlay(kind) => {
                let field = match kind {
                    OverlayKind::Input => {
                        self.config.show_input = !self.config.show_input;
                        "show_input"
                    }
                    OverlayKind::History => {
                        self.config.show_history = !self.config.show_history;
                        "show_history"
                    }
                    OverlayKind::Stats => {
                        self.config.show_stats = !self.config.show_stats;
                        "show_stats"
                    }
                    OverlayKind::Chase => {
                        self.config.show_chase = !self.config.show_chase;
                        "show_chase"
                    }
                    OverlayKind::Record => {
                        self.config.show_recording = !self.config.show_recording;
                        "show_recording"
                    }
                    OverlayKind::Map => {
                        self.config.show_map = !self.config.show_map;
                        "show_map"
                    }
                    OverlayKind::Moonwalk => {
                        self.config.show_moonwalk = !self.config.show_moonwalk;
                        "show_moonwalk"
                    }
                };
                self.apply_settings_action(SettingsAction::ConfigChanged(field.to_string()), now);
            }
            PlatformEvent::TrayCheckUpdates => {
                self.settings_visible = true;
                self.start_update_check(true);
            }
            PlatformEvent::UpdateChecked { info, manual } => {
                self.apply_update_check_result(info, manual);
            }
            PlatformEvent::UpdateApplied { result } => {
                self.settings_ui.update_banner.busy = false;
                match result {
                    Ok(outcome) => {
                        self.settings_ui.update_banner.message = match &outcome {
                            UpdateApplyOutcome::RestartExe(_) => {
                                "Update verified (SHA-256) — restarting Entity Tracker HUD…".to_string()
                            }
                            UpdateApplyOutcome::LaunchedMsi(_) => {
                                "Update verified (SHA-256) — launching Windows installer…".to_string()
                            }
                        };
                        self.settings_ui.update_banner.can_apply = false;
                        self.pending_restart = Some(outcome);
                        self.quit_requested = true;
                    }
                    Err(err) => {
                        self.settings_ui.update_banner.message = format!("Update failed: {err}");
                        self.settings_ui.update_banner.visible = true;
                        self.settings_ui.update_banner.can_apply = true;
                    }
                }
                self.settings_dirty = true;
            }
            PlatformEvent::Key {
                name,
                pressed,
                source,
            } => {
                if self.settings_visible && self.settings_ui.is_capturing_hotkey() {
                    if pressed {
                        let acts = self.settings_ui.capture_hotkey_token(&name, &mut self.config);
                        self.settings_dirty = true;
                        for act in acts {
                            self.apply_settings_action(act, now);
                        }
                    }
                    return;
                }
                let text_focused =
                    self.settings_visible && self.settings_ui.is_text_entry_focused();
                if self.config.show_map && self.map_state.picker_open && pressed && !text_focused {
                    if self.map_state.handle_picker_input(&name, now) {
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                }
                if pressed {
                    self.state.press_key(&name, &source);
                } else {
                    self.state.release_key(&name, &source);
                }
                if self.config.show_moonwalk && !self.demo_mode && !text_focused {
                    if self.moonwalk.on_key(&name, pressed, &source, now) {
                        self.dirty_overlays.insert(OverlayKind::Moonwalk);
                    }
                }
                self.dirty_overlays.insert(OverlayKind::Input);
                // Allow standard keys bound in Controls (e.g. A–Z, 0–9, SPACE, TAB, CAPS) to fire hotkeys
                if !self.map_state.picker_open {
                    self.handle_hotkey(&name, pressed, &source, false, now);
                }
            }
            PlatformEvent::Modifier {
                name,
                pressed,
                source,
            } => {
                if pressed {
                    self.state.press_key(&name, &source);
                } else {
                    self.state.release_key(&name, &source);
                }
                self.chase.handle_modifier(&name, pressed, &source);
                self.map_state.handle_modifier(&name, pressed, &source);
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::MouseButton {
                name,
                pressed,
                source,
            } => {
                if self.settings_visible
                    && self.settings_ui.is_capturing_hotkey()
                    && matches!(name.as_str(), "M4" | "M5")
                {
                    if pressed {
                        let acts = self.settings_ui.capture_hotkey_token(&name, &mut self.config);
                        self.settings_dirty = true;
                        for act in acts {
                            self.apply_settings_action(act, now);
                        }
                    }
                    return;
                }
                if pressed {
                    self.state.press_button(&name, &source);
                } else {
                    self.state.release_button(&name, &source);
                }
                self.dirty_overlays.insert(OverlayKind::Input);
                if matches!(name.as_str(), "M4" | "M5") {
                    self.handle_hotkey(&name, pressed, &source, false, now);
                }
            }
            PlatformEvent::MouseMotion { dx, dy } => {
                self.state.add_motion(dx, dy);
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::MouseScroll { direction } => {
                self.state.add_scroll(direction);
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::GamepadButton {
                name,
                pressed,
                source,
            } => {
                if pressed {
                    self.state.press_gamepad_button(&name, &source);
                } else {
                    self.state.release_gamepad_button(&name, &source);
                }
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::GamepadHat {
                axis,
                value,
                source,
            } => {
                if axis == "X" {
                    if value < 0 {
                        self.state.press_gamepad_button("DPAD_LEFT", &source);
                        self.state.release_gamepad_button("DPAD_RIGHT", &source);
                    } else if value > 0 {
                        self.state.press_gamepad_button("DPAD_RIGHT", &source);
                        self.state.release_gamepad_button("DPAD_LEFT", &source);
                    } else {
                        self.state.release_gamepad_button("DPAD_LEFT", &source);
                        self.state.release_gamepad_button("DPAD_RIGHT", &source);
                    }
                } else if axis == "Y" {
                    if value < 0 {
                        self.state.press_gamepad_button("DPAD_UP", &source);
                        self.state.release_gamepad_button("DPAD_DOWN", &source);
                    } else if value > 0 {
                        self.state.press_gamepad_button("DPAD_DOWN", &source);
                        self.state.release_gamepad_button("DPAD_UP", &source);
                    } else {
                        self.state.release_gamepad_button("DPAD_UP", &source);
                        self.state.release_gamepad_button("DPAD_DOWN", &source);
                    }
                }
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::GamepadAxis { axis, value } => {
                self.state.set_gamepad_axis(axis, value);
                if axis == "LX" {
                    self.last_stick_l.0 = value;
                } else if axis == "LY" {
                    self.last_stick_l.1 = value;
                }
                if (axis == "LX" || axis == "LY") && self.config.show_moonwalk && !self.demo_mode {
                    if self
                        .moonwalk
                        .on_stick(self.last_stick_l.0, self.last_stick_l.1, now)
                    {
                        self.dirty_overlays.insert(OverlayKind::Moonwalk);
                    }
                }
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::Hotkey {
                key,
                pressed,
                source,
            } => {
                if self.settings_visible && self.settings_ui.is_capturing_hotkey() {
                    if pressed {
                        let acts = self.settings_ui.capture_hotkey_token(&key, &mut self.config);
                        self.settings_dirty = true;
                        for act in acts {
                            self.apply_settings_action(act, now);
                        }
                    }
                    return;
                }
                self.handle_hotkey(&key, pressed, &source, false, now);
            }
            PlatformEvent::Numpad { key } => {
                if self.settings_visible && self.settings_ui.is_capturing_hotkey() {
                    let acts = self.settings_ui.capture_hotkey_token(&key, &mut self.config);
                    self.settings_dirty = true;
                    for act in acts {
                        self.apply_settings_action(act, now);
                    }
                    return;
                }
                let text_focused =
                    self.settings_visible && self.settings_ui.is_text_entry_focused();
                if text_focused {
                    return;
                }
                // While the type-to-filter picker is open, KP1..KP5 pick items & KPENTER confirms
                if self.config.show_map && self.map_state.picker_open {
                    if matches!(key.as_str(), "KP1" | "KP2" | "KP3" | "KP4" | "KP5" | "KPENTER") {
                        if self.map_state.handle_numpad(&key, now).is_some() {
                            self.dirty_overlays.insert(OverlayKind::Map);
                            self.settings_dirty = true;
                            return;
                        }
                    }
                }
                self.handle_hotkey(&key, true, "numpad", true, now);
            }
            PlatformEvent::PickerKey { key } => {
                if self.settings_visible && self.settings_ui.is_capturing_hotkey() {
                    let acts = self.settings_ui.capture_hotkey_token(&key, &mut self.config);
                    self.settings_dirty = true;
                    for act in acts {
                        self.apply_settings_action(act, now);
                    }
                    return;
                }
                let text_focused =
                    self.settings_visible && self.settings_ui.is_text_entry_focused();
                if self.config.show_map && self.map_state.picker_open && !text_focused {
                    if self.map_state.handle_picker_input(&key, now) {
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                } else if !text_focused {
                    self.handle_hotkey(&key, true, "picker", true, now);
                }
            }
            PlatformEvent::AudioSample {
                dbd_running,
                level_db,
                steam_overlay_open,
            } => {
                let dt = (now - self.last_audio_sec).clamp(0.02, 2.0);
                self.last_audio_sec = now;
                let was_running = self.last_audio_dbd_running;
                self.last_audio_db = level_db;
                self.last_audio_dbd_running = dbd_running;
                self.last_audio_ignored = steam_overlay_open;
                if dbd_running != was_running {
                    self.push_diag(
                        now,
                        if dbd_running {
                            format!("DBD audio stream connected ({level_db:.1} dB)")
                        } else {
                            "DBD audio stream disconnected".to_string()
                        },
                    );
                }

                let is_rec = self.system.is_recording();
                let cmd = self.record_engine.step(
                    level_db,
                    dt,
                    is_rec,
                    dbd_running,
                    steam_overlay_open,
                    &self.config.record_auto_start,
                );

                // Forgiving Map-OCR trigger: catches fast NVMe loadscreens (>= 2.8s silence) AND
                // Alt-Tabbed loadscreens (never blocked by unfocused mute guard — a lobby rescan is harmless).
                if !dbd_running {
                    self.ocr_seen_audio_sec = 0.0;
                    self.ocr_silence_sec = 0.0;
                    if self.ocr_matched_in_trial && self.config.show_map {
                        self.ocr_matched_in_trial = false;
                        self.map_state.on_lobby_return();
                        self.clip_map_name = None;
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                } else if level_db > -55.0 {
                    if self.ocr_seen_audio_sec >= 2.0 && self.ocr_silence_sec >= 2.8 {
                        let gap = self.ocr_silence_sec;
                        self.schedule_spawn_ocr_probes(
                            now,
                            &format!("audio resumed after {gap:.1}s silence"),
                        );
                    }
                    self.ocr_seen_audio_sec += dt;
                    self.ocr_silence_sec = 0.0;
                    if self.ocr_matched_in_trial {
                        self.ocr_post_match_audio_sec += dt;
                        self.ocr_post_match_silence_sec = 0.0;
                    }
                } else if level_db < -62.0 {
                    self.ocr_silence_sec += dt;
                    // Fallback lobby reset if the trial started while Alt-Tabbed (so record_engine.in_trial stayed false)
                    if self.ocr_matched_in_trial
                        && !steam_overlay_open
                        && self.ocr_post_match_audio_sec >= 10.0
                    {
                        self.ocr_post_match_silence_sec += dt;
                        if self.ocr_post_match_silence_sec >= 2.5 {
                            self.ocr_matched_in_trial = false;
                            self.ocr_post_match_audio_sec = 0.0;
                            self.ocr_post_match_silence_sec = 0.0;
                            if self.config.show_map {
                                self.map_state.on_lobby_return();
                                self.clip_map_name = None;
                                self.settings_ui.map_status_note =
                                    "Returned to lobby — map cleared".to_string();
                                self.dirty_overlays.insert(OverlayKind::Map);
                                self.settings_dirty = true;
                                self.push_diag(now, "Post-match unload silence -> map reset");
                            }
                        }
                    }
                }

                let new_armed = dbd_running
                    && self.record_engine.seen_game_audio_sec >= MIN_MENU_AUDIO_SEC;
                let new_hint = if !dbd_running {
                    String::new()
                } else if self.record_engine.in_trial {
                    "IN TRIAL".to_string()
                } else if self.record_engine.passed_loadscreen {
                    "LOADING".to_string()
                } else if new_armed {
                    "DBD LIVE".to_string()
                } else {
                    String::new()
                };
                if self.record_state.auto_armed != new_armed
                    || self.record_state.audio_hint != new_hint
                {
                    self.record_state.auto_armed = new_armed;
                    self.record_state.audio_hint = new_hint;
                    self.dirty_overlays.insert(OverlayKind::Record);
                }

                let backend = self.system.recorder_backend_label();
                let next_rec_note = if !dbd_running {
                    format!("Backend: {backend} · Waiting for Dead by Daylight audio")
                } else if self.record_engine.in_trial {
                    format!("Backend: {backend} · DBD Audio: Connected (in trial)")
                } else if self.record_engine.passed_loadscreen {
                    format!("Backend: {backend} · DBD Audio: Loadscreen detected")
                } else if new_armed {
                    format!("Backend: {backend} · DBD Audio: Connected (auto-detect armed)")
                } else {
                    format!("Backend: {backend} · DBD Audio: Detected (arming…)")
                };
                if self.settings_ui.record_status_note != next_rec_note {
                    self.settings_ui.record_status_note = next_rec_note;
                    self.settings_dirty = true;
                }

                if self.config.record_auto_audio {
                    if cmd == Some("start") && !is_rec {
                        if self
                            .system
                            .start_recording(
                                self.config.record_min_seconds,
                                &self.active_monitor.name,
                                &self.config.record_mic,
                            )
                            .is_ok()
                        {
                            self.record_state.mark_started(now);
                            self.on_recording_started(now);
                            self.dirty_overlays.insert(OverlayKind::Record);
                            self.push_diag(now, "Auto-record started");
                        }
                    } else if cmd == Some("stop") && is_rec {
                        let note = self
                            .system
                            .stop_recording(self.config.record_min_seconds)
                            .unwrap_or_default();
                        self.record_state.mark_stopped(now, &note);
                        self.on_recording_stopped(now);
                        self.dirty_overlays.insert(OverlayKind::Record);
                        self.push_diag(now, format!("Auto-record stopped ({note})"));
                    }
                }
                if let Some(phase) = self.record_engine.pop_phase() {
                    if phase == "trial_spawn" {
                        self.schedule_spawn_ocr_probes(now, "loadscreen -> trial_spawn");
                    } else if phase == "lobby_return" && self.config.show_map {
                        self.ocr_matched_in_trial = false;
                        self.ocr_post_match_audio_sec = 0.0;
                        self.ocr_post_match_silence_sec = 0.0;
                        self.map_state.on_lobby_return();
                        self.clip_map_name = None;
                        self.settings_ui.map_status_note =
                            "Returned to lobby — map cleared".to_string();
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                        self.push_diag(now, "lobby_return -> map reset");
                    }
                }
            }
            PlatformEvent::OcrBannerResult(res) => {
                self.ocr_in_flight = false;
                let mut best_match = None;
                for pass in &res.passes {
                    if let Some(m) = match_ocr_banner(pass, &self.catalog) {
                        if !m.realm_only {
                            best_match = Some(m);
                            break;
                        }
                        if best_match.is_none() {
                            best_match = Some(m);
                        }
                    }
                }

                let luma_txt = res
                    .avg_luma
                    .map(|l| format!("{l:.0}"))
                    .unwrap_or_else(|| "?".to_string());
                let sample: String = res
                    .passes
                    .first()
                    .map(|s| {
                        s.split_whitespace()
                            .collect::<Vec<_>>()
                            .join(" ")
                            .chars()
                            .take(64)
                            .collect()
                    })
                    .unwrap_or_default();

                if let Some(m) = best_match {
                    let map_name = self.catalog.realms[m.realm_idx].maps[m.map_idx].name.clone();
                    let realm_name = self.catalog.realms[m.realm_idx].short_name.clone();
                    self.map_state.apply_ocr_match(m);
                    self.clip_map_name = Some(map_name.clone());
                    self.ocr_probe_deadlines.clear();
                    self.ocr_matched_in_trial = true;
                    self.ocr_post_match_audio_sec = 0.0;
                    self.ocr_post_match_silence_sec = 0.0;
                    self.settings_ui.map_status_note =
                        format!("Detected: {map_name} ({realm_name})");
                    self.dirty_overlays.insert(OverlayKind::Map);
                    self.settings_dirty = true;
                    self.push_diag(
                        now,
                        format!(
                            "OCR MATCH -> {map_name} ({realm_name}) [luma={luma_txt}, passes={}]",
                            res.passes.len()
                        ),
                    );
                } else {
                    self.push_diag(
                        now,
                        format!(
                            "OCR miss [luma={luma_txt}, passes={}, err={:?}, raw='{}']",
                            res.passes.len(),
                            res.error,
                            sample
                        ),
                    );
                    if self.ocr_probe_deadlines.is_empty() {
                        self.settings_ui.map_status_note = if let Some(err) = res.error {
                            err
                        } else if res.avg_luma.map(|l| l < 2.0).unwrap_or(false) {
                            "Black frame captured — switch DBD to Borderless Windowed".to_string()
                        } else {
                            "OCR scanned — no map banner visible".to_string()
                        };
                        self.settings_dirty = true;
                    }
                }
            }
            PlatformEvent::CatalogSynced { result } => {
                match result {
                    Ok((new_cat, variants)) => {
                        let maps_n = new_cat.maps.len();
                        self.catalog = new_cat.clone();
                        self.map_state.replace_catalog(new_cat);
                        self.settings_ui.map_status_note = format!(
                            "Catalog synced: {maps_n} maps · {variants} variants (cached)"
                        );
                        self.dirty_overlays.insert(OverlayKind::Map);
                    }
                    Err(err) => {
                        self.settings_ui.map_status_note = err;
                    }
                }
                self.settings_dirty = true;
            }
            PlatformEvent::SettingsUi(ui_ev) => {
                let actions = self.settings_ui.handle_event(
                    ui_ev,
                    &mut self.config,
                    Some(&self.catalog),
                    Some(&mut self.map_state),
                );
                self.settings_dirty = true;
                for act in actions {
                    self.apply_settings_action(act, now);
                }
            }
        }
    }

    fn edge_trigger_hotkey(
        sources: &mut HashSet<String>,
        pressed: bool,
        source: &str,
        oneshot: bool,
    ) -> bool {
        if oneshot {
            return pressed;
        }
        let was = !sources.is_empty();
        if pressed {
            sources.insert(source.to_string());
        } else {
            sources.remove(source);
        }
        pressed && !was
    }

    fn handle_hotkey(&mut self, key: &str, pressed: bool, source: &str, oneshot: bool, now: f64) {
        if key.is_empty() {
            return;
        }
        let text_focused = self.settings_visible && self.settings_ui.is_text_entry_focused();

        // 1. Universal Settings toggle hotkey (default F8)
        if !self.config.settings_hotkey.is_empty() && key == self.config.settings_hotkey {
            if Self::edge_trigger_hotkey(&mut self.settings_hk_sources, pressed, source, oneshot)
                && !text_focused
            {
                if self.settings_visible && (self.settings_always_on_top || self.settings_focused) {
                    self.settings_visible = false;
                    self.settings_dirty = true;
                } else {
                    self.show_and_focus_settings();
                }
            }
            return;
        }

        if text_focused {
            return;
        }

        // 1b. Universal Quit HUD hotkey (default F10) — stops any active recording cleanly
        if !self.config.quit_hotkey.is_empty()
            && key == self.config.quit_hotkey
            && Self::edge_trigger_hotkey(&mut self.quit_hk_sources, pressed, source, oneshot)
        {
            if self.system.is_recording() {
                let _ = self.system.stop_recording(self.config.record_min_seconds);
            }
            self.quit_requested = true;
            return;
        }

        // 2. Chase Stopwatch hotkeys (F1/F2/F3 or user-configured Controls)
        if self.config.show_chase
            && (key == self.config.chase_toggle_key
                || key == self.config.chase_cancel_key
                || key == self.config.chase_reset_key)
        {
            if self
                .chase
                .handle_hotkey(
                    key,
                    pressed,
                    source,
                    &self.config.chase_toggle_key,
                    &self.config.chase_cancel_key,
                    &self.config.chase_reset_key,
                    now,
                )
                .is_some()
            {
                self.dirty_overlays.insert(OverlayKind::Chase);
            }
            if oneshot {
                let _ = self.chase.handle_hotkey(
                    key,
                    false,
                    source,
                    &self.config.chase_toggle_key,
                    &self.config.chase_cancel_key,
                    &self.config.chase_reset_key,
                    now,
                );
            }
        }

        // 3. Manual Recorder toggle hotkey (F4 or user-configured)
        if self.config.show_recording
            && !self.config.record_toggle_key.is_empty()
            && key == self.config.record_toggle_key
            && Self::edge_trigger_hotkey(&mut self.record_hk_sources, pressed, source, oneshot)
        {
            if self.system.is_recording() {
                let note = self
                    .system
                    .stop_recording(self.config.record_min_seconds)
                    .unwrap_or_default();
                self.record_state.mark_stopped(now, &note);
                self.on_recording_stopped(now);
                self.record_engine.on_manual_toggle(false);
            } else if self
                .system
                .start_recording(
                    self.config.record_min_seconds,
                    &self.active_monitor.name,
                    &self.config.record_mic,
                )
                .is_ok()
            {
                self.record_state.mark_started(now);
                self.on_recording_started(now);
                self.record_engine.on_manual_toggle(true);
            }
            self.dirty_overlays.insert(OverlayKind::Record);
        }

        // 4. Highlight Bookmark hotkey (default F7)
        if !self.config.highlight_bookmark_key.is_empty()
            && key == self.config.highlight_bookmark_key
            && Self::edge_trigger_hotkey(&mut self.bookmark_hk_sources, pressed, source, oneshot)
        {
            self.stamp_highlight_bookmark(now);
        }

        // 5. Map Display Mode cycle hotkey (default F6)
        if self.config.show_map
            && !self.config.map_mode_cycle_key.is_empty()
            && key == self.config.map_mode_cycle_key
            && Self::edge_trigger_hotkey(&mut self.map_mode_hk_sources, pressed, source, oneshot)
        {
            let idx = MAP_DISPLAY_MODES
                .iter()
                .position(|&m| m == self.config.map_display_mode)
                .unwrap_or(0);
            let next = MAP_DISPLAY_MODES[(idx + 1) % MAP_DISPLAY_MODES.len()];
            self.config.map_display_mode = next.to_string();
            self.save_config_now();
            self.last_dims = estimate_overlay_dims(&self.config);
            self.settings_ui.set_overlay_dims(self.last_dims.clone());
            self.dirty_overlays.insert(OverlayKind::Map);
            self.settings_dirty = true;
        }

        // 6. All configurable Callout map controls (Picker, Flip, Hide, Rescan, Idle, Realm/Map/Variant)
        if self.config.show_map {
            let map_bindings: [(&str, &str); 11] = [
                ("picker", self.config.map_picker_key.as_str()),
                ("picker", self.config.map_picker_alt_key.as_str()),
                ("flip", self.config.map_flip_key.as_str()),
                ("hide", self.config.map_hide_key.as_str()),
                ("rescan", self.config.map_rescan_key.as_str()),
                ("idle", self.config.map_idle_key.as_str()),
                ("prev_realm", self.config.map_prev_realm_key.as_str()),
                ("next_realm", self.config.map_next_realm_key.as_str()),
                ("prev_map", self.config.map_prev_map_key.as_str()),
                ("next_map", self.config.map_next_map_key.as_str()),
                ("prev_variant", self.config.map_prev_variant_key.as_str()),
            ];
            let mut matched_action: Option<&'static str> = None;
            for (act, bound) in map_bindings {
                if !bound.is_empty() && key == bound {
                    matched_action = Some(act);
                    break;
                }
            }
            if matched_action.is_none()
                && !self.config.map_next_variant_key.is_empty()
                && key == self.config.map_next_variant_key
            {
                matched_action = Some("next_variant");
            }
            if let Some(action) = matched_action {
                let entry = self
                    .callout_hk_sources
                    .entry(action.to_string())
                    .or_default();
                if Self::edge_trigger_hotkey(entry, pressed, source, oneshot) {
                    if let Some(res) = self.map_state.trigger_action(action, now) {
                        if res == "rescan" {
                            self.trigger_ocr_now();
                        }
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                }
            }
        }
    }

    fn sync_moonwalk_config(&mut self) {
        let is_ctrl = matches!(self.config.input_mode.as_str(), "xbox" | "playstation");
        self.moonwalk.configure(
            self.config.moonwalk_target_ms,
            self.config.moonwalk_auto_hide,
            self.config.moonwalk_only_with_s,
            is_ctrl,
            &self.config.key_bindings,
        );
        if self.demo_mode && self.config.show_moonwalk {
            self.moonwalk.seed_demo(is_ctrl);
        }
    }

    fn on_recording_started(&mut self, now: f64) {
        self.active_clip_bookmarks.clear();
        self.clip_started_utc = Some(Utc::now().to_rfc3339());
        self.clip_started_at = Some(now);
        self.pending_clip_tag = None;
    }

    fn on_recording_stopped(&mut self, now: f64) {
        if !self.config.record_auto_tag_clips || self.system.has_external_post_save_hook() {
            self.active_clip_bookmarks.clear();
            self.clip_started_at = None;
            return;
        }
        let video_dir = default_dbd_video_dir();
        let Some(video_path) = find_latest_recording(&video_dir, 90) else {
            self.active_clip_bookmarks.clear();
            self.clip_started_at = None;
            return;
        };
        let duration_sec = self
            .clip_started_at
            .map(|t0| (now - t0).max(0.0))
            .unwrap_or(0.0);
        let map_name = self.clip_map_name.clone().or_else(|| {
            let m = self.map_state.snapshot(now);
            m.map_def.map(|d| d.name)
        });
        let c_snap = self.chase.snapshot(now);
        let mw_snap = self.moonwalk.snapshot(now);
        let file_name = video_path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "recording.mp4".to_string());
        let sidecar = ClipMetadataSidecar {
            version: "1.0",
            recording_file: file_name,
            started_utc: self
                .clip_started_utc
                .clone()
                .unwrap_or_else(|| Utc::now().to_rfc3339()),
            ended_utc: Utc::now().to_rfc3339(),
            duration_sec,
            map_name: map_name.clone(),
            api_match_id: None,
            api_role: None,
            api_result: None,
            api_kills: None,
            api_killer_name: None,
            chase_count: c_snap.chases.len(),
            best_chase_sec: c_snap.best(),
            best_moonwalk_streak: mw_snap.best_streak,
            bookmarks: std::mem::take(&mut self.active_clip_bookmarks),
        };

        let mut target_path = video_path.clone();
        if let Some(renamed) = build_tagged_clip_path(&video_path, map_name.as_deref(), None, None, None) {
            if std::fs::rename(&video_path, &renamed).is_ok() {
                target_path = renamed;
            }
        }
        let mut final_sidecar = sidecar;
        if let Some(fname) = target_path.file_name() {
            final_sidecar.recording_file = fname.to_string_lossy().to_string();
        }
        let _ = write_sidecar_json(&target_path, &final_sidecar);
        // Keep a 90s window so if Entity Tracker API syncs the match shortly after trial end,
        // we enrich the sidecar + clip name with role / kills / result automatically!
        self.pending_clip_tag = Some((target_path, final_sidecar, now + 90.0));
        self.clip_started_at = None;
    }

    fn maybe_enrich_pending_clip(&mut self, now: f64) {
        let Some(latest) = self.insights_snap.latest_match.clone() else {
            return;
        };
        let is_new = self.last_seen_match_id.as_deref() != Some(latest.match_id.as_str());
        self.last_seen_match_id = Some(latest.match_id.clone());
        if !is_new {
            return;
        }
        let Some((mut path, mut sidecar, deadline)) = self.pending_clip_tag.take() else {
            return;
        };
        if now > deadline || !path.is_file() {
            return;
        }
        let map_name = sidecar.map_name.clone().or(latest.map_name.clone());
        sidecar.map_name = map_name.clone();
        sidecar.api_match_id = Some(latest.match_id);
        sidecar.api_role = Some(latest.role.clone());
        sidecar.api_result = Some(latest.result.clone());
        sidecar.api_kills = latest.kills;
        sidecar.api_killer_name = latest.killer_name;

        if let Some(renamed) = build_tagged_clip_path(
            &path,
            map_name.as_deref(),
            Some(&latest.role),
            Some(&latest.result),
            latest.kills,
        ) {
            let old_sidecar = path.with_extension("meta.json");
            if std::fs::rename(&path, &renamed).is_ok() {
                let _ = std::fs::remove_file(old_sidecar);
                path = renamed;
                if let Some(fname) = path.file_name() {
                    sidecar.recording_file = fname.to_string_lossy().to_string();
                }
            }
        }
        let _ = write_sidecar_json(&path, &sidecar);
    }

    fn stamp_highlight_bookmark(&mut self, now: f64) {
        let offset = self
            .clip_started_at
            .map(|t0| (now - t0).max(0.0))
            .unwrap_or_else(|| {
                let rs = self.record_state.snapshot(
                    now,
                    self.config.record_warn_minutes,
                    self.config.record_idle_remind_sec,
                    self.config.record_auto_audio,
                );
                if rs.running { rs.elapsed } else { now }
            });
        let clock = format_clock(offset);
        let map_name = self
            .map_state
            .snapshot(now)
            .map_def
            .map(|d| d.name)
            .or_else(|| self.clip_map_name.clone());
        let c_snap = self.chase.snapshot(now);
        let chase_sec = if c_snap.running {
            Some(c_snap.elapsed)
        } else {
            c_snap.chases.first().copied()
        };
        let mw_streak = self.moonwalk.snapshot(now).streak;
        let bm = HighlightBookmark {
            offset_sec: offset,
            clock: clock.clone(),
            wall_utc: Utc::now().to_rfc3339(),
            map_name,
            chase_sec,
            moonwalk_streak: mw_streak,
            label: "Highlight".to_string(),
        };
        let _ = append_global_bookmark_log(&default_dbd_video_dir(), &bm);
        self.active_clip_bookmarks.push(bm);
        self.record_state
            .flash_status(format!("MARKED {clock}"), now, 2.5);
        self.dirty_overlays.insert(OverlayKind::Record);
    }

    fn apply_settings_action(&mut self, action: SettingsAction, now: f64) {
        match action {
            SettingsAction::RequestPaste => {
                if let Some(text) = self.system.read_clipboard_text() {
                    let follow = self.settings_ui.handle_event(
                        UiEvent::Paste(text),
                        &mut self.config,
                        Some(&self.catalog),
                        Some(&mut self.map_state),
                    );
                    self.settings_dirty = true;
                    for act in follow {
                        self.apply_settings_action(act, now);
                    }
                }
            }
            SettingsAction::ConfigChanged(field) => {
                self.save_config_now();
                if field == "output" || field == "reset" {
                    if let Some(ref wl_mons) = self.compositor_monitors {
                        self.monitors = wl_mons.clone();
                    } else {
                        let m = self.system.detect_monitors();
                        if !m.is_empty() {
                            self.monitors = m;
                        }
                    }
                    self.last_dbd_monitor = self.system.dbd_monitor_name();
                    self.last_active_output = self.system.active_monitor_name();
                    self.active_monitor = pick_monitor(
                        &self.monitors,
                        &self.config.output,
                        self.last_dbd_monitor.as_deref(),
                        &self.last_active_output,
                    );
                    self.settings_ui.set_active_monitor_info(
                        self.active_monitor.name.clone(),
                        self.active_monitor.width,
                        self.active_monitor.height,
                    );
                }
                self.last_dims = estimate_overlay_dims(&self.config);
                self.settings_ui.set_overlay_dims(self.last_dims.clone());
                if field == "map_custom_variants" || field == "reset" {
                    self.map_state
                        .set_include_custom_variants(self.config.map_custom_variants);
                }
                if matches!(
                    field.as_str(),
                    "show_moonwalk"
                        | "moonwalk_target_ms"
                        | "moonwalk_auto_hide"
                        | "moonwalk_only_with_s"
                        | "input_mode"
                        | "key_bindings"
                        | "reset"
                ) {
                    self.sync_moonwalk_config();
                }
                if matches!(
                    field.as_str(),
                    "history_limit" | "history_role" | "stats_period" | "show_stats" | "reset"
                ) {
                    if let Some(p) = &self.poller {
                        p.configure(
                            None,
                            Some(self.config.history_limit as usize),
                            None,
                            Some(&self.config.history_role),
                            Some(&self.config.stats_period),
                            Some(self.config.show_stats),
                        );
                    } else if self.demo_mode {
                        self.history_snap.cells =
                            demo_cells(self.config.history_limit as usize, &self.config.history_role);
                        self.stats_snap = demo_home_stats(&self.config.stats_period);
                    }
                }
                self.mark_all_dirty();
            }
            SettingsAction::SaveToken(tok) => {
                let (ok, msg) = self.system.save_token(&tok);
                if ok {
                    self.settings_ui.set_history_status(msg, true);
                    if !self.config.show_history {
                        self.config.show_history = true;
                        self.save_config_now();
                    }
                    if let Some(p) = &self.poller {
                        p.configure(Some(&tok), None, None, None, None, None);
                    }
                } else {
                    self.settings_ui
                        .set_history_status(msg, self.settings_ui.has_saved_token);
                }
                self.mark_all_dirty();
            }
            SettingsAction::ClearToken => {
                let (_ok, msg) = self.system.clear_token();
                self.settings_ui.set_history_status(msg, false);
                if let Some(p) = &self.poller {
                    p.configure(Some(""), None, None, None, None, None);
                }
                self.mark_all_dirty();
            }
            SettingsAction::ResetChases => {
                self.chase.reset();
                self.dirty_overlays.insert(OverlayKind::Chase);
            }
            SettingsAction::ResetMoonwalkSession => {
                self.moonwalk.reset_session();
                self.dirty_overlays.insert(OverlayKind::Moonwalk);
            }
            SettingsAction::SyncMapCatalog => {
                let cache_path = self
                    .config_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("."))
                    .join("maps_callouts_cache.json");
                let tx = self.event_tx.clone();
                thread::spawn(move || {
                    let result = sync_remote_catalog(DEFAULT_CATALOG_URL, &cache_path);
                    let _ = tx.send(PlatformEvent::CatalogSynced { result });
                });
            }
            SettingsAction::MapAction(kind) => {
                if kind == "rescan" {
                    self.trigger_ocr_now();
                }
                self.dirty_overlays.insert(OverlayKind::Map);
                self.settings_dirty = true;
            }
            SettingsAction::CheckUpdates => {
                self.start_update_check(true);
            }
            SettingsAction::ApplyUpdate => {
                if let Some(info) = self.update_info.clone() {
                    if !self.settings_ui.update_banner.busy && !info.asset_url.is_empty() {
                        self.settings_ui.update_banner.busy = true;
                        self.settings_ui.update_banner.can_apply = false;
                        self.settings_ui.update_banner.message = format!(
                            "Downloading v{} ({}) & verifying SHA-256…",
                            info.latest_version, info.asset_name
                        );
                        self.settings_dirty = true;
                        let tx = self.event_tx.clone();
                        thread::spawn(move || {
                            let res = match std::env::current_exe() {
                                Ok(exe) => download_and_apply_update(&info, &exe),
                                Err(e) => Err(format!("Could not locate current executable: {e}")),
                            };
                            let _ = tx.send(PlatformEvent::UpdateApplied { result: res });
                        });
                    }
                }
            }
            SettingsAction::GrantInputAccess => {
                self.settings_ui.input_access.busy = true;
                self.settings_dirty = true;
                let (ok, msg) = self.system.grant_input_access();
                self.settings_ui.input_access.busy = false;
                self.settings_ui.input_access.has_access = ok;
                self.settings_ui.input_access.message = msg;
                self.settings_dirty = true;
            }
            SettingsAction::CopyDiagnostics => {
                let report = self.build_diagnostics_report();
                if self.system.write_clipboard_text(&report) {
                    self.settings_ui.diag_flash_note =
                        "Copied diagnostics — paste directly into Discord / bug ticket".to_string();
                } else {
                    println!("{report}");
                    self.settings_ui.diag_flash_note =
                        "Clipboard tool unavailable — printed diagnostics to stdout".to_string();
                }
                self.diag_flash_until = now + 4.5;
                self.settings_dirty = true;
            }
            SettingsAction::StartWindowDrag => {
                self.start_window_drag_requested = true;
            }
            SettingsAction::HideWindow => {
                self.settings_visible = false;
                self.settings_dirty = true;
            }
            SettingsAction::QuitApp => {
                if self.system.is_recording() {
                    let _ = self.system.stop_recording(self.config.record_min_seconds);
                }
                self.quit_requested = true;
            }
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.settings_ui.update_banner.busy {
            return;
        }
        self.settings_ui.update_banner.busy = true;
        self.settings_ui.update_banner.button_label = format!("v{VERSION} · Checking…");
        self.settings_dirty = true;
        let tx = self.event_tx.clone();
        thread::spawn(move || {
            let info = check_for_update(VERSION);
            let _ = tx.send(PlatformEvent::UpdateChecked { info, manual });
        });
    }

    fn apply_update_check_result(&mut self, info: UpdateInfo, manual: bool) {
        self.settings_ui.update_banner.busy = false;
        if !info.error.is_empty() {
            self.settings_ui.update_banner.button_label = format!("v{VERSION} · Check updates");
            if manual {
                self.settings_ui.update_banner.message = info.error.clone();
                self.settings_ui.update_banner.can_apply = false;
                self.settings_ui.update_banner.visible = true;
            }
        } else if info.update_available {
            self.settings_ui.update_banner.button_label =
                format!("v{VERSION} → v{}", info.latest_version);
            self.settings_ui.update_banner.message = format!(
                "GitHub Release v{} available ({} · SHA-256 verified)",
                info.latest_version, info.asset_name
            );
            self.settings_ui.update_banner.can_apply = !info.asset_url.is_empty();
            self.settings_ui.update_banner.apply_label =
                format!("Update to v{}", info.latest_version);
            self.settings_ui.update_banner.visible = true;
        } else {
            self.settings_ui.update_banner.button_label = format!("v{VERSION} · Up to date");
            if manual {
                self.settings_ui.update_banner.message = format!(
                    "Entity Tracker HUD v{VERSION} matches latest GitHub Release (v{}).",
                    info.latest_version
                );
                self.settings_ui.update_banner.can_apply = false;
                self.settings_ui.update_banner.visible = true;
            }
        }
        self.update_info = Some(info);
        self.settings_dirty = true;
    }

    fn trigger_ocr_now(&mut self) {
        if self.ocr_in_flight {
            return;
        }
        self.ocr_in_flight = true;
        let sys = Arc::clone(&self.system);
        let mon = self.active_monitor.clone();
        // Mask out all currently visible HUD overlays in the lower-third OCR crop
        let mut exclude_rects = Vec::new();
        for &kind in OverlayKind::ALL {
            let vis = match kind {
                OverlayKind::Input => self.config.show_input,
                OverlayKind::History => self.config.show_history,
                OverlayKind::Stats => self.config.show_stats,
                OverlayKind::Chase => self.config.show_chase,
                OverlayKind::Record => self.config.show_recording,
                OverlayKind::Map => self.config.show_map,
                OverlayKind::Moonwalk => self.config.show_moonwalk,
            };
            if vis {
                if let Some(&(dw, dh)) = self.last_dims.get(kind.id()) {
                    let (ox, oy) = item_origin(&self.config, kind.id(), mon.width, mon.height, dw, dh);
                    exclude_rects.push((mon.x + ox, mon.y + oy, dw, dh));
                }
            }
        }
        let tx = self.event_tx.clone();
        thread::spawn(move || {
            let res: OcrCaptureResult = sys.capture_banner_ocr(&mon, &exclude_rects);
            let _ = tx.send(PlatformEvent::OcrBannerResult(res));
        });
    }

    /// Advance animations, demo inputs, timers, scheduled OCR probes, and produce updated frames.
    pub fn tick(&mut self) -> Vec<OverlayFrame> {
        let now = self.elapsed_sec();
        let dt = (now - self.last_tick_sec).clamp(0.001, 0.1);
        self.last_tick_sec = now;

        if let Some(limit) = self.quit_after {
            if now >= limit {
                self.quit_requested = true;
            }
        }

        // Advance demo mode
        if let Some(demo) = &mut self.demo {
            demo.tick(dt, &mut self.state);
            self.dirty_overlays.insert(OverlayKind::Input);
        }

        self.state.update(dt);
        let snap = self.state.snapshot();
        let input_layout = self.current_input_layout();
        let input_anim_changed =
            self.animator.tick(dt as f32, &snap, &self.config, &input_layout);
        if self.config.show_input && input_anim_changed {
            self.dirty_overlays.insert(OverlayKind::Input);
        }

        // Active chase / recorder / moonwalk timers animate only when active (near-0% idle CPU!)
        if self.config.show_chase && self.chase.snapshot(now).running {
            if now - self.last_chase_redraw >= 0.05 {
                self.last_chase_redraw = now;
                self.dirty_overlays.insert(OverlayKind::Chase);
            }
        }
        if self.config.show_recording {
            if now - self.last_upload_scan >= 3.0 {
                self.last_upload_scan = now;
                let dir = default_dbd_video_dir().join("queue");
                let new_q = count_queued_uploads(&dir);
                if new_q != self.record_state.queued_uploads {
                    self.record_state.queued_uploads = new_q;
                    self.dirty_overlays.insert(OverlayKind::Record);
                }
            }
            let r_snap = self.record_state.snapshot(
                now,
                self.config.record_warn_minutes,
                self.config.record_idle_remind_sec,
                self.config.record_auto_audio,
            );
            let rec_animating = r_snap.running || r_snap.idle_pulsing || !r_snap.status.is_empty();
            if rec_animating && (now - self.last_record_redraw >= 0.12) {
                self.last_record_redraw = now;
                self.dirty_overlays.insert(OverlayKind::Record);
            } else if !rec_animating && self.last_record_active {
                self.dirty_overlays.insert(OverlayKind::Record);
            }
            self.last_record_active = rec_animating;
        }
        if self.config.show_moonwalk {
            if !self.demo_mode && self.moonwalk.tick(now) {
                self.dirty_overlays.insert(OverlayKind::Moonwalk);
            }
        }

        if self.diag_flash_until > 0.0 && now >= self.diag_flash_until {
            self.diag_flash_until = 0.0;
            self.settings_ui.diag_flash_note.clear();
            self.settings_dirty = true;
        }

        // Scheduled spawn-banner OCR probes (+0.9s / +2.0s / +3.3s / +4.8s / +6.2s)
        if !self.ocr_probe_deadlines.is_empty() && !self.ocr_in_flight && now >= self.ocr_probe_deadlines[0] {
            self.ocr_probe_deadlines.remove(0);
            self.trigger_ocr_now();
        }

        // Picker timeout check
        if self.map_state.picker_open && self.map_state.tick(now) {
            self.dirty_overlays.insert(OverlayKind::Map);
        }

        // Poll background API poller snapshots & PlatformInsights
        if let Some(poller) = &self.poller {
            let h = poller.snapshot();
            if h != self.history_snap {
                self.settings_ui
                    .set_history_status(h.status.clone(), h.has_token);
                self.history_snap = h;
                self.dirty_overlays.insert(OverlayKind::History);
                self.settings_dirty = true;
            }
            let s = poller.stats_snapshot();
            if s != self.stats_snap {
                self.stats_snap = s;
                self.dirty_overlays.insert(OverlayKind::Stats);
            }
            let ins = poller.insights_snapshot();
            if ins != self.insights_snap {
                self.insights_snap = ins;
                self.dirty_overlays.insert(OverlayKind::Map);
                if self.config.stats_show_matchups {
                    self.dirty_overlays.insert(OverlayKind::Stats);
                }
                self.maybe_enrich_pending_clip(now);
            }
        }

        // Render every visible & dirty overlay
        let mut frames = Vec::with_capacity(OverlayKind::ALL.len());
        let mon = self.active_monitor.clone();
        let mw_eval_t = if self.demo_mode { 100.0 } else { now };
        let mw_snap = if self.config.show_moonwalk {
            Some(self.moonwalk.snapshot(mw_eval_t))
        } else {
            None
        };

        for &kind in OverlayKind::ALL {
            let visible = match kind {
                OverlayKind::Input => self.config.show_input,
                OverlayKind::History => self.config.show_history,
                OverlayKind::Stats => self.config.show_stats,
                OverlayKind::Chase => self.config.show_chase,
                OverlayKind::Record => self.config.show_recording,
                OverlayKind::Map => self.config.show_map,
                OverlayKind::Moonwalk => {
                    self.config.show_moonwalk
                        && mw_snap.as_ref().map(|s| s.visible).unwrap_or(false)
                }
            };

            if !visible {
                frames.push(OverlayFrame {
                    kind,
                    visible: false,
                    x: mon.x,
                    y: mon.y,
                    local_x: 0,
                    local_y: 0,
                    output_name: mon.name.clone(),
                    width: 1,
                    height: 1,
                    bgra: Vec::new(),
                    pixels_dirty: false,
                });
                continue;
            }

            let dirty = self.dirty_overlays.remove(&kind);
            if !dirty {
                let (dw, dh) = self.last_dims.get(kind.id()).copied().unwrap_or((100, 50));
                let (ox, oy) = item_origin(&self.config, kind.id(), mon.width, mon.height, dw, dh);
                frames.push(OverlayFrame {
                    kind,
                    visible: true,
                    x: mon.x + ox,
                    y: mon.y + oy,
                    local_x: ox,
                    local_y: oy,
                    output_name: mon.name.clone(),
                    width: dw as u32,
                    height: dh as u32,
                    bgra: Vec::new(),
                    pixels_dirty: false,
                });
                continue;
            }

            let pm = match kind {
                OverlayKind::Input => {
                    let mut p = new_pixmap(input_layout.window_width(), input_layout.window_height());
                    render_input_overlay(
                        &mut p,
                        &mut self.text,
                        &snap,
                        &self.config,
                        &input_layout,
                        &self.animator,
                    );
                    p
                }
                OverlayKind::History => {
                    let eff = self.config.effective_scale(self.config.history_scale);
                    let lay = build_history_layout(
                        &self.history_snap.cells,
                        eff,
                        self.config.history_header,
                    );
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_history_overlay(
                        &mut p,
                        &mut self.text,
                        &self.history_snap,
                        &self.config,
                        &lay,
                    );
                    p
                }
                OverlayKind::Stats => {
                    let eff = self.config.effective_scale(self.config.stats_scale);
                    let lay = build_stats_layout_custom(
                        self.config.stats_show_overall,
                        self.config.stats_show_survivor,
                        self.config.stats_show_killer,
                        self.config.stats_show_session,
                        self.config.stats_show_recent_survivor,
                        self.config.stats_show_recent_killer,
                        self.config.stats_show_matchups,
                        eff,
                    );
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_stats_overlay_with_matchups(
                        &mut p,
                        &mut self.text,
                        &self.stats_snap,
                        &self.insights_snap.killer_matchups,
                        &self.config,
                        &lay,
                    );
                    p
                }
                OverlayKind::Chase => {
                    let c_snap = self.chase.snapshot(now);
                    let eff = self.config.effective_scale(self.config.chase_scale);
                    let lay = build_chase_layout(
                        c_snap.chases.len().min(self.config.chase_limit as usize),
                        eff,
                        self.config.chase_stats,
                    );
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_chase_overlay(&mut p, &mut self.text, &c_snap, &self.config, &lay);
                    p
                }
                OverlayKind::Record => {
                    let r_snap = self.record_state.snapshot(
                        now,
                        self.config.record_warn_minutes,
                        self.config.record_idle_remind_sec,
                        self.config.record_auto_audio,
                    );
                    let eff = self.config.effective_scale(self.config.record_scale);
                    let lay = build_record_layout(eff, r_snap.queued_uploads > 0);
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_record_overlay(&mut p, &mut self.text, &r_snap, &self.config, &lay);
                    p
                }
                OverlayKind::Map => {
                    let m_snap = self.map_state.snapshot(now);
                    let eff = self.config.effective_scale(self.config.map_scale);
                    let floor_count = m_snap
                        .variant
                        .as_ref()
                        .map(|v| v.floors.len().max(1))
                        .unwrap_or(1);
                    let lay = build_map_layout(
                        &m_snap.mode,
                        floor_count,
                        m_snap.picker_open,
                        eff,
                        m_snap.picker_items.len().max(1),
                        &self.config.map_display_mode,
                    );
                    let map_badge = m_snap.map_def.as_ref().and_then(|md| {
                        self.insights_snap
                            .lookup_map(&md.name, &md.slug, &md.aliases)
                            .map(|st| st.format_badge())
                    });
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_map_callout_overlay_with_stats(
                        &mut p,
                        &mut self.text,
                        &m_snap,
                        &self.config,
                        &lay,
                        map_badge.as_deref(),
                    );
                    p
                }
                OverlayKind::Moonwalk => {
                    let s = mw_snap.as_ref().unwrap();
                    let eff = self.config.effective_scale(self.config.moonwalk_scale);
                    let lay = build_moonwalk_layout(eff);
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_moonwalk_overlay(&mut p, &mut self.text, s, &self.config, &lay);
                    p
                }
            };

            let w = pm.width();
            let h = pm.height();
            self.last_dims.insert(kind.id(), (w as i32, h as i32));
            let (ox, oy) = item_origin(
                &self.config,
                kind.id(),
                mon.width,
                mon.height,
                w as i32,
                h as i32,
            );
            frames.push(OverlayFrame {
                kind,
                visible: true,
                x: mon.x + ox,
                y: mon.y + oy,
                local_x: ox,
                local_y: oy,
                output_name: mon.name.clone(),
                width: w,
                height: h,
                bgra: pixmap_to_bgra_premul(&pm),
                pixels_dirty: true,
            });
        }

        self.settings_ui.set_overlay_dims(self.last_dims.clone());
        frames
    }

    /// Render Settings UI into premultiplied BGRA if visible & dirty.
    pub fn render_settings_if_dirty(&mut self) -> Option<(u32, u32, Vec<u8>)> {
        if !self.settings_visible || !self.settings_dirty {
            return None;
        }
        self.settings_dirty = false;
        self.settings_ui.sync_from_config(&self.config);
        self.settings_ui.render(
            &mut self.settings_pixmap,
            &mut self.text,
            &self.config,
            Some(&self.catalog),
            Some(&self.map_state),
        );
        Some((
            self.settings_pixmap.width(),
            self.settings_pixmap.height(),
            pixmap_to_bgra_premul(&self.settings_pixmap),
        ))
    }
}

impl Drop for HudRuntime {
    fn drop(&mut self) {
        if let Some(p) = &self.poller {
            p.stop();
        }
    }
}

fn pick_monitor(
    monitors: &[MonitorInfo],
    preferred: &str,
    dbd_monitor: Option<&str>,
    active_name: &str,
) -> MonitorInfo {
    if !preferred.is_empty() {
        if let Some(m) = monitors.iter().find(|m| m.name == preferred) {
            return m.clone();
        }
    }
    if let Some(dbd) = dbd_monitor {
        if !dbd.is_empty() {
            if let Some(m) = monitors.iter().find(|m| m.name == dbd) {
                return m.clone();
            }
        }
    }
    if !active_name.is_empty() {
        if let Some(m) = monitors.iter().find(|m| m.name == active_name) {
            return m.clone();
        }
    }
    monitors
        .iter()
        .find(|m| m.is_primary)
        .or_else(|| monitors.first())
        .cloned()
        .unwrap_or_default()
}
