//! Unified OS-agnostic HUD live orchestrator driving all 6 overlays, Settings UI, hotkeys,
//! passive audio auto-recording, and passive spawn-banner OCR across Linux and Windows.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use et_core::chase::ChaseState;
use et_core::config::{
    load_config, resolve_default_config_path, save_config, Config, MAP_DISPLAY_MODES,
};
use et_core::demo::DemoSource;
use et_core::history::{
    demo_cells, demo_home_stats, HistoryPoller, HistorySnapshot, HomeStatsSnapshot,
};
use et_core::layout::{
    build_chase_layout, build_gamepad_layout, build_history_layout, build_layout,
    build_map_layout, build_record_layout, build_stats_layout, InputLayout,
};
use et_core::map_callout::{load_embedded_catalog, match_ocr_banner, MapCalloutState, MapCatalog};
use et_core::recorder::{count_queued_uploads, default_dbd_video_dir, AutoRecordEngine, RecordState};
use et_core::state::OverlayState;
use et_core::updater::{check_for_update, UpdateInfo};
use et_core::VERSION;
use et_render::canvas::{pixmap_to_bgra_premul, TextEngine};
use et_render::chase_record::{render_chase_overlay, render_record_overlay};
use et_render::history::{render_history_overlay, render_stats_overlay};
use et_render::input::{render_input_overlay, InputAnimator};
use et_render::map_callout::render_map_callout_overlay;
use et_render::new_pixmap;
use et_render::settings_canvas::{item_origin, WINDOW_HEIGHT, WINDOW_WIDTH};
use et_settings::events::SettingsAction;
use et_settings::SettingsUi;
use tiny_skia::Pixmap;

use crate::cli::CliArgs;
use crate::platform::{MonitorInfo, OverlayFrame, OverlayKind, PlatformEvent, PlatformSystem};

pub struct HudRuntime {
    pub config: Config,
    pub config_path: PathBuf,
    pub demo_mode: bool,
    pub settings_visible: bool,
    pub quit_requested: bool,
    pub start_window_drag_requested: bool,
    pub quit_after: Option<f64>,

    start_instant: Instant,
    last_tick_sec: f64,
    last_audio_sec: f64,
    state: OverlayState,
    animator: InputAnimator,
    chase: ChaseState,
    record_engine: AutoRecordEngine,
    record_state: RecordState,
    catalog: MapCatalog,
    map_state: MapCalloutState,
    demo: Option<DemoSource>,
    poller: Option<HistoryPoller>,
    history_snap: HistorySnapshot,
    stats_snap: HomeStatsSnapshot,
    text: TextEngine,
    pub settings_ui: SettingsUi,
    settings_pixmap: Pixmap,
    settings_dirty: bool,
    dirty_overlays: HashSet<OverlayKind>,
    last_dims: HashMap<&'static str, (i32, i32)>,
    last_upload_scan: f64,
    ocr_probe_deadlines: Vec<f64>,
    ocr_in_flight: bool,

    monitors: Vec<MonitorInfo>,
    active_monitor: MonitorInfo,
    system: Arc<dyn PlatformSystem>,
    event_tx: Sender<PlatformEvent>,

    settings_hk_sources: HashSet<String>,
    record_hk_sources: HashSet<String>,
    map_mode_hk_sources: HashSet<String>,
    update_info: Option<UpdateInfo>,
    update_checked: bool,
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

        let catalog = load_embedded_catalog();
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
        let active_monitor = pick_monitor(&monitors, &config.output, &active_name);

        let monitor_names: Vec<String> = monitors.iter().map(|m| m.name.clone()).collect();
        let mut settings_ui = SettingsUi::new(&config, monitor_names, system.is_linux());
        settings_ui.monitor_size = (active_monitor.width, active_monitor.height);

        let (token, keyring_avail) = system.read_token();
        settings_ui.keyring_available = keyring_avail;
        let has_token = !token.is_empty();
        settings_ui.has_saved_token = has_token;

        let (has_input, input_msg) = system.check_input_access();
        settings_ui.input_access.has_access = has_input;
        if !has_input && !input_msg.is_empty() {
            settings_ui.input_access.message = input_msg;
        }

        let (history_snap, stats_snap, poller) = if args.demo {
            let h = HistorySnapshot {
                cells: demo_cells(config.history_limit as usize, &config.history_role),
                status: "Demo mode".to_string(),
                has_token: true,
            };
            let s = demo_home_stats(&config.stats_period);
            settings_ui.set_history_status("Demo mode".to_string(), true);
            (h, s, None)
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
            settings_ui.set_history_status(h.status.clone(), has_token);
            (h, s, Some(p))
        };

        let mut chase = ChaseState::new();
        if args.demo {
            chase.seed_demo(0.0);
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

        let mut last_dims = HashMap::new();
        last_dims.insert("input", (240, 120));
        last_dims.insert("history", (160, 56));
        last_dims.insert("stats", (346, 152));
        last_dims.insert("chase", (240, 62));
        last_dims.insert("record", (180, 48));
        last_dims.insert("map", (244, 276));

        Self {
            config,
            config_path,
            demo_mode: args.demo,
            settings_visible: !args.no_settings,
            quit_requested: false,
            start_window_drag_requested: false,
            quit_after: args.quit_after,
            start_instant: Instant::now(),
            last_tick_sec: 0.0,
            last_audio_sec: 0.0,
            state: OverlayState::default(),
            animator: InputAnimator::new(),
            chase,
            record_engine,
            record_state,
            catalog,
            map_state,
            demo,
            poller,
            history_snap,
            stats_snap,
            text: TextEngine::new(),
            settings_ui,
            settings_pixmap: Pixmap::new(WINDOW_WIDTH, WINDOW_HEIGHT).expect("settings pixmap"),
            settings_dirty: true,
            dirty_overlays,
            last_dims,
            last_upload_scan: -10.0,
            ocr_probe_deadlines: Vec::new(),
            ocr_in_flight: false,
            monitors,
            active_monitor,
            system,
            event_tx,
            settings_hk_sources: HashSet::new(),
            record_hk_sources: HashSet::new(),
            map_mode_hk_sources: HashSet::new(),
            update_info: None,
            update_checked: false,
        }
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

    fn mark_all_dirty(&mut self) {
        for &k in OverlayKind::ALL {
            self.dirty_overlays.insert(k);
        }
        self.settings_dirty = true;
    }

    fn current_input_layout(&self) -> InputLayout {
        let eff_scale = self.config.effective_scale(self.config.scale);
        match self.config.input_mode.as_str() {
            "xbox" => InputLayout::Gamepad(build_gamepad_layout("xbox", eff_scale)),
            "playstation" => InputLayout::Gamepad(build_gamepad_layout("playstation", eff_scale)),
            _ => InputLayout::Kbm(build_layout(
                eff_scale,
                self.config.show_numbers,
                self.config.show_mouse,
                self.config.show_m4,
                self.config.show_m5,
                self.config.show_extra_keys,
            )),
        }
    }

    pub fn handle_event(&mut self, event: PlatformEvent) {
        let now = self.elapsed_sec();
        match event {
            PlatformEvent::Quit => {
                self.quit_requested = true;
            }
            PlatformEvent::ToggleSettings => {
                self.settings_visible = !self.settings_visible;
                self.settings_dirty = true;
            }
            PlatformEvent::Key {
                name,
                pressed,
                source,
            } => {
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
                self.dirty_overlays.insert(OverlayKind::Input);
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
                if pressed {
                    self.state.press_button(&name, &source);
                } else {
                    self.state.release_button(&name, &source);
                }
                self.dirty_overlays.insert(OverlayKind::Input);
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
                self.dirty_overlays.insert(OverlayKind::Input);
            }
            PlatformEvent::Hotkey {
                key,
                pressed,
                source,
            } => {
                self.handle_hotkey(&key, pressed, &source, now);
            }
            PlatformEvent::Numpad { key } => {
                let text_focused =
                    self.settings_visible && self.settings_ui.is_text_entry_focused();
                if self.config.show_map && !text_focused {
                    if let Some(act) = self.map_state.handle_numpad(&key, now) {
                        if act == "rescan" {
                            self.trigger_ocr_now();
                        }
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                }
            }
            PlatformEvent::PickerKey { key } => {
                let text_focused =
                    self.settings_visible && self.settings_ui.is_text_entry_focused();
                if self.config.show_map && self.map_state.picker_open && !text_focused {
                    if self.map_state.handle_picker_input(&key, now) {
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                }
            }
            PlatformEvent::AudioSample {
                dbd_running,
                level_db,
                steam_overlay_open,
            } => {
                let dt = (now - self.last_audio_sec).clamp(0.02, 2.0);
                self.last_audio_sec = now;
                let is_rec = self.system.is_recording();
                let cmd = self.record_engine.step(
                    level_db,
                    dt,
                    is_rec,
                    dbd_running,
                    steam_overlay_open,
                    &self.config.record_auto_start,
                );
                if self.config.record_auto_audio && self.config.show_recording {
                    if cmd == Some("start") && !is_rec {
                        if self
                            .system
                            .start_recording(self.config.record_min_seconds)
                            .is_ok()
                        {
                            self.record_state.mark_started(now);
                            self.dirty_overlays.insert(OverlayKind::Record);
                        }
                    } else if cmd == Some("stop") && is_rec {
                        let note = self
                            .system
                            .stop_recording(self.config.record_min_seconds)
                            .unwrap_or_default();
                        self.record_state.mark_stopped(now, &note);
                        self.dirty_overlays.insert(OverlayKind::Record);
                    }
                }
                if let Some(phase) = self.record_engine.pop_phase() {
                    if phase == "trial_spawn" && self.config.show_map && self.config.map_auto_detect
                    {
                        self.ocr_probe_deadlines = vec![now + 0.7, now + 1.8, now + 3.0];
                    } else if phase == "lobby_return" && self.config.show_map {
                        self.map_state.on_lobby_return();
                        self.dirty_overlays.insert(OverlayKind::Map);
                        self.settings_dirty = true;
                    }
                }
            }
            PlatformEvent::OcrBannerText { text } => {
                self.ocr_in_flight = false;
                if let Some(m) = match_ocr_banner(&text, &self.catalog) {
                    let map_name = self.catalog.realms[m.realm_idx].maps[m.map_idx].name.clone();
                    let realm_name = self.catalog.realms[m.realm_idx].short_name.clone();
                    self.map_state.apply_ocr_match(m);
                    self.ocr_probe_deadlines.clear();
                    self.settings_ui.map_status_note =
                        format!("Detected: {map_name} ({realm_name})");
                    self.dirty_overlays.insert(OverlayKind::Map);
                    self.settings_dirty = true;
                }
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

    fn handle_hotkey(&mut self, key: &str, pressed: bool, source: &str, now: f64) {
        let text_focused = self.settings_visible && self.settings_ui.is_text_entry_focused();

        // 1. Universal Settings toggle hotkey (default F8)
        if key == self.config.settings_hotkey {
            let was = !self.settings_hk_sources.is_empty();
            if pressed {
                self.settings_hk_sources.insert(source.to_string());
            } else {
                self.settings_hk_sources.remove(source);
            }
            if pressed && !was && !text_focused {
                self.settings_visible = !self.settings_visible;
                self.settings_dirty = true;
                if self.settings_visible && !self.update_checked {
                    self.update_checked = true;
                    self.start_update_check(false);
                }
            }
            return;
        }

        if text_focused {
            return;
        }

        // 2. Chase Stopwatch hotkeys (F6/F7/F10)
        if self.config.show_chase
            && self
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

        // 3. Manual Recorder toggle hotkey (F9)
        if self.config.show_recording && key == self.config.record_toggle_key {
            let was = !self.record_hk_sources.is_empty();
            if pressed {
                self.record_hk_sources.insert(source.to_string());
            } else {
                self.record_hk_sources.remove(source);
            }
            if pressed && !was {
                if self.system.is_recording() {
                    let note = self
                        .system
                        .stop_recording(self.config.record_min_seconds)
                        .unwrap_or_default();
                    self.record_state.mark_stopped(now, &note);
                    self.record_engine.on_manual_toggle(false);
                } else if self
                    .system
                    .start_recording(self.config.record_min_seconds)
                    .is_ok()
                {
                    self.record_state.mark_started(now);
                    self.record_engine.on_manual_toggle(true);
                }
                self.dirty_overlays.insert(OverlayKind::Record);
            }
        }

        // 4. Map Picker hotkey (F5)
        if self.config.show_map
            && self
                .map_state
                .handle_hotkey(key, pressed, source, &self.config.map_picker_key, now)
                .is_some()
        {
            self.dirty_overlays.insert(OverlayKind::Map);
        }

        // 5. Map Display Mode cycle hotkey (F4)
        if self.config.show_map && key == self.config.map_mode_cycle_key {
            let was = !self.map_mode_hk_sources.is_empty();
            if pressed {
                self.map_mode_hk_sources.insert(source.to_string());
            } else {
                self.map_mode_hk_sources.remove(source);
            }
            if pressed && !was {
                let idx = MAP_DISPLAY_MODES
                    .iter()
                    .position(|&m| m == self.config.map_display_mode)
                    .unwrap_or(0);
                let next = MAP_DISPLAY_MODES[(idx + 1) % MAP_DISPLAY_MODES.len()];
                self.config.map_display_mode = next.to_string();
                self.save_config_now();
                self.dirty_overlays.insert(OverlayKind::Map);
                self.settings_dirty = true;
            }
        }
    }

    fn apply_settings_action(&mut self, action: SettingsAction, _now: f64) {
        match action {
            SettingsAction::ConfigChanged(field) => {
                self.save_config_now();
                if field == "output" || field == "reset" {
                    let active_name = self.system.active_monitor_name();
                    self.active_monitor =
                        pick_monitor(&self.monitors, &self.config.output, &active_name);
                    self.settings_ui.monitor_size =
                        (self.active_monitor.width, self.active_monitor.height);
                }
                if field == "map_custom_variants" || field == "reset" {
                    self.map_state
                        .set_include_custom_variants(self.config.map_custom_variants);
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
                    self.settings_ui.update_banner.message = format!(
                        "Download latest release v{} from {}",
                        info.latest_version, info.release_url
                    );
                    self.settings_dirty = true;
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
            SettingsAction::StartWindowDrag => {
                self.start_window_drag_requested = true;
            }
            SettingsAction::HideWindow => {
                self.settings_visible = false;
                self.settings_dirty = true;
            }
            SettingsAction::QuitApp => {
                self.quit_requested = true;
            }
        }
    }

    fn start_update_check(&mut self, manual: bool) {
        self.settings_ui.update_banner.busy = true;
        self.settings_ui.update_banner.button_label = format!("v{VERSION} · Checking…");
        self.settings_dirty = true;
        let info = check_for_update(VERSION);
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
        let tx = self.event_tx.clone();
        thread::spawn(move || {
            let text = sys.capture_banner_ocr(&mon).unwrap_or_default();
            let _ = tx.send(PlatformEvent::OcrBannerText { text });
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
        self.animator.tick(dt as f32, &snap, &self.config, &input_layout);
        if self.config.show_input {
            self.dirty_overlays.insert(OverlayKind::Input);
        }

        // Active chase / recorder timers animate continuously
        if self.config.show_chase && self.chase.snapshot(now).running {
            self.dirty_overlays.insert(OverlayKind::Chase);
        }
        if self.config.show_recording {
            if now - self.last_upload_scan >= 3.0 {
                self.last_upload_scan = now;
                let dir = default_dbd_video_dir().join("queue");
                self.record_state.queued_uploads = count_queued_uploads(&dir);
            }
            self.dirty_overlays.insert(OverlayKind::Record);
        }

        // Scheduled spawn-banner OCR probes (+0.7s / +1.8s / +3.0s)
        if !self.ocr_probe_deadlines.is_empty() && !self.ocr_in_flight && now >= self.ocr_probe_deadlines[0] {
            self.ocr_probe_deadlines.remove(0);
            self.trigger_ocr_now();
        }

        // Picker timeout check
        if self.map_state.picker_open && self.map_state.tick(now) {
            self.dirty_overlays.insert(OverlayKind::Map);
        }

        // Poll background API poller snapshots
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
        }

        // Render every visible & dirty overlay
        let mut frames = Vec::with_capacity(OverlayKind::ALL.len());
        let mon = self.active_monitor.clone();

        for &kind in OverlayKind::ALL {
            let visible = match kind {
                OverlayKind::Input => self.config.show_input,
                OverlayKind::History => self.config.show_history,
                OverlayKind::Stats => self.config.show_stats,
                OverlayKind::Chase => self.config.show_chase,
                OverlayKind::Record => self.config.show_recording,
                OverlayKind::Map => self.config.show_map,
            };

            if !visible {
                frames.push(OverlayFrame {
                    kind,
                    visible: false,
                    x: mon.x,
                    y: mon.y,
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
                    let lay = build_stats_layout(
                        self.config.stats_show_overall,
                        self.config.stats_show_survivor,
                        self.config.stats_show_killer,
                        self.config.stats_show_session,
                        self.config.stats_show_recent_roles,
                        eff,
                    );
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_stats_overlay(
                        &mut p,
                        &mut self.text,
                        &self.stats_snap,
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
                    let mut p = new_pixmap(lay.window_width, lay.window_height);
                    render_map_callout_overlay(&mut p, &mut self.text, &m_snap, &self.config, &lay);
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

fn pick_monitor(monitors: &[MonitorInfo], preferred: &str, active_name: &str) -> MonitorInfo {
    if !preferred.is_empty() {
        if let Some(m) = monitors.iter().find(|m| m.name == preferred) {
            return m.clone();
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
