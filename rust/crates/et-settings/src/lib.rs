//! Pure-Rust 0 px Seamless Tiling Obsidian Settings UI (`1140 × 760`) built directly on `et-render`.
//!
//! Renders pixel-identically on Linux (Wayland `xdg_toplevel` / X11) and Windows (`CreateWindowExW` +
//! `StretchDIBits`) with zero GTK, tkinter, or GPU dependencies, and is 100% headlessly testable.

pub mod events;
pub mod widgets;

use std::collections::HashMap;

use et_core::colors::{
    is_valid_hex, parse_hex_default, ET_AMBER, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG,
    ET_GOOD, ET_PANEL, ET_PANEL_2, ET_PANEL_HI, ET_SURVIVOR, ET_TEXT, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_core::config::{
    format_hotkey_label, is_valid_hotkey, normalize_key_bindings, Config, BINDABLE_KEYS,
    INPUT_MODES, MAP_DISPLAY_MODES, REBINDABLE_SLOTS,
};
use et_core::history::{HISTORY_ROLES, PALETTES, STATS_PERIODS};
use et_core::map_callout::{MapCalloutState, MapCatalog};
use et_core::position::{anchor_origin, origin_to_ratios};
use et_core::recorder::AUTO_START_MODES;
use et_core::VERSION;
use et_render::canvas::{Canvas, TextAlign, TextEngine};
use et_render::settings_canvas::{
    canvas_box_for_item, compute_canvas_drag_ratios, compute_canvas_resize_scale,
    draw_monitor_canvas_ext, estimate_overlay_dims, get_item_scale, hit_test_canvas_item,
    hit_test_canvas_resize_handle, hit_test_canvas_snap, item_enabled, item_origin,
    set_item_ratios, set_item_scale, OVERLAY_ITEMS, SNAP_EDGE_MARGIN_PX, SWATCHES, WINDOW_HEIGHT,
    WINDOW_WIDTH,
};
use et_render::sigil::draw_hud_sigil;
use tiny_skia::Pixmap;

use crate::events::{
    InputAccessState, Modifiers, SettingsAction, SettingsTab, UiEvent, UiKey, UpdateBannerState,
};
use crate::widgets::{
    draw_button, draw_dropdown_box, draw_live_pill, draw_popup_menu, draw_slider,
    draw_space_header, draw_switch, draw_text_entry, ButtonStyle, Rect, ET_ACTIVE_BG, ET_DANGER_BG,
    ET_TOPBAR_BG,
};

pub const SIDEBAR_WIDTH: f32 = 176.0;

pub const PALETTE_LABELS: &[&str] = &[
    "Entity Tracker (Green / Red)",
    "Monochrome",
    "Colour-blind (Blue / Orange)",
];

pub const AUTO_START_LABELS: &[&str] = &[
    "Pre-trial lobby (includes chat & offerings)",
    "Trial loading screen (before camera pan)",
];

pub const MAP_DISPLAY_LABELS: &[&str] = &[
    "Box (Full card & legend)",
    "Map + Clock (Frameless)",
    "Minimal (Schematic only)",
    "Zen (Main & Shack only)",
];

pub const INPUT_MODE_LABELS: &[&str] = &[
    "Keyboard & Mouse",
    "Xbox Controller",
    "PlayStation Controller",
];

pub const HISTORY_ROLE_LABELS: &[&str] = &[
    "All trials (Survivor + Killer)",
    "Survivor only",
    "Killer only",
];

pub const STATS_PERIOD_LABELS: &[&str] = &[
    "All time",
    "Today",
    "This week",
    "Last week",
    "This month",
];

/// Every configurable global & callout hotkey exposed in the Controls tab.
pub const ALL_HOTKEY_FIELDS: &[&str] = &[
    "settings_hotkey",
    "quit_hotkey",
    "record_toggle_key",
    "highlight_bookmark_key",
    "chase_toggle_key",
    "chase_cancel_key",
    "chase_reset_key",
    "map_picker_key",
    "map_picker_alt_key",
    "map_mode_cycle_key",
    "map_hide_key",
    "map_flip_key",
    "map_rescan_key",
    "map_idle_key",
    "map_prev_realm_key",
    "map_next_realm_key",
    "map_prev_map_key",
    "map_next_map_key",
    "map_prev_variant_key",
    "map_next_variant_key",
];

const OVERLAY_TOGGLES: &[(&str, &str)] = &[
    ("input", "show_input"),
    ("history", "show_history"),
    ("stats", "show_stats"),
    ("chase", "show_chase"),
    ("record", "show_recording"),
    ("map", "show_map"),
    ("moonwalk", "show_moonwalk"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum TextFieldId {
    AccentHex,
    ApiToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DropdownId {
    Monitor,
    AutoStartMode,
    InputMode,
    KeybindSlot(String),
    HistoryRole,
    HistoryPalette,
    StatsPeriod,
    MapDisplayMode,
    MapRealm,
    MapName,
    MapVariant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderId {
    MasterScale,
    ItemScale(usize),
    ItemAlpha(usize),
    RecordMinMinutes,
    RecordWarnMinutes,
    RecordIdleSeconds,
    PanelAlpha,
    ChaseLimit,
    MoonwalkTargetMs,
    HistoryLimit,
    MapAlpha,
    MapClockAlpha,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitId {
    TopbarDrag,
    CloseBtn,
    Tab(SettingsTab),
    OpenControlsTab,
    JumpLayoutItem(&'static str),
    UpdateCheckBtn,
    UpdateApplyBtn,
    GrantInputAccessBtn,
    Canvas,
    SelectItem(&'static str),
    CenterSelectedBtn,
    ResetSelectedPosBtn,
    Switch(&'static str),
    Slider(SliderId),
    Dropdown(DropdownId),
    TextField(TextFieldId),
    TokenPasteBtn,
    TokenPeekBtn,
    TokenSaveBtn,
    TokenClearBtn,
    MasterResetBtn,
    EqualizeScalesBtn,
    Swatch(usize),
    ResetKeybindsBtn,
    ClearChasesBtn,
    ResetMoonwalkBtn,
    MapFlipBtn,
    MapIdleBtn,
    MapRescanBtn,
    SyncCatalogBtn,
    BindHotkey(&'static str),
    ClearHotkey(&'static str),
    ResetAllHotkeysBtn,
    CopyDiagnosticsBtn,
    ResetDefaultsBtn,
    QuitBtn,
    DoneBtn,
}

#[derive(Debug, Clone)]
struct HitRegion {
    rect: Rect,
    id: HitId,
    in_scroll_body: bool,
}

#[derive(Debug, Clone)]
struct OpenPopup {
    id: DropdownId,
    rect: Rect,
    items: Vec<String>,
    selected_idx: usize,
    scroll_offset: usize,
    visible_rows: usize,
    row_h: f32,
}

#[derive(Debug, Clone)]
struct ResizeDragState {
    item_id: &'static str,
    scale_all: bool,
    start_mouse: (f32, f32),
    start_box: (f64, f64),
    start_scale: f64,
}

pub struct SettingsUi {
    pub width: u32,
    pub height: u32,
    pub active_tab: SettingsTab,
    pub selected_item: &'static str,
    pub monitor_size: (i32, i32),
    pub active_monitor_name: String,
    pub monitor_names: Vec<String>,
    pub overlay_dims: HashMap<&'static str, (i32, i32)>,
    pub has_saved_token: bool,
    pub keyring_available: bool,
    pub history_status: String,
    pub map_status_note: String,
    pub record_status_note: String,
    pub diag_flash_note: String,
    pub update_banner: UpdateBannerState,
    pub input_access: InputAccessState,
    pub is_linux: bool,

    // Interactive widget state
    scroll_y: [f32; 8],
    pub max_scroll_y: f32,
    body_rect: Rect,
    canvas_rect: Rect,
    hover_pos: Option<(f32, f32)>,
    hover_canvas_item: Option<&'static str>,
    hover_canvas_snap: Option<&'static str>,
    hover_canvas_resize: Option<&'static str>,
    drag_canvas_item: Option<&'static str>,
    drag_canvas_start_mouse: (f32, f32),
    drag_canvas_start_origin: (f64, f64),
    resize_drag: Option<ResizeDragState>,
    dragging_slider: Option<(SliderId, Rect)>,
    open_popup: Option<OpenPopup>,
    focused_field: Option<TextFieldId>,
    listening_hotkey: Option<&'static str>,
    hex_buffer: String,
    token_buffer: String,
    token_masked: bool,
    hit_regions: Vec<HitRegion>,
    map_variant_indices: Vec<usize>,
}

impl SettingsUi {
    pub fn new(config: &Config, monitor_names: Vec<String>, is_linux: bool) -> Self {
        let overlay_dims = estimate_overlay_dims(config);
        let active_monitor_name = if config.output.is_empty() {
            monitor_names
                .first()
                .cloned()
                .unwrap_or_else(|| "Primary".to_string())
        } else {
            config.output.clone()
        };

        Self {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
            active_tab: SettingsTab::Layout,
            selected_item: "input",
            monitor_size: (2560, 1440),
            active_monitor_name,
            monitor_names,
            overlay_dims,
            has_saved_token: false,
            keyring_available: true,
            history_status: String::new(),
            map_status_note: String::new(),
            record_status_note: String::new(),
            diag_flash_note: String::new(),
            update_banner: UpdateBannerState {
                busy: false,
                button_label: format!("v{VERSION} · Updates"),
                visible: false,
                message: String::new(),
                can_apply: false,
                apply_label: "Update & Restart".to_string(),
            },
            input_access: InputAccessState::default(),
            is_linux,
            scroll_y: [0.0; 8],
            max_scroll_y: 0.0,
            body_rect: Rect::new(
                SIDEBAR_WIDTH,
                44.0,
                WINDOW_WIDTH as f32 - SIDEBAR_WIDTH,
                WINDOW_HEIGHT as f32 - 88.0,
            ),
            canvas_rect: Rect::default(),
            hover_pos: None,
            hover_canvas_item: None,
            hover_canvas_snap: None,
            hover_canvas_resize: None,
            drag_canvas_item: None,
            drag_canvas_start_mouse: (0.0, 0.0),
            drag_canvas_start_origin: (0.0, 0.0),
            resize_drag: None,
            dragging_slider: None,
            open_popup: None,
            focused_field: None,
            listening_hotkey: None,
            hex_buffer: config.accent.clone(),
            token_buffer: String::new(),
            token_masked: true,
            hit_regions: Vec::new(),
            map_variant_indices: vec![0],
        }
    }

    pub fn is_text_entry_focused(&self) -> bool {
        self.focused_field.is_some()
    }

    pub fn is_capturing_hotkey(&self) -> bool {
        self.listening_hotkey.is_some()
    }

    pub fn cancel_hotkey_capture(&mut self) {
        self.listening_hotkey = None;
    }

    /// Capture a passive OS key token while the user is rebinding a control in the Controls tab.
    pub fn capture_hotkey_token(
        &mut self,
        token: &str,
        config: &mut Config,
    ) -> Vec<SettingsAction> {
        let mut actions = Vec::new();
        let Some(field) = self.listening_hotkey else {
            return actions;
        };
        let norm = token.trim().to_uppercase();
        if norm == "ESC" || norm == "ESCAPE" {
            self.listening_hotkey = None;
            return actions;
        }
        if !norm.is_empty() && is_valid_hotkey(&norm) && config.set_hotkey_field(field, &norm) {
            self.listening_hotkey = None;
            actions.push(SettingsAction::ConfigChanged(field.to_string()));
        }
        actions
    }

    pub fn sync_from_config(&mut self, config: &Config) {
        if self.focused_field != Some(TextFieldId::AccentHex) {
            self.hex_buffer = config.accent.clone();
        }
    }

    pub fn set_history_status(&mut self, status: String, has_token: bool) {
        self.history_status = status;
        self.has_saved_token = has_token;
    }

    pub fn set_overlay_dims(&mut self, dims: HashMap<&'static str, (i32, i32)>) {
        for (k, v) in dims {
            if v.0 > 0 && v.1 > 0 {
                self.overlay_dims.insert(k, v);
            }
        }
    }

    pub fn set_active_monitor_info(&mut self, name: String, width: i32, height: i32) {
        self.active_monitor_name = name;
        self.monitor_size = (width.max(320), height.max(240));
    }

    fn tab_idx(tab: SettingsTab) -> usize {
        match tab {
            SettingsTab::Layout => 0,
            SettingsTab::Input => 1,
            SettingsTab::Moonwalk => 2,
            SettingsTab::History => 3,
            SettingsTab::Chase => 4,
            SettingsTab::Recording => 5,
            SettingsTab::Maps => 6,
            SettingsTab::Controls => 7,
        }
    }

    fn monitor_labels(&self, config: &Config) -> Vec<String> {
        let mut labels = vec!["Auto (DBD / Active)".to_string()];
        for name in &self.monitor_names {
            if !labels.contains(name) {
                labels.push(name.clone());
            }
        }
        if !config.output.is_empty() && !labels.contains(&config.output) {
            labels.push(config.output.clone());
        }
        labels
    }

    fn current_dropdown_options(
        &self,
        id: &DropdownId,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
    ) -> (Vec<String>, usize) {
        match id {
            DropdownId::Monitor => {
                let labels = self.monitor_labels(config);
                let sel = if config.output.is_empty() {
                    0
                } else {
                    labels.iter().position(|l| l == &config.output).unwrap_or(0)
                };
                (labels, sel)
            }
            DropdownId::AutoStartMode => (
                AUTO_START_LABELS.iter().map(|s| s.to_string()).collect(),
                AUTO_START_MODES
                    .iter()
                    .position(|&m| m == config.record_auto_start)
                    .unwrap_or(0),
            ),
            DropdownId::InputMode => (
                INPUT_MODE_LABELS.iter().map(|s| s.to_string()).collect(),
                INPUT_MODES
                    .iter()
                    .position(|&m| m == config.input_mode)
                    .unwrap_or(0),
            ),
            DropdownId::KeybindSlot(slot) => {
                let bound = config.bound_key(slot);
                (
                    BINDABLE_KEYS.iter().map(|s| s.to_string()).collect(),
                    BINDABLE_KEYS.iter().position(|&k| k == bound).unwrap_or(0),
                )
            }
            DropdownId::HistoryRole => (
                HISTORY_ROLE_LABELS.iter().map(|s| s.to_string()).collect(),
                HISTORY_ROLES
                    .iter()
                    .position(|&r| r == config.history_role)
                    .unwrap_or(0),
            ),
            DropdownId::HistoryPalette => (
                PALETTE_LABELS.iter().map(|s| s.to_string()).collect(),
                PALETTES
                    .iter()
                    .position(|&p| p == config.history_palette)
                    .unwrap_or(0),
            ),
            DropdownId::StatsPeriod => (
                STATS_PERIOD_LABELS.iter().map(|s| s.to_string()).collect(),
                STATS_PERIODS
                    .iter()
                    .position(|&p| p == config.stats_period)
                    .unwrap_or(0),
            ),
            DropdownId::MapDisplayMode => (
                MAP_DISPLAY_LABELS.iter().map(|s| s.to_string()).collect(),
                MAP_DISPLAY_MODES
                    .iter()
                    .position(|&m| m == config.map_display_mode)
                    .unwrap_or(0),
            ),
            DropdownId::MapRealm => {
                if let Some(cat) = catalog {
                    if !cat.realms.is_empty() {
                        let sel = map_state
                            .map(|st| st.realm_idx.min(cat.realms.len() - 1))
                            .unwrap_or(0);
                        return (cat.realms.iter().map(|r| r.name.clone()).collect(), sel);
                    }
                }
                (vec!["No realms loaded".to_string()], 0)
            }
            DropdownId::MapName => {
                if let Some(cat) = catalog {
                    if !cat.realms.is_empty() {
                        let r_idx = map_state
                            .map(|st| st.realm_idx.min(cat.realms.len() - 1))
                            .unwrap_or(0);
                        let realm = &cat.realms[r_idx];
                        let sel = map_state
                            .map(|st| st.map_idx.min(realm.maps.len().saturating_sub(1)))
                            .unwrap_or(0);
                        return (realm.maps.iter().map(|m| m.name.clone()).collect(), sel);
                    }
                }
                (vec!["—".to_string()], 0)
            }
            DropdownId::MapVariant => {
                if let Some(cat) = catalog {
                    if !cat.realms.is_empty() {
                        let r_idx = map_state
                            .map(|st| st.realm_idx.min(cat.realms.len() - 1))
                            .unwrap_or(0);
                        let realm = &cat.realms[r_idx];
                        let m_idx = map_state
                            .map(|st| st.map_idx.min(realm.maps.len().saturating_sub(1)))
                            .unwrap_or(0);
                        let map_def = &realm.maps[m_idx];
                        let allowed: Vec<usize> = if config.map_custom_variants {
                            (0..map_def.variants.len()).collect()
                        } else {
                            let std_only: Vec<usize> = map_def
                                .variants
                                .iter()
                                .enumerate()
                                .filter(|(_, v)| v.pool == "standard")
                                .map(|(i, _)| i)
                                .collect();
                            if std_only.is_empty() {
                                vec![0]
                            } else {
                                std_only
                            }
                        };
                        let labels: Vec<String> = allowed
                            .iter()
                            .map(|&i| {
                                let v = &map_def.variants[i];
                                format!("{} · {} ({})", v.label, v.title, v.pool)
                            })
                            .collect();
                        let cur_v = map_state.map(|st| st.variant_idx).unwrap_or(0);
                        let sel = allowed.iter().position(|&i| i == cur_v).unwrap_or(0);
                        return (labels, sel);
                    }
                }
                (vec!["I".to_string()], 0)
            }
        }
    }

    fn apply_dropdown_selection(
        &mut self,
        id: &DropdownId,
        sel: usize,
        config: &mut Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&mut MapCalloutState>,
        actions: &mut Vec<SettingsAction>,
    ) {
        match id {
            DropdownId::Monitor => {
                let labels = self.monitor_labels(config);
                if sel < labels.len() {
                    config.output = if sel == 0 {
                        String::new()
                    } else {
                        labels[sel].clone()
                    };
                    actions.push(SettingsAction::ConfigChanged("output".to_string()));
                }
            }
            DropdownId::AutoStartMode => {
                if let Some(&m) = AUTO_START_MODES.get(sel) {
                    config.record_auto_start = m.to_string();
                    actions.push(SettingsAction::ConfigChanged(
                        "record_auto_start".to_string(),
                    ));
                }
            }
            DropdownId::InputMode => {
                if let Some(&m) = INPUT_MODES.get(sel) {
                    config.input_mode = m.to_string();
                    self.overlay_dims = estimate_overlay_dims(config);
                    actions.push(SettingsAction::ConfigChanged("input_mode".to_string()));
                }
            }
            DropdownId::KeybindSlot(slot) => {
                if let Some(&target) = BINDABLE_KEYS.get(sel) {
                    let mut map = config.key_bindings.clone();
                    if target == slot {
                        map.remove(slot);
                    } else {
                        map.insert(slot.clone(), target.to_string());
                    }
                    config.key_bindings = normalize_key_bindings(&map);
                    actions.push(SettingsAction::ConfigChanged("key_bindings".to_string()));
                }
            }
            DropdownId::HistoryRole => {
                if let Some(&r) = HISTORY_ROLES.get(sel) {
                    config.history_role = r.to_string();
                    actions.push(SettingsAction::ConfigChanged("history_role".to_string()));
                }
            }
            DropdownId::HistoryPalette => {
                if let Some(&p) = PALETTES.get(sel) {
                    config.history_palette = p.to_string();
                    actions.push(SettingsAction::ConfigChanged("history_palette".to_string()));
                }
            }
            DropdownId::StatsPeriod => {
                if let Some(&p) = STATS_PERIODS.get(sel) {
                    config.stats_period = p.to_string();
                    actions.push(SettingsAction::ConfigChanged("stats_period".to_string()));
                }
            }
            DropdownId::MapDisplayMode => {
                if let Some(&m) = MAP_DISPLAY_MODES.get(sel) {
                    config.map_display_mode = m.to_string();
                    self.overlay_dims = estimate_overlay_dims(config);
                    actions.push(SettingsAction::ConfigChanged(
                        "map_display_mode".to_string(),
                    ));
                }
            }
            DropdownId::MapRealm => {
                if let (Some(cat), Some(st)) = (catalog, map_state) {
                    if sel < cat.realms.len() {
                        st.select_map(sel, 0, 0, false);
                        Self::enable_map_if_needed(config, actions);
                        self.map_status_note.clear();
                        actions.push(SettingsAction::MapAction("override".to_string()));
                    }
                }
            }
            DropdownId::MapName => {
                if let (Some(cat), Some(st)) = (catalog, map_state) {
                    let r_idx = st.realm_idx.min(cat.realms.len().saturating_sub(1));
                    if sel < cat.realms[r_idx].maps.len() {
                        st.select_map(r_idx, sel, 0, false);
                        Self::enable_map_if_needed(config, actions);
                        self.map_status_note.clear();
                        actions.push(SettingsAction::MapAction("override".to_string()));
                    }
                }
            }
            DropdownId::MapVariant => {
                if let Some(st) = map_state {
                    if let Some(&v_idx) = self.map_variant_indices.get(sel) {
                        let r_idx = st.realm_idx;
                        let m_idx = st.map_idx;
                        st.select_map(r_idx, m_idx, v_idx, false);
                        Self::enable_map_if_needed(config, actions);
                        self.map_status_note.clear();
                        actions.push(SettingsAction::MapAction("override".to_string()));
                    }
                }
            }
        }
    }

    fn enable_map_if_needed(config: &mut Config, actions: &mut Vec<SettingsAction>) {
        if !config.show_map {
            config.show_map = true;
            actions.push(SettingsAction::ConfigChanged("show_map".to_string()));
        }
    }

    fn update_slider_from_x(
        &mut self,
        slider: SliderId,
        rect: Rect,
        px: f32,
        config: &mut Config,
        actions: &mut Vec<SettingsAction>,
    ) {
        let value_col_w = 46.0_f32;
        let bar_w = (rect.w - value_col_w - 8.0).max(40.0);
        let frac = ((px - rect.x) / bar_w).clamp(0.0, 1.0) as f64;
        match slider {
            SliderId::MasterScale => {
                let raw = 0.6 + frac * 1.4;
                let stepped = ((raw / 0.05).round() * 0.05).clamp(0.6, 2.0);
                let rounded = (stepped * 100.0).round() / 100.0;
                if (config.master_scale - rounded).abs() > 1e-4 {
                    config.master_scale = rounded;
                    self.overlay_dims = estimate_overlay_dims(config);
                    actions.push(SettingsAction::ConfigChanged("master_scale".to_string()));
                }
            }
            SliderId::ItemScale(idx) => {
                if let Some(&(item_id, _, _)) = OVERLAY_ITEMS.get(idx) {
                    self.selected_item = item_id;
                    let raw = 0.6 + frac * 1.4;
                    let stepped = ((raw / 0.05).round() * 0.05).clamp(0.6, 2.0);
                    let rounded = (stepped * 100.0).round() / 100.0;
                    if (get_item_scale(config, item_id) - rounded).abs() > 1e-4 {
                        let field = set_item_scale(config, item_id, rounded);
                        self.overlay_dims = estimate_overlay_dims(config);
                        actions.push(SettingsAction::ConfigChanged(field.to_string()));
                    }
                }
            }
            SliderId::ItemAlpha(idx) => {
                if let Some(&(item_id, _, _)) = OVERLAY_ITEMS.get(idx) {
                    self.selected_item = item_id;
                    let pct = (frac * 100.0).round().clamp(0.0, 100.0);
                    let val = (pct / 100.0 * 100.0).round() / 100.0;
                    if (config.effective_alpha(item_id) - val).abs() > 1e-4 {
                        let field = config.set_item_alpha(item_id, val);
                        actions.push(SettingsAction::ConfigChanged(field.to_string()));
                    }
                }
            }
            SliderId::RecordMinMinutes => {
                let raw = frac * 10.0;
                let stepped = ((raw / 0.5).round() * 0.5).clamp(0.0, 10.0);
                let sec = (stepped * 60.0).round() as i32;
                if config.record_min_seconds != sec {
                    config.record_min_seconds = sec;
                    actions.push(SettingsAction::ConfigChanged(
                        "record_min_seconds".to_string(),
                    ));
                }
            }
            SliderId::RecordWarnMinutes => {
                let val = (1.0 + frac * 29.0).round().clamp(1.0, 30.0) as i32;
                if config.record_warn_minutes != val {
                    config.record_warn_minutes = val;
                    actions.push(SettingsAction::ConfigChanged(
                        "record_warn_minutes".to_string(),
                    ));
                }
            }
            SliderId::RecordIdleSeconds => {
                let raw = 15.0 + frac * 585.0;
                let val = (((raw / 15.0).round() * 15.0).clamp(15.0, 600.0)) as i32;
                if config.record_idle_remind_sec != val {
                    config.record_idle_remind_sec = val;
                    actions.push(SettingsAction::ConfigChanged(
                        "record_idle_remind_sec".to_string(),
                    ));
                }
            }
            SliderId::PanelAlpha => {
                let pct = (frac * 100.0).round().clamp(0.0, 100.0);
                let val = (pct / 100.0 * 100.0).round() / 100.0;
                if (config.panel_alpha - val).abs() > 1e-4
                    || config.input_alpha.is_some()
                    || config.history_alpha.is_some()
                    || config.stats_alpha.is_some()
                    || config.chase_alpha.is_some()
                    || config.record_alpha.is_some()
                    || config.moonwalk_alpha.is_some()
                {
                    config.panel_alpha = val;
                    config.clear_per_item_alphas();
                    actions.push(SettingsAction::ConfigChanged("panel_alpha".to_string()));
                }
            }
            SliderId::ChaseLimit => {
                let val = (1.0 + frac * 14.0).round().clamp(1.0, 15.0) as i32;
                if config.chase_limit != val {
                    config.chase_limit = val;
                    self.overlay_dims = estimate_overlay_dims(config);
                    actions.push(SettingsAction::ConfigChanged("chase_limit".to_string()));
                }
            }
            SliderId::MoonwalkTargetMs => {
                let min_v = et_core::moonwalk::MIN_MOONWALK_TARGET_MS as f64;
                let max_v = et_core::moonwalk::MAX_MOONWALK_TARGET_MS as f64;
                let raw = min_v + frac * (max_v - min_v);
                let val = (((raw / 5.0).round() * 5.0).clamp(min_v, max_v)) as i32;
                if config.moonwalk_target_ms != val {
                    config.moonwalk_target_ms = val;
                    actions.push(SettingsAction::ConfigChanged(
                        "moonwalk_target_ms".to_string(),
                    ));
                }
            }
            SliderId::HistoryLimit => {
                let val = (5.0 + frac * 40.0).round().clamp(5.0, 45.0) as i32;
                if config.history_limit != val {
                    config.history_limit = val;
                    self.overlay_dims = estimate_overlay_dims(config);
                    actions.push(SettingsAction::ConfigChanged("history_limit".to_string()));
                }
            }
            SliderId::MapAlpha => {
                let pct = (frac * 100.0).round().clamp(0.0, 100.0);
                let val = (pct / 100.0 * 100.0).round() / 100.0;
                if (config.map_alpha - val).abs() > 1e-4 {
                    config.map_alpha = val;
                    actions.push(SettingsAction::ConfigChanged("map_alpha".to_string()));
                }
            }
            SliderId::MapClockAlpha => {
                let pct = (frac * 100.0).round().clamp(0.0, 100.0);
                let val = (pct / 100.0 * 100.0).round() / 100.0;
                if (config.map_clock_alpha - val).abs() > 1e-4 {
                    config.map_clock_alpha = val;
                    actions.push(SettingsAction::ConfigChanged("map_clock_alpha".to_string()));
                }
            }
        }
    }

    fn toggle_switch_field(field: &str, config: &mut Config) -> bool {
        match field {
            "show_input" => {
                config.show_input = !config.show_input;
                true
            }
            "show_history" => {
                config.show_history = !config.show_history;
                true
            }
            "show_stats" => {
                config.show_stats = !config.show_stats;
                true
            }
            "show_chase" => {
                config.show_chase = !config.show_chase;
                true
            }
            "show_recording" => {
                config.show_recording = !config.show_recording;
                true
            }
            "show_map" => {
                config.show_map = !config.show_map;
                true
            }
            "show_moonwalk" => {
                config.show_moonwalk = !config.show_moonwalk;
                true
            }
            "moonwalk_auto_hide" => {
                config.moonwalk_auto_hide = !config.moonwalk_auto_hide;
                true
            }
            "moonwalk_only_with_s" => {
                config.moonwalk_only_with_s = !config.moonwalk_only_with_s;
                true
            }
            "record_auto_audio" => {
                config.record_auto_audio = !config.record_auto_audio;
                true
            }
            "record_auto_tag_clips" => {
                config.record_auto_tag_clips = !config.record_auto_tag_clips;
                true
            }
            "show_numbers" => {
                config.show_numbers = !config.show_numbers;
                true
            }
            "show_extra_keys" => {
                config.show_extra_keys = !config.show_extra_keys;
                true
            }
            "show_mouse" => {
                config.show_mouse = !config.show_mouse;
                true
            }
            "show_mouse_buttons" => {
                config.show_mouse_buttons = !config.show_mouse_buttons;
                true
            }
            "show_scroll" => {
                config.show_scroll = !config.show_scroll;
                true
            }
            "show_m4" => {
                config.show_m4 = !config.show_m4;
                true
            }
            "show_m5" => {
                config.show_m5 = !config.show_m5;
                true
            }
            "chase_stats" => {
                config.chase_stats = !config.chase_stats;
                true
            }
            "history_header" => {
                config.history_header = !config.history_header;
                true
            }
            "stats_show_overall" => {
                config.stats_show_overall = !config.stats_show_overall;
                true
            }
            "stats_show_survivor" => {
                config.stats_show_survivor = !config.stats_show_survivor;
                true
            }
            "stats_show_killer" => {
                config.stats_show_killer = !config.stats_show_killer;
                true
            }
            "stats_show_recent_roles" => {
                config.stats_show_recent_roles = !config.stats_show_recent_roles;
                config.stats_show_recent_survivor = config.stats_show_recent_roles;
                config.stats_show_recent_killer = config.stats_show_recent_roles;
                true
            }
            "stats_show_recent_survivor" => {
                config.stats_show_recent_survivor = !config.stats_show_recent_survivor;
                config.stats_show_recent_roles =
                    config.stats_show_recent_survivor || config.stats_show_recent_killer;
                true
            }
            "stats_show_recent_killer" => {
                config.stats_show_recent_killer = !config.stats_show_recent_killer;
                config.stats_show_recent_roles =
                    config.stats_show_recent_survivor || config.stats_show_recent_killer;
                true
            }
            "stats_show_session" => {
                config.stats_show_session = !config.stats_show_session;
                true
            }
            "stats_show_matchups" => {
                config.stats_show_matchups = !config.stats_show_matchups;
                true
            }
            "map_auto_detect" => {
                config.map_auto_detect = !config.map_auto_detect;
                true
            }
            "map_custom_variants" => {
                config.map_custom_variants = !config.map_custom_variants;
                true
            }
            "map_show_api_stats" => {
                config.map_show_api_stats = !config.map_show_api_stats;
                true
            }
            _ => false,
        }
    }

    fn clear_item_pos(config: &mut Config, item_id: &str) {
        match item_id {
            "input" => {
                config.pos_x = None;
                config.pos_y = None;
            }
            "history" => {
                config.history_pos_x = None;
                config.history_pos_y = None;
            }
            "stats" => {
                config.stats_pos_x = None;
                config.stats_pos_y = None;
            }
            "chase" => {
                config.chase_pos_x = None;
                config.chase_pos_y = None;
            }
            "record" => {
                config.record_pos_x = None;
                config.record_pos_y = None;
            }
            "map" => {
                config.map_pos_x = None;
                config.map_pos_y = None;
            }
            "moonwalk" => {
                config.moonwalk_pos_x = None;
                config.moonwalk_pos_y = None;
            }
            _ => {}
        }
    }

    fn hit_test(&self, x: f32, y: f32) -> Option<HitRegion> {
        for reg in self.hit_regions.iter().rev() {
            if reg.in_scroll_body && !self.body_rect.contains(x, y) {
                continue;
            }
            if reg.rect.contains(x, y) {
                return Some(reg.clone());
            }
        }
        None
    }

    fn hotkey_conflict_counts(config: &Config) -> HashMap<String, usize> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for &field in ALL_HOTKEY_FIELDS {
            let k = config.hotkey_field(field);
            if !k.is_empty() {
                *counts.entry(k.to_string()).or_insert(0) += 1;
            }
        }
        counts
    }

    pub fn handle_event(
        &mut self,
        event: UiEvent,
        config: &mut Config,
        catalog: Option<&MapCatalog>,
        mut map_state: Option<&mut MapCalloutState>,
    ) -> Vec<SettingsAction> {
        let mut actions = Vec::new();
        match event {
            UiEvent::PointerLeave => {
                self.hover_pos = None;
                self.hover_canvas_item = None;
                self.hover_canvas_snap = None;
                self.hover_canvas_resize = None;
            }
            UiEvent::PointerMove { x, y, mods } => {
                self.hover_pos = Some((x, y));

                if let Some((slider_id, rect)) = self.dragging_slider {
                    self.update_slider_from_x(slider_id, rect, x, config, &mut actions);
                    return actions;
                }

                if let Some(rd) = self.resize_drag.clone() {
                    let dx = (x - rd.start_mouse.0) as f64;
                    let dy = (y - rd.start_mouse.1) as f64;
                    let new_scale = compute_canvas_resize_scale(
                        rd.start_scale,
                        rd.start_box.0,
                        rd.start_box.1,
                        dx,
                        dy,
                        mods.shift,
                    );
                    if rd.scale_all {
                        if (config.master_scale - new_scale).abs() > 1e-4 {
                            config.master_scale = new_scale;
                            self.overlay_dims = estimate_overlay_dims(config);
                            actions
                                .push(SettingsAction::ConfigChanged("master_scale".to_string()));
                        }
                    } else if (get_item_scale(config, rd.item_id) - new_scale).abs() > 1e-4 {
                        let field = set_item_scale(config, rd.item_id, new_scale);
                        self.overlay_dims = estimate_overlay_dims(config);
                        actions.push(SettingsAction::ConfigChanged(field.to_string()));
                    }
                    return actions;
                }

                if let Some(drag_item) = self.drag_canvas_item {
                    let cw = self.canvas_rect.w.max(1.0) as f64;
                    let ch = self.canvas_rect.h.max(1.0) as f64;
                    let (mon_w, mon_h) = self.monitor_size;
                    let (win_w, win_h) = self
                        .overlay_dims
                        .get(drag_item)
                        .copied()
                        .unwrap_or((240, 100));
                    let offset_x = (x - self.drag_canvas_start_mouse.0) as f64;
                    let offset_y = (y - self.drag_canvas_start_mouse.1) as f64;
                    let (rx, ry) = compute_canvas_drag_ratios(
                        self.drag_canvas_start_origin,
                        offset_x,
                        offset_y,
                        cw,
                        ch,
                        mon_w,
                        mon_h,
                        win_w,
                        win_h,
                        mods.shift,
                    );
                    set_item_ratios(config, drag_item, rx, ry);
                    actions.push(SettingsAction::ConfigChanged(format!("pos_{drag_item}")));
                    return actions;
                }

                if self.open_popup.is_none()
                    && self.active_tab == SettingsTab::Layout
                    && self.body_rect.contains(x, y)
                    && self.canvas_rect.contains(x, y)
                {
                    let lx = (x - self.canvas_rect.x) as f64;
                    let ly = (y - self.canvas_rect.y) as f64;
                    let cw = self.canvas_rect.w as f64;
                    let ch = self.canvas_rect.h as f64;
                    let (mon_w, mon_h) = self.monitor_size;
                    let hit_resize = hit_test_canvas_resize_handle(
                        config,
                        lx,
                        ly,
                        cw,
                        ch,
                        mon_w,
                        mon_h,
                        &self.overlay_dims,
                        self.selected_item,
                    );
                    let hit_item = hit_resize.or_else(|| {
                        hit_test_canvas_item(
                            config,
                            lx,
                            ly,
                            cw,
                            ch,
                            mon_w,
                            mon_h,
                            &self.overlay_dims,
                            self.selected_item,
                        )
                    });
                    let hit_snap = if hit_item.is_some() {
                        None
                    } else {
                        hit_test_canvas_snap(lx, ly, cw, ch)
                    };
                    self.hover_canvas_resize = hit_resize;
                    self.hover_canvas_item = hit_item;
                    self.hover_canvas_snap = hit_snap;
                } else {
                    self.hover_canvas_resize = None;
                    self.hover_canvas_item = None;
                    self.hover_canvas_snap = None;
                }
            }
            UiEvent::PointerUp { .. } => {
                self.drag_canvas_item = None;
                self.resize_drag = None;
                self.dragging_slider = None;
            }
            UiEvent::Scroll { dy, .. } => {
                if let Some(popup) = &mut self.open_popup {
                    if popup.items.len() > popup.visible_rows {
                        let max_off = popup.items.len() - popup.visible_rows;
                        if dy > 0.0 {
                            popup.scroll_offset = (popup.scroll_offset + 1).min(max_off);
                        } else if dy < 0.0 {
                            popup.scroll_offset = popup.scroll_offset.saturating_sub(1);
                        }
                    }
                    return actions;
                }
                if self.max_scroll_y > 0.5 {
                    let ti = Self::tab_idx(self.active_tab);
                    self.scroll_y[ti] =
                        (self.scroll_y[ti] + dy * 42.0).clamp(0.0, self.max_scroll_y);
                }
            }
            UiEvent::PointerDown { x, y, mods } => {
                self.hover_pos = Some((x, y));

                // 1. Active dropdown popup captures clicks first
                if let Some(popup) = self.open_popup.clone() {
                    if popup.rect.contains(x, y) {
                        let rel_y = (y - popup.rect.y - 1.0).max(0.0);
                        let row = (rel_y / popup.row_h) as usize;
                        let idx = popup.scroll_offset + row;
                        self.open_popup = None;
                        if idx < popup.items.len() {
                            self.apply_dropdown_selection(
                                &popup.id,
                                idx,
                                config,
                                catalog,
                                map_state.as_deref_mut(),
                                &mut actions,
                            );
                        }
                        return actions;
                    } else {
                        self.open_popup = None;
                    }
                }

                let hit = self.hit_test(x, y);
                if !matches!(hit.as_ref().map(|h| &h.id), Some(HitId::TextField(_))) {
                    self.focused_field = None;
                }
                if !matches!(hit.as_ref().map(|h| &h.id), Some(HitId::BindHotkey(_))) {
                    self.listening_hotkey = None;
                }

                let Some(reg) = hit else {
                    return actions;
                };

                match reg.id {
                    HitId::TopbarDrag => actions.push(SettingsAction::StartWindowDrag),
                    HitId::CloseBtn | HitId::DoneBtn => actions.push(SettingsAction::HideWindow),
                    HitId::QuitBtn => actions.push(SettingsAction::QuitApp),
                    HitId::Tab(tab) => {
                        self.active_tab = tab;
                    }
                    HitId::OpenControlsTab => {
                        self.active_tab = SettingsTab::Controls;
                    }
                    HitId::JumpLayoutItem(item_id) => {
                        self.selected_item = item_id;
                        self.active_tab = SettingsTab::Layout;
                    }
                    HitId::UpdateCheckBtn => {
                        if !self.update_banner.busy {
                            actions.push(SettingsAction::CheckUpdates);
                        }
                    }
                    HitId::UpdateApplyBtn => {
                        if !self.update_banner.busy && self.update_banner.can_apply {
                            actions.push(SettingsAction::ApplyUpdate);
                        }
                    }
                    HitId::GrantInputAccessBtn => {
                        if !self.input_access.busy {
                            actions.push(SettingsAction::GrantInputAccess);
                        }
                    }
                    HitId::Canvas => {
                        let lx = (x - self.canvas_rect.x) as f64;
                        let ly = (y - self.canvas_rect.y) as f64;
                        let cw = self.canvas_rect.w as f64;
                        let ch = self.canvas_rect.h as f64;
                        let (mon_w, mon_h) = self.monitor_size;
                        if let Some(item_id) = hit_test_canvas_resize_handle(
                            config,
                            lx,
                            ly,
                            cw,
                            ch,
                            mon_w,
                            mon_h,
                            &self.overlay_dims,
                            self.selected_item,
                        ) {
                            self.selected_item = item_id;
                            let (_, _, bw, bh) = canvas_box_for_item(
                                config,
                                item_id,
                                cw,
                                ch,
                                mon_w,
                                mon_h,
                                &self.overlay_dims,
                            );
                            let scale_all = mods.ctrl;
                            self.resize_drag = Some(ResizeDragState {
                                item_id,
                                scale_all,
                                start_mouse: (x, y),
                                start_box: (bw, bh),
                                start_scale: if scale_all {
                                    config.master_scale
                                } else {
                                    get_item_scale(config, item_id)
                                },
                            });
                        } else if let Some(item_id) = hit_test_canvas_item(
                            config,
                            lx,
                            ly,
                            cw,
                            ch,
                            mon_w,
                            mon_h,
                            &self.overlay_dims,
                            self.selected_item,
                        ) {
                            self.selected_item = item_id;
                            self.drag_canvas_item = Some(item_id);
                            self.drag_canvas_start_mouse = (x, y);
                            let (win_w, win_h) = self
                                .overlay_dims
                                .get(item_id)
                                .copied()
                                .unwrap_or((240, 100));
                            let (ox, oy) = item_origin(config, item_id, mon_w, mon_h, win_w, win_h);
                            self.drag_canvas_start_origin = (ox as f64, oy as f64);
                        } else if let Some(snap) = hit_test_canvas_snap(lx, ly, cw, ch) {
                            let item_id = self.selected_item;
                            let (win_w, win_h) = self
                                .overlay_dims
                                .get(item_id)
                                .copied()
                                .unwrap_or((240, 100));
                            let (ox, oy) = anchor_origin(
                                snap,
                                mon_w as f64,
                                mon_h as f64,
                                win_w as f64,
                                win_h as f64,
                                SNAP_EDGE_MARGIN_PX,
                            );
                            let (rx, ry) = origin_to_ratios(
                                ox as f64,
                                oy as f64,
                                mon_w as f64,
                                mon_h as f64,
                                win_w as f64,
                                win_h as f64,
                            );
                            set_item_ratios(config, item_id, rx, ry);
                            actions.push(SettingsAction::ConfigChanged(format!("pos_{item_id}")));
                        }
                    }
                    HitId::SelectItem(item_id) => {
                        self.selected_item = item_id;
                    }
                    HitId::CenterSelectedBtn => {
                        let item_id = self.selected_item;
                        set_item_ratios(config, item_id, 0.5, 0.5);
                        actions.push(SettingsAction::ConfigChanged(format!("pos_{item_id}")));
                    }
                    HitId::ResetSelectedPosBtn => {
                        let item_id = self.selected_item;
                        Self::clear_item_pos(config, item_id);
                        actions.push(SettingsAction::ConfigChanged(format!("pos_{item_id}")));
                    }
                    HitId::Switch(field) => {
                        if Self::toggle_switch_field(field, config) {
                            self.overlay_dims = estimate_overlay_dims(config);
                            actions.push(SettingsAction::ConfigChanged(field.to_string()));
                        }
                    }
                    HitId::Slider(slider_id) => {
                        self.dragging_slider = Some((slider_id, reg.rect));
                        self.update_slider_from_x(slider_id, reg.rect, x, config, &mut actions);
                    }
                    HitId::Dropdown(dd_id) => {
                        let (items, selected_idx) = self.current_dropdown_options(
                            &dd_id,
                            config,
                            catalog,
                            map_state.as_deref(),
                        );
                        if !items.is_empty() {
                            let row_h = 26.0_f32;
                            let visible_rows = items.len().min(10);
                            let popup_h = visible_rows as f32 * row_h + 2.0;
                            let popup_w = reg.rect.w.max(160.0).min(self.width as f32 - 20.0);
                            let px = reg.rect.x.min(self.width as f32 - popup_w - 8.0).max(8.0);
                            let below_y = reg.rect.y + reg.rect.h + 1.0;
                            let py = if below_y + popup_h <= self.height as f32 - 6.0 {
                                below_y
                            } else {
                                (reg.rect.y - popup_h - 1.0).max(6.0)
                            };
                            let scroll_offset = if selected_idx >= visible_rows {
                                (selected_idx + 1 - visible_rows)
                                    .min(items.len().saturating_sub(visible_rows))
                            } else {
                                0
                            };
                            self.open_popup = Some(OpenPopup {
                                id: dd_id,
                                rect: Rect::new(px, py, popup_w, popup_h),
                                items,
                                selected_idx,
                                scroll_offset,
                                visible_rows,
                                row_h,
                            });
                        }
                    }
                    HitId::TextField(tf) => {
                        self.focused_field = Some(tf);
                    }
                    HitId::TokenPasteBtn => {
                        self.focused_field = Some(TextFieldId::ApiToken);
                        actions.push(SettingsAction::RequestPaste);
                    }
                    HitId::TokenPeekBtn => {
                        self.token_masked = !self.token_masked;
                    }
                    HitId::TokenSaveBtn => {
                        if self.keyring_available {
                            let raw = self.token_buffer.trim().to_string();
                            if !raw.is_empty() {
                                self.token_buffer.clear();
                                actions.push(SettingsAction::SaveToken(raw));
                            }
                        }
                    }
                    HitId::TokenClearBtn => {
                        if self.keyring_available && self.has_saved_token {
                            self.token_buffer.clear();
                            actions.push(SettingsAction::ClearToken);
                        }
                    }
                    HitId::MasterResetBtn => {
                        config.master_scale = 1.0;
                        self.overlay_dims = estimate_overlay_dims(config);
                        actions.push(SettingsAction::ConfigChanged("master_scale".to_string()));
                    }
                    HitId::EqualizeScalesBtn => {
                        config.scale = 1.0;
                        config.history_scale = 1.0;
                        config.stats_scale = 1.0;
                        config.chase_scale = 1.0;
                        config.record_scale = 1.0;
                        config.map_scale = 1.0;
                        config.moonwalk_scale = 1.0;
                        self.overlay_dims = estimate_overlay_dims(config);
                        actions.push(SettingsAction::ConfigChanged("all_scales".to_string()));
                    }
                    HitId::Swatch(idx) => {
                        if let Some(&hex) = SWATCHES.get(idx) {
                            config.accent = hex.to_string();
                            self.hex_buffer = hex.to_string();
                            actions.push(SettingsAction::ConfigChanged("accent".to_string()));
                        }
                    }
                    HitId::ResetKeybindsBtn => {
                        config.key_bindings.clear();
                        actions.push(SettingsAction::ConfigChanged("key_bindings".to_string()));
                    }
                    HitId::ClearChasesBtn => {
                        actions.push(SettingsAction::ResetChases);
                    }
                    HitId::ResetMoonwalkBtn => {
                        actions.push(SettingsAction::ResetMoonwalkSession);
                    }
                    HitId::MapFlipBtn => {
                        if let Some(st) = map_state.as_deref_mut() {
                            st.trigger_action("flip", 0.0);
                        }
                        Self::enable_map_if_needed(config, &mut actions);
                        self.map_status_note.clear();
                        actions.push(SettingsAction::MapAction("flip".to_string()));
                    }
                    HitId::MapIdleBtn => {
                        if let Some(st) = map_state.as_deref_mut() {
                            st.reset_idle();
                        }
                        self.map_status_note.clear();
                        actions.push(SettingsAction::MapAction("idle".to_string()));
                    }
                    HitId::MapRescanBtn => {
                        Self::enable_map_if_needed(config, &mut actions);
                        self.map_status_note = "Scanning bottom-left trial banner…".to_string();
                        actions.push(SettingsAction::MapAction("rescan".to_string()));
                    }
                    HitId::SyncCatalogBtn => {
                        self.map_status_note =
                            "Syncing callout catalog from entity-tracker.com…".to_string();
                        actions.push(SettingsAction::SyncMapCatalog);
                    }
                    HitId::BindHotkey(field) => {
                        if self.listening_hotkey == Some(field) {
                            self.listening_hotkey = None;
                        } else {
                            self.listening_hotkey = Some(field);
                        }
                    }
                    HitId::ClearHotkey(field) => {
                        if self.listening_hotkey == Some(field) {
                            self.listening_hotkey = None;
                        }
                        if config.set_hotkey_field(field, "") {
                            actions.push(SettingsAction::ConfigChanged(field.to_string()));
                        }
                    }
                    HitId::ResetAllHotkeysBtn => {
                        self.listening_hotkey = None;
                        config.reset_all_hotkeys();
                        actions.push(SettingsAction::ConfigChanged("all_hotkeys".to_string()));
                    }
                    HitId::CopyDiagnosticsBtn => {
                        actions.push(SettingsAction::CopyDiagnostics);
                    }
                    HitId::ResetDefaultsBtn => {
                        self.listening_hotkey = None;
                        *config = Config::default();
                        self.hex_buffer = config.accent.clone();
                        self.overlay_dims = estimate_overlay_dims(config);
                        actions.push(SettingsAction::ConfigChanged("reset".to_string()));
                    }
                }
            }
            UiEvent::KeyDown { key, mods } => {
                if self.listening_hotkey.is_some() {
                    if key == UiKey::Escape {
                        self.listening_hotkey = None;
                    } else if let Some(tok) = uikey_to_hotkey_token(key) {
                        actions.extend(self.capture_hotkey_token(&tok, config));
                    }
                    return actions;
                }
                if key == UiKey::Escape {
                    if self.open_popup.is_some() {
                        self.open_popup = None;
                    } else if self.focused_field.is_some() {
                        self.focused_field = None;
                    } else {
                        actions.push(SettingsAction::HideWindow);
                    }
                    return actions;
                }
                if let Some(tf) = self.focused_field.clone() {
                    self.handle_text_key(tf, key, mods, config, &mut actions);
                }
            }
            UiEvent::Paste(text) => {
                if let Some(tf) = self.focused_field.clone() {
                    let clean: String = text
                        .trim()
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect();
                    if clean.is_empty() {
                        return actions;
                    }
                    match tf {
                        TextFieldId::AccentHex => {
                            self.hex_buffer = clean.chars().take(7).collect();
                            self.apply_hex_if_valid(config, &mut actions);
                        }
                        TextFieldId::ApiToken => {
                            // Replace if pasting a full token (`et_...`) over existing text, else append
                            if clean.starts_with("et_") || self.token_buffer.is_empty() {
                                self.token_buffer = clean.chars().take(256).collect();
                            } else {
                                self.token_buffer.push_str(&clean);
                                if self.token_buffer.len() > 256 {
                                    self.token_buffer.truncate(256);
                                }
                            }
                        }
                    }
                }
            }
        }
        actions
    }

    fn handle_text_key(
        &mut self,
        tf: TextFieldId,
        key: UiKey,
        mods: Modifiers,
        config: &mut Config,
        actions: &mut Vec<SettingsAction>,
    ) {
        if mods.ctrl {
            match key {
                UiKey::Char('a') | UiKey::Char('A') | UiKey::Backspace => match tf {
                    TextFieldId::AccentHex => self.hex_buffer.clear(),
                    TextFieldId::ApiToken => self.token_buffer.clear(),
                },
                UiKey::Char('v') | UiKey::Char('V') => {
                    actions.push(SettingsAction::RequestPaste);
                }
                _ => {}
            }
            return;
        }
        if mods.alt {
            return;
        }
        match tf {
            TextFieldId::AccentHex => match key {
                UiKey::Backspace => {
                    self.hex_buffer.pop();
                    self.apply_hex_if_valid(config, actions);
                }
                UiKey::Delete => {
                    self.hex_buffer.clear();
                }
                UiKey::Char(ch) if !ch.is_control() => {
                    if self.hex_buffer.chars().count() < 7 {
                        self.hex_buffer.push(ch);
                        self.apply_hex_if_valid(config, actions);
                    }
                }
                UiKey::Enter => {
                    self.apply_hex_if_valid(config, actions);
                    self.focused_field = None;
                }
                _ => {}
            },
            TextFieldId::ApiToken => match key {
                UiKey::Backspace => {
                    self.token_buffer.pop();
                }
                UiKey::Delete => {
                    self.token_buffer.clear();
                }
                UiKey::Char(ch) if !ch.is_control() => {
                    if self.token_buffer.len() < 256 {
                        self.token_buffer.push(ch);
                    }
                }
                UiKey::Enter => {
                    if self.keyring_available {
                        let raw = self.token_buffer.trim().to_string();
                        if !raw.is_empty() {
                            self.token_buffer.clear();
                            actions.push(SettingsAction::SaveToken(raw));
                        }
                    }
                }
                _ => {}
            },
        }
    }

    fn apply_hex_if_valid(&self, config: &mut Config, actions: &mut Vec<SettingsAction>) {
        let trimmed = self.hex_buffer.trim();
        if is_valid_hex(trimmed) && !trimmed.eq_ignore_ascii_case(&config.accent) {
            config.accent = trimmed.to_string();
            actions.push(SettingsAction::ConfigChanged("accent".to_string()));
        }
    }

    fn is_hovered(&self, rect: Rect, in_scroll_body: bool) -> bool {
        if self.open_popup.is_some() {
            return false;
        }
        let Some((hx, hy)) = self.hover_pos else {
            return false;
        };
        if in_scroll_body && !self.body_rect.contains(hx, hy) {
            return false;
        }
        rect.contains(hx, hy)
    }

    /// Render the complete 0 px Seamless Tiling Obsidian Settings UI onto `pixmap`.
    pub fn render(
        &mut self,
        pixmap: &mut Pixmap,
        text: &mut TextEngine,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
    ) {
        self.width = pixmap.width();
        self.height = pixmap.height();
        let w = self.width as f32;
        let h = self.height as f32;
        let font = config.font.clone();

        // Keep map variant indices fresh for dropdown selection
        if let Some(cat) = catalog {
            if !cat.realms.is_empty() {
                let r_idx = map_state
                    .map(|s| s.realm_idx.min(cat.realms.len() - 1))
                    .unwrap_or(0);
                let realm = &cat.realms[r_idx];
                let m_idx = map_state
                    .map(|s| s.map_idx.min(realm.maps.len().saturating_sub(1)))
                    .unwrap_or(0);
                let map_def = &realm.maps[m_idx];
                let allowed: Vec<usize> = if config.map_custom_variants {
                    (0..map_def.variants.len()).collect()
                } else {
                    let s: Vec<usize> = map_def
                        .variants
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| v.pool == "standard")
                        .map(|(i, _)| i)
                        .collect();
                    if s.is_empty() { vec![0] } else { s }
                };
                self.map_variant_indices = allowed;
            }
        }

        self.hit_regions.clear();
        pixmap.fill(tiny_skia::Color::from_rgba(ET_BG.0, ET_BG.1, ET_BG.2, 1.0).unwrap());

        let mut c = Canvas::new(pixmap, text, 1.0, 0.0, 0.0);

        // ── 1. Topbar (44 px) ────────────────────────────────────────────────
        let topbar_h = 44.0_f32;
        c.fill_rect(
            0.0,
            0.0,
            w,
            topbar_h,
            (ET_TOPBAR_BG.0, ET_TOPBAR_BG.1, ET_TOPBAR_BG.2, 1.0),
        );
        c.fill_rect(
            0.0,
            topbar_h - 1.0,
            w,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        self.hit_regions.push(HitRegion {
            rect: Rect::new(0.0, 0.0, w, topbar_h),
            id: HitId::TopbarDrag,
            in_scroll_body: false,
        });

        draw_hud_sigil(&mut c, 24.0, topbar_h * 0.5, 20.0, true);
        let w_ent = c.draw_text(
            "ENTITY",
            42.0,
            topbar_h * 0.5,
            12.5,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            &font,
            true,
            TextAlign::Left,
            false,
            None,
        );
        let w_trk = c.draw_text(
            "TRACKER",
            42.0 + w_ent + 5.0,
            topbar_h * 0.5,
            12.5,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            &font,
            true,
            TextAlign::Left,
            false,
            None,
        );
        let badge_x = 42.0 + w_ent + 5.0 + w_trk + 8.0;
        let badge_r = Rect::new(badge_x, topbar_h * 0.5 - 9.0, 34.0, 18.0);
        c.fill_rect(
            badge_r.x,
            badge_r.y,
            badge_r.w,
            badge_r.h,
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0),
        );
        c.stroke_rect(
            badge_r.x + 0.5,
            badge_r.y + 0.5,
            badge_r.w - 1.0,
            badge_r.h - 1.0,
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 1.0),
            1.0,
        );
        c.draw_text(
            "HUD",
            badge_r.x + badge_r.w * 0.5,
            badge_r.y + badge_r.h * 0.5,
            9.5,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            &font,
            true,
            TextAlign::Center,
            false,
            None,
        );

        let close_r = Rect::new(w - 40.0, 6.0, 32.0, 32.0);
        draw_button(
            &mut c,
            close_r,
            "×",
            &font,
            ButtonStyle::Close,
            self.is_hovered(close_r, false),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: close_r,
            id: HitId::CloseBtn,
            in_scroll_body: false,
        });

        let upd_btn_w = 178.0_f32;
        let upd_r = Rect::new(close_r.x - 8.0 - upd_btn_w, 8.0, upd_btn_w, 28.0);
        draw_button(
            &mut c,
            upd_r,
            &self.update_banner.button_label,
            &font,
            ButtonStyle::Standard,
            self.is_hovered(upd_r, false),
            !self.update_banner.busy,
        );
        self.hit_regions.push(HitRegion {
            rect: upd_r,
            id: HitId::UpdateCheckBtn,
            in_scroll_body: false,
        });

        let mon_r = Rect::new(upd_r.x - 8.0 - 186.0, 8.0, 186.0, 28.0);
        let (mon_items, mon_sel) =
            self.current_dropdown_options(&DropdownId::Monitor, config, catalog, map_state);
        let mon_label = mon_items
            .get(mon_sel)
            .map(|s| s.as_str())
            .unwrap_or("Auto (DBD / Active)");
        draw_dropdown_box(
            &mut c,
            mon_r,
            mon_label,
            &font,
            self.is_hovered(mon_r, false),
            matches!(
                self.open_popup.as_ref().map(|p| &p.id),
                Some(DropdownId::Monitor)
            ),
        );
        self.hit_regions.push(HitRegion {
            rect: mon_r,
            id: HitId::Dropdown(DropdownId::Monitor),
            in_scroll_body: false,
        });

        let pill_r = Rect::new(mon_r.x - 8.0 - 96.0, 9.0, 96.0, 26.0);
        draw_live_pill(&mut c, pill_r, self.has_saved_token, &font);

        // ── 2. Optional Notification Banners ─────────────────────────────────
        let mut top_y = topbar_h;
        let show_input_banner = self.is_linux && !self.input_access.has_access;
        if self.update_banner.visible {
            let bh = 36.0_f32;
            c.fill_rect(0.0, top_y, w, bh, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
            c.fill_rect(
                0.0,
                top_y + bh - 1.0,
                w,
                1.0,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
            );
            let msg_max = if self.update_banner.can_apply {
                w - 200.0
            } else {
                w - 32.0
            };
            c.draw_text(
                &self.update_banner.message,
                16.0,
                top_y + bh * 0.5,
                11.0,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                &font,
                false,
                TextAlign::Left,
                false,
                Some(msg_max),
            );
            if self.update_banner.can_apply {
                let ar = Rect::new(w - 172.0, top_y + 5.0, 156.0, 26.0);
                draw_button(
                    &mut c,
                    ar,
                    &self.update_banner.apply_label,
                    &font,
                    ButtonStyle::Primary,
                    self.is_hovered(ar, false),
                    !self.update_banner.busy,
                );
                self.hit_regions.push(HitRegion {
                    rect: ar,
                    id: HitId::UpdateApplyBtn,
                    in_scroll_body: false,
                });
            }
            top_y += bh;
        }
        if show_input_banner {
            let bh = 38.0_f32;
            c.fill_rect(
                0.0,
                top_y,
                w,
                bh,
                (ET_DANGER_BG.0, ET_DANGER_BG.1, ET_DANGER_BG.2, 1.0),
            );
            c.fill_rect(
                0.0,
                top_y + bh - 1.0,
                w,
                1.0,
                (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            );
            c.draw_text(
                &self.input_access.message,
                16.0,
                top_y + bh * 0.5,
                11.0,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                &font,
                false,
                TextAlign::Left,
                false,
                Some(w - 176.0),
            );
            let btn_lbl = if self.input_access.busy {
                "Authorizing…"
            } else {
                "Grant input access"
            };
            let gr = Rect::new(w - 150.0, top_y + 6.0, 134.0, 26.0);
            draw_button(
                &mut c,
                gr,
                btn_lbl,
                &font,
                ButtonStyle::Primary,
                self.is_hovered(gr, false),
                !self.input_access.busy,
            );
            self.hit_regions.push(HitRegion {
                rect: gr,
                id: HitId::GrantInputAccessBtn,
                in_scroll_body: false,
            });
            top_y += bh;
        }

        // ── 3. Left Sidebar Navigation Rail ──────────────────────────────────
        let footer_h = 44.0_f32;
        let body_h = (h - top_y - footer_h).max(160.0);
        let side_w = SIDEBAR_WIDTH;
        c.fill_rect(
            0.0,
            top_y,
            side_w,
            body_h,
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0),
        );
        c.fill_rect(
            side_w - 1.0,
            top_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let conflicts = Self::hotkey_conflict_counts(config);
        let has_conflicts = conflicts.values().any(|&n| n > 1);

        let mut nav_y = top_y;
        let nav_h = 42.0_f32;
        for &(tab, title) in SettingsTab::ALL {
            let tr = Rect::new(0.0, nav_y, side_w - 1.0, nav_h);
            let active = tab == self.active_tab;
            let hov = self.is_hovered(tr, false);
            let bg = if active {
                ET_ACTIVE_BG
            } else if hov {
                ET_PANEL_2
            } else {
                ET_PANEL
            };
            c.fill_rect(tr.x, tr.y, tr.w, tr.h, (bg.0, bg.1, bg.2, 1.0));
            c.fill_rect(
                tr.x,
                tr.y + tr.h - 1.0,
                tr.w,
                1.0,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 0.75),
            );
            if active {
                c.fill_rect(
                    tr.x,
                    tr.y,
                    3.0,
                    tr.h,
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
                );
            }
            let fg = if active || hov {
                ET_TEXT_BRIGHT
            } else {
                ET_TEXT
            };
            c.draw_text(
                title,
                tr.x + 16.0,
                tr.y + tr.h * 0.5,
                12.0,
                (fg.0, fg.1, fg.2, 1.0),
                &font,
                active,
                TextAlign::Left,
                false,
                Some(tr.w - 44.0),
            );
            // Status dot for each overlay feature or conflict dot on Controls
            let dot_col = match tab {
                SettingsTab::Input => Some(if config.show_input { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::Moonwalk => Some(if config.show_moonwalk { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::History => Some(if config.show_history || config.show_stats { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::Chase => Some(if config.show_chase { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::Recording => Some(if config.show_recording { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::Maps => Some(if config.show_map { ET_GOOD } else { ET_BORDER_STRONG }),
                SettingsTab::Controls if has_conflicts => Some(ET_AMBER),
                _ => None,
            };
            if let Some(dc) = dot_col {
                c.fill_rect(
                    tr.x + tr.w - 16.0,
                    tr.y + tr.h * 0.5 - 3.0,
                    6.0,
                    6.0,
                    (dc.0, dc.1, dc.2, 0.95),
                );
            }
            self.hit_regions.push(HitRegion {
                rect: tr,
                id: HitId::Tab(tab),
                in_scroll_body: false,
            });
            nav_y += nav_h;
        }

        // Bottom sidebar summary card
        let active_count = OVERLAY_ITEMS
            .iter()
            .filter(|(id, _, _)| item_enabled(config, id))
            .count();
        let sum_y = top_y + body_h - 68.0;
        c.fill_rect(
            0.0,
            sum_y,
            side_w - 1.0,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        c.draw_text(
            &format!("{active_count} / {} overlays ON", OVERLAY_ITEMS.len()),
            14.0,
            sum_y + 20.0,
            10.5,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            &font,
            true,
            TextAlign::Left,
            false,
            Some(side_w - 28.0),
        );
        c.draw_text(
            &format!(
                "{} · {}×{}",
                self.active_monitor_name, self.monitor_size.0, self.monitor_size.1
            ),
            14.0,
            sum_y + 38.0,
            10.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            &font,
            false,
            TextAlign::Left,
            false,
            Some(side_w - 28.0),
        );
        c.draw_text(
            &format!(
                "UI: {} · Quit: {}",
                format_hotkey_label(&config.settings_hotkey),
                format_hotkey_label(&config.quit_hotkey)
            ),
            14.0,
            sum_y + 54.0,
            10.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            &font,
            false,
            TextAlign::Left,
            false,
            Some(side_w - 28.0),
        );

        // ── 4. Right Content Body (Zero-Scroll 2-Column Seamless Tiling) ─────
        let content_x = side_w;
        let content_w = (w - side_w).max(320.0);
        self.body_rect = Rect::new(content_x, top_y, content_w, body_h);
        let ti = Self::tab_idx(self.active_tab);
        let scroll = self.scroll_y[ti];

        let mut content_end_y = top_y - scroll;
        c.with_clip(content_x, top_y, content_w, body_h, |cc| {
            let sy = top_y - scroll;
            content_end_y = match self.active_tab {
                SettingsTab::Layout => {
                    self.render_layout_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::Input => {
                    self.render_input_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::Moonwalk => {
                    self.render_moonwalk_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::History => {
                    self.render_history_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::Chase => {
                    self.render_chase_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::Recording => {
                    self.render_recording_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
                SettingsTab::Maps => self.render_maps_tab(
                    cc, content_x, sy, content_w, body_h, config, catalog, map_state, &font,
                ),
                SettingsTab::Controls => {
                    self.render_controls_tab(cc, content_x, sy, content_w, body_h, config, &font)
                }
            };
        });

        let content_h = (content_end_y - (top_y - scroll)).max(0.0);
        self.max_scroll_y = (content_h - body_h).max(0.0);
        if self.scroll_y[ti] > self.max_scroll_y {
            self.scroll_y[ti] = self.max_scroll_y;
        }
        if self.max_scroll_y > 1.0 {
            let track_h = body_h - 8.0;
            let thumb_h = (track_h * (body_h / content_h.max(1.0))).max(28.0);
            let frac = (self.scroll_y[ti] / self.max_scroll_y).clamp(0.0, 1.0);
            let thumb_y = top_y + 4.0 + (track_h - thumb_h) * frac;
            c.fill_rect(
                w - 5.0,
                thumb_y,
                3.0,
                thumb_h,
                (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.75),
            );
        }

        // ── 5. Footer (44 px) ────────────────────────────────────────────────
        let fy = h - footer_h;
        c.fill_rect(0.0, fy, w, footer_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(0.0, fy, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        let (status_txt, status_col) = if !self.diag_flash_note.is_empty() {
            (
                self.diag_flash_note.clone(),
                (ET_GOOD.0, ET_GOOD.1, ET_GOOD.2, 1.0),
            )
        } else {
            (
                format!(
                    "Changes apply live · {} ({}×{}) · {} Settings",
                    self.active_monitor_name,
                    self.monitor_size.0,
                    self.monitor_size.1,
                    format_hotkey_label(&config.settings_hotkey)
                ),
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            )
        };
        c.draw_text(
            &status_txt,
            16.0,
            fy + footer_h * 0.5,
            10.5,
            status_col,
            &font,
            !self.diag_flash_note.is_empty(),
            TextAlign::Left,
            false,
            Some(w - 506.0),
        );

        let done_r = Rect::new(w - 16.0 - 72.0, fy + 8.0, 72.0, 28.0);
        let quit_r = Rect::new(done_r.x - 8.0 - 102.0, fy + 8.0, 102.0, 28.0);
        let reset_r = Rect::new(quit_r.x - 8.0 - 126.0, fy + 8.0, 126.0, 28.0);
        let diag_r = Rect::new(reset_r.x - 8.0 - 138.0, fy + 8.0, 138.0, 28.0);

        draw_button(
            &mut c,
            diag_r,
            "Copy diagnostics",
            &font,
            ButtonStyle::Standard,
            self.is_hovered(diag_r, false),
            true,
        );
        draw_button(
            &mut c,
            reset_r,
            "Reset defaults",
            &font,
            ButtonStyle::Standard,
            self.is_hovered(reset_r, false),
            true,
        );
        draw_button(
            &mut c,
            quit_r,
            "Quit overlay",
            &font,
            ButtonStyle::Danger,
            self.is_hovered(quit_r, false),
            true,
        );
        draw_button(
            &mut c,
            done_r,
            "Done",
            &font,
            ButtonStyle::Standard,
            self.is_hovered(done_r, false),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: diag_r,
            id: HitId::CopyDiagnosticsBtn,
            in_scroll_body: false,
        });
        self.hit_regions.push(HitRegion {
            rect: reset_r,
            id: HitId::ResetDefaultsBtn,
            in_scroll_body: false,
        });
        self.hit_regions.push(HitRegion {
            rect: quit_r,
            id: HitId::QuitBtn,
            in_scroll_body: false,
        });
        self.hit_regions.push(HitRegion {
            rect: done_r,
            id: HitId::DoneBtn,
            in_scroll_body: false,
        });

        // ── 6. Active Dropdown Popup (topmost z-layer) ───────────────────────
        if let Some(popup) = &self.open_popup {
            let hover_row = self.hover_pos.and_then(|(hx, hy)| {
                if popup.rect.contains(hx, hy) {
                    let row = ((hy - popup.rect.y - 1.0).max(0.0) / popup.row_h) as usize;
                    let idx = popup.scroll_offset + row;
                    (idx < popup.items.len()).then_some(idx)
                } else {
                    None
                }
            });
            draw_popup_menu(
                &mut c,
                popup.rect,
                &popup.items,
                popup.selected_idx,
                popup.scroll_offset,
                popup.visible_rows,
                popup.row_h,
                hover_row,
                &font,
            );
        }

        // Outer 1 px border
        c.stroke_rect(
            0.5,
            0.5,
            w - 1.0,
            h - 1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
            1.0,
        );
    }

    // ── Shared column-scoped widget helpers ──────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_switch_row_in(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        field: &'static str,
        value: bool,
        font: &str,
    ) -> f32 {
        let row_h = 28.0_f32;
        c.draw_text(
            label,
            x + 14.0,
            y + row_h * 0.5,
            11.5,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((w - 76.0).max(80.0)),
        );
        let sw_r = Rect::new(x + w - 14.0 - 38.0, y + 4.0, 38.0, 20.0);
        draw_switch(c, sw_r, value, self.is_hovered(sw_r, true));
        self.hit_regions.push(HitRegion {
            rect: Rect::new(x + 14.0, y, (w - 28.0).max(60.0), row_h),
            id: HitId::Switch(field),
            in_scroll_body: true,
        });
        y + row_h + 4.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row_in(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        label_w: f32,
        slider_id: SliderId,
        val: f64,
        min: f64,
        max: f64,
        val_txt: &str,
        right_btn: Option<(&str, HitId, f32)>,
        font: &str,
    ) -> f32 {
        let row_h = 28.0_f32;
        c.draw_text(
            label,
            x + 14.0,
            y + row_h * 0.5,
            11.5,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((label_w - 6.0).max(60.0)),
        );
        let right_reserve = right_btn.as_ref().map(|b| b.2 + 8.0).unwrap_or(0.0);
        let slider_x = x + 14.0 + label_w;
        let slider_w = (x + w - 14.0 - right_reserve - slider_x).max(96.0);
        let sr = Rect::new(slider_x, y + 2.0, slider_w, 24.0);
        let dragging = matches!(self.dragging_slider, Some((id, _)) if id == slider_id);
        draw_slider(
            c,
            sr,
            val,
            min,
            max,
            val_txt,
            font,
            self.is_hovered(sr, true),
            dragging,
        );
        self.hit_regions.push(HitRegion {
            rect: sr,
            id: HitId::Slider(slider_id),
            in_scroll_body: true,
        });
        if let Some((btn_lbl, btn_id, bw)) = right_btn {
            let br = Rect::new(x + w - 14.0 - bw, y + 1.0, bw, 26.0);
            draw_button(
                c,
                br,
                btn_lbl,
                font,
                ButtonStyle::Standard,
                self.is_hovered(br, true),
                true,
            );
            self.hit_regions.push(HitRegion {
                rect: br,
                id: btn_id,
                in_scroll_body: true,
            });
        }
        y + row_h + 6.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_dropdown_row_in(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        dd_id: DropdownId,
        dd_w: f32,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
        font: &str,
    ) -> f32 {
        let row_h = 28.0_f32;
        let dd_x = x + w - 14.0 - dd_w;
        c.draw_text(
            label,
            x + 14.0,
            y + row_h * 0.5,
            11.5,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((dd_x - x - 22.0).max(60.0)),
        );
        let dr = Rect::new(dd_x, y, dd_w, 26.0);
        let (items, sel) = self.current_dropdown_options(&dd_id, config, catalog, map_state);
        let shown = items.get(sel).map(|s| s.as_str()).unwrap_or("—");
        let is_open = self.open_popup.as_ref().map(|p| &p.id) == Some(&dd_id);
        draw_dropdown_box(c, dr, shown, font, self.is_hovered(dr, true), is_open);
        self.hit_regions.push(HitRegion {
            rect: dr,
            id: HitId::Dropdown(dd_id),
            in_scroll_body: true,
        });
        y + row_h + 6.0
    }

    fn draw_shortcut_chip(
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        key: &str,
        font: &str,
    ) -> f32 {
        let row_h = 26.0_f32;
        c.draw_text(
            label,
            x + 14.0,
            y + row_h * 0.5,
            11.0,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((w - 116.0).max(70.0)),
        );
        let key_txt = format_hotkey_label(key);
        let kr = Rect::new(x + w - 14.0 - 82.0, y + 2.0, 82.0, 22.0);
        c.fill_rect(
            kr.x,
            kr.y,
            kr.w,
            kr.h,
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0),
        );
        c.stroke_rect(
            kr.x + 0.5,
            kr.y + 0.5,
            kr.w - 1.0,
            kr.h - 1.0,
            (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.9),
            1.0,
        );
        let fg = if key.is_empty() {
            ET_TEXT_DIM
        } else {
            ET_TEXT_BRIGHT
        };
        c.draw_text(
            &key_txt,
            kr.x + kr.w * 0.5,
            kr.y + kr.h * 0.5,
            10.5,
            (fg.0, fg.1, fg.2, 1.0),
            font,
            true,
            TextAlign::Center,
            false,
            Some(kr.w - 8.0),
        );
        y + row_h + 4.0
    }

    fn draw_controls_jump_btn(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        font: &str,
    ) {
        let bw = 152.0_f32;
        let br = Rect::new(x + w - 12.0 - bw, y + 3.0, bw, 24.0);
        draw_button(
            c,
            br,
            "Customize Controls →",
            font,
            ButtonStyle::Standard,
            self.is_hovered(br, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: br,
            id: HitId::OpenControlsTab,
            in_scroll_body: true,
        });
    }

    // ── Tab 1: Layout (Proportional Resizeable Canvas + ALL 7 Scales Stacked) ──

    #[allow(clippy::too_many_arguments)]
    fn render_layout_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let left_w = 576.0_f32.min(w * 0.61).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;

        // Column panels + 1 px center seam
        c.fill_rect(
            x,
            start_y,
            left_w,
            body_h,
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0),
        );
        c.fill_rect(
            right_x,
            start_y,
            right_w,
            body_h,
            (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0),
        );
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        // ── Left: Proportional Monitor Canvas + Direct Move & Resize ─────────
        let mut ly = start_y;
        draw_space_header(
            c,
            x,
            ly,
            left_w - 1.0,
            30.0,
            "Display layout · drag to move · corner grip to resize",
            Some("Shift free · Ctrl+grip all"),
            true,
            font,
        );
        ly += 42.0;

        // Fit canvas cleanly inside 548 × 336 while keeping EXACT monitor aspect ratio (even portrait!)
        let max_cw = (left_w - 28.0).max(240.0);
        let max_ch = 336.0_f32;
        let mon_w = self.monitor_size.0.max(1) as f32;
        let mon_h = self.monitor_size.1.max(1) as f32;
        let scale_fit = (max_cw / mon_w).min(max_ch / mon_h);
        let cw = (mon_w * scale_fit).round().max(140.0);
        let ch = (mon_h * scale_fit).round().max(140.0);
        let cx = x + ((left_w - cw) * 0.5).floor();
        let cy = ly + ((max_ch - ch) * 0.5).floor().max(0.0);

        self.canvas_rect = Rect::new(cx, cy, cw, ch);
        draw_monitor_canvas_ext(
            c,
            cx,
            cy,
            cw,
            ch,
            config,
            self.monitor_size.0,
            self.monitor_size.1,
            &self.overlay_dims,
            self.selected_item,
            self.hover_canvas_item,
            self.hover_canvas_snap,
            self.hover_canvas_resize,
        );
        self.hit_regions.push(HitRegion {
            rect: self.canvas_rect,
            id: HitId::Canvas,
            in_scroll_body: true,
        });
        ly += max_ch + 14.0;

        // Selected overlay live readout + quick actions below canvas
        c.fill_rect(
            x,
            ly,
            left_w - 1.0,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        ly += 12.0;

        let sel_label = OVERLAY_ITEMS
            .iter()
            .find(|it| it.0 == self.selected_item)
            .map(|it| it.1)
            .unwrap_or("Input");
        let (pw, ph) = self
            .overlay_dims
            .get(self.selected_item)
            .copied()
            .unwrap_or((0, 0));
        let item_sc = get_item_scale(config, self.selected_item);
        let eff_sc = config.effective_scale(item_sc);
        c.draw_text(
            &format!(
                "Selected: {sel_label}   ·   Actual size on {}: {pw} × {ph} px   ·   Scale: {item_sc:.2}× (eff {eff_sc:.2}×)",
                self.active_monitor_name
            ),
            x + 14.0,
            ly + 10.0,
            11.0,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            font,
            true,
            TextAlign::Left,
            false,
            Some(left_w - 28.0),
        );
        ly += 26.0;

        let center_r = Rect::new(x + 14.0, ly, 118.0, 28.0);
        let reset_pos_r = Rect::new(center_r.x + center_r.w + 8.0, ly, 126.0, 28.0);
        let ctrl_r = Rect::new(reset_pos_r.x + reset_pos_r.w + 8.0, ly, 162.0, 28.0);
        draw_button(
            c,
            center_r,
            "Center selected",
            font,
            ButtonStyle::Standard,
            self.is_hovered(center_r, true),
            true,
        );
        draw_button(
            c,
            reset_pos_r,
            "Reset to anchor",
            font,
            ButtonStyle::Standard,
            self.is_hovered(reset_pos_r, true),
            true,
        );
        draw_button(
            c,
            ctrl_r,
            "Customize Controls →",
            font,
            ButtonStyle::Standard,
            self.is_hovered(ctrl_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: center_r,
            id: HitId::CenterSelectedBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: reset_pos_r,
            id: HitId::ResetSelectedPosBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: ctrl_r,
            id: HitId::OpenControlsTab,
            in_scroll_body: true,
        });
        ly += 40.0;

        // Master card opacity right on Layout (syncs all cards; per-card sliders live on the right!)
        let card_pct = (config.panel_alpha * 100.0).round();
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Master opacity (all)",
            146.0,
            SliderId::PanelAlpha,
            card_pct,
            0.0,
            100.0,
            &format!("{}%", card_pct as i32),
            None,
            font,
        );
        ly += 6.0;

        c.draw_text(
            "Boxes match exact real pixel size on the selected display · corner handle resizes (Ctrl = all).",
            x + 14.0,
            ly + 8.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(left_w - 28.0),
        );
        c.draw_text(
            "Tune each overlay's Size (left) & Opacity (right) directly in the stacked list →",
            x + 14.0,
            ly + 24.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(left_w - 28.0),
        );
        ly += 38.0;

        // ── Right: Master Scale + ALL 7 Element Scales & Opacities Stacked ───
        let mut ry = start_y;
        draw_space_header(
            c,
            right_x,
            ry,
            right_w,
            30.0,
            "All scales & opacity",
            None,
            true,
            font,
        );
        let eq_r = Rect::new(right_x + right_w - 12.0 - 76.0, ry + 3.0, 76.0, 24.0);
        draw_button(
            c,
            eq_r,
            "Reset 1.0×",
            font,
            ButtonStyle::Standard,
            self.is_hovered(eq_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: eq_r,
            id: HitId::EqualizeScalesBtn,
            in_scroll_body: true,
        });
        ry += 38.0;

        // Master scale row
        ry = self.draw_slider_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Master (all)",
            86.0,
            SliderId::MasterScale,
            config.master_scale,
            0.6,
            2.0,
            &format!("{:.2}×", config.master_scale),
            Some(("1.0×", HitId::MasterResetBtn, 46.0)),
            font,
        );
        c.fill_rect(
            right_x,
            ry,
            right_w,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        ry += 6.0;

        let accent_rgb = parse_hex_default(&config.accent);
        for (idx, &(item_id, label_text, base_rgb)) in OVERLAY_ITEMS.iter().enumerate() {
            let row_h = 56.0_f32;
            let row_r = Rect::new(right_x + 8.0, ry, right_w - 16.0, row_h);
            let selected = self.selected_item == item_id;
            let enabled = item_enabled(config, item_id);
            let rgb = if item_id == "input" {
                accent_rgb
            } else {
                base_rgb
            };

            let bg = if selected {
                ET_ACTIVE_BG
            } else if self.is_hovered(row_r, true) {
                ET_PANEL_HI
            } else {
                ET_PANEL_2
            };
            c.fill_rect(row_r.x, row_r.y, row_r.w, row_r.h, (bg.0, bg.1, bg.2, 1.0));
            c.stroke_rect(
                row_r.x + 0.5,
                row_r.y + 0.5,
                row_r.w - 1.0,
                row_r.h - 1.0,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
                1.0,
            );
            // Left color bar matching the canvas box
            c.fill_rect(
                row_r.x,
                row_r.y,
                3.0,
                row_r.h,
                (rgb.0, rgb.1, rgb.2, if enabled { 0.95 } else { 0.35 }),
            );

            // Top strip: Selectable item label + real pixel dims + ON/OFF switch
            let (dw, dh) = self.overlay_dims.get(item_id).copied().unwrap_or((0, 0));
            let title_r = Rect::new(row_r.x + 4.0, row_r.y, row_r.w - 54.0, 26.0);
            let fg = if selected || enabled {
                ET_TEXT_BRIGHT
            } else {
                ET_TEXT_DIM
            };
            c.draw_text(
                label_text,
                row_r.x + 12.0,
                row_r.y + 14.0,
                11.5,
                (fg.0, fg.1, fg.2, 1.0),
                font,
                true,
                TextAlign::Left,
                false,
                Some(90.0),
            );
            c.draw_text(
                &format!("{dw}×{dh} px"),
                row_r.x + 88.0,
                row_r.y + 14.0,
                10.0,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 0.95),
                font,
                false,
                TextAlign::Left,
                false,
                Some(120.0),
            );
            self.hit_regions.push(HitRegion {
                rect: title_r,
                id: HitId::SelectItem(item_id),
                in_scroll_body: true,
            });

            let toggle_field = OVERLAY_TOGGLES
                .iter()
                .find(|t| t.0 == item_id)
                .map(|t| t.1)
                .unwrap_or("show_input");
            let sw_r = Rect::new(row_r.x + row_r.w - 44.0, row_r.y + 5.0, 36.0, 18.0);
            draw_switch(c, sw_r, enabled, self.is_hovered(sw_r, true));
            self.hit_regions.push(HitRegion {
                rect: Rect::new(row_r.x + row_r.w - 50.0, row_r.y, 50.0, 26.0),
                id: HitId::Switch(toggle_field),
                in_scroll_body: true,
            });

            // Bottom strip: side-by-side Size (scale) + Opacity (alpha) sliders for this element!
            let inner_w = row_r.w - 20.0;
            let gap_mid = 10.0_f32;
            let scale_w = ((inner_w - gap_mid) * 0.52).floor();
            let alpha_w = (inner_w - gap_mid - scale_w).max(90.0);

            let sc = get_item_scale(config, item_id);
            let sr = Rect::new(row_r.x + 12.0, row_r.y + 29.0, scale_w, 22.0);
            let dragging_sc = matches!(self.dragging_slider, Some((SliderId::ItemScale(i), _)) if i == idx);
            draw_slider(
                c,
                sr,
                sc,
                0.6,
                2.0,
                &format!("{sc:.2}×"),
                font,
                self.is_hovered(sr, true),
                dragging_sc,
            );
            self.hit_regions.push(HitRegion {
                rect: sr,
                id: HitId::Slider(SliderId::ItemScale(idx)),
                in_scroll_body: true,
            });

            let al_pct = (config.effective_alpha(item_id) * 100.0).round();
            let ar = Rect::new(sr.x + sr.w + gap_mid, row_r.y + 29.0, alpha_w, 22.0);
            let dragging_al = matches!(self.dragging_slider, Some((SliderId::ItemAlpha(i), _)) if i == idx);
            draw_slider(
                c,
                ar,
                al_pct,
                0.0,
                100.0,
                &format!("{}%", al_pct as i32),
                font,
                self.is_hovered(ar, true),
                dragging_al,
            );
            self.hit_regions.push(HitRegion {
                rect: ar,
                id: HitId::Slider(SliderId::ItemAlpha(idx)),
                in_scroll_body: true,
            });

            ry += row_h + 6.0;
        }

        ly.max(ry)
    }

    // ── Tab 2: Input HUD & Custom Keycaps ────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_input_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let left_w = (w * 0.52).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;
        let is_kbm = config.input_mode == "kbm";

        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = start_y;
        draw_space_header(c, x, ly, left_w - 1.0, 30.0, "Input HUD & surface", None, false, font);
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show input overlay",
            "show_input",
            config.show_input,
            font,
        );
        ly = self.draw_dropdown_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Input layout",
            DropdownId::InputMode,
            210.0,
            config,
            None,
            None,
            font,
        );

        // Swatches + hex entry (supports Ctrl+V paste!)
        let mut sx = x + 14.0;
        for (idx, &hex) in SWATCHES.iter().enumerate() {
            let sr = Rect::new(sx, ly + 2.0, 24.0, 24.0);
            let (r, g, b) = parse_hex_default(hex);
            c.fill_rect(sr.x, sr.y, sr.w, sr.h, (r, g, b, 1.0));
            let selected = config.accent.eq_ignore_ascii_case(hex);
            let border = if selected { ET_TEXT_BRIGHT } else { ET_BORDER };
            c.stroke_rect(
                sr.x + 0.5,
                sr.y + 0.5,
                sr.w - 1.0,
                sr.h - 1.0,
                (border.0, border.1, border.2, 1.0),
                if selected { 2.0 } else { 1.0 },
            );
            self.hit_regions.push(HitRegion {
                rect: sr,
                id: HitId::Swatch(idx),
                in_scroll_body: true,
            });
            sx += 29.0;
        }
        let hex_r = Rect::new(x + left_w - 15.0 - 92.0, ly, 92.0, 28.0);
        draw_text_entry(
            c,
            hex_r,
            &self.hex_buffer,
            "#ff334b",
            false,
            self.focused_field == Some(TextFieldId::AccentHex),
            font,
        );
        self.hit_regions.push(HitRegion {
            rect: hex_r,
            id: HitId::TextField(TextFieldId::AccentHex),
            in_scroll_body: true,
        });
        ly += 38.0;

        let alpha_pct = (config.panel_alpha * 100.0).round();
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Card background opacity (%)",
            190.0,
            SliderId::PanelAlpha,
            alpha_pct,
            0.0,
            100.0,
            &format!("{}", alpha_pct as i32),
            None,
            font,
        );
        ly += 6.0;

        if is_kbm {
            let items: [(&str, &'static str, bool); 7] = [
                ("Number row 1–5", "show_numbers", config.show_numbers),
                ("Killer & extra keys", "show_extra_keys", config.show_extra_keys),
                ("Mouse compass", "show_mouse", config.show_mouse),
                ("Show LMB / RMB buttons", "show_mouse_buttons", config.show_mouse_buttons),
                ("Scroll wheel & M3", "show_scroll", config.show_scroll),
                ("Thumb button M4", "show_m4", config.show_m4),
                ("Thumb button M5", "show_m5", config.show_m5),
            ];
            for (lbl, field, val) in items {
                ly = self.draw_switch_row_in(c, x, ly, left_w - 1.0, lbl, field, val, font);
            }
        } else {
            c.draw_text(
                "Passive controller overlay — supports Xbox, PlayStation DualSense / DualShock",
                x + 14.0,
                ly + 12.0,
                11.0,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(left_w - 28.0),
            );
            c.draw_text(
                "and Steam Input gamepads via read-only OS input APIs.",
                x + 14.0,
                ly + 28.0,
                11.0,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(left_w - 28.0),
            );
            ly += 44.0;
        }

        // Right column: Custom keycap remaps
        let mut ry = start_y;
        draw_space_header(
            c,
            right_x,
            ry,
            right_w,
            30.0,
            "Custom keybinds · remap displayed keycaps",
            None,
            false,
            font,
        );
        let rb_r = Rect::new(right_x + right_w - 12.0 - 94.0, ry + 3.0, 94.0, 24.0);
        draw_button(
            c,
            rb_r,
            "Reset binds",
            font,
            ButtonStyle::Standard,
            self.is_hovered(rb_r, true),
            is_kbm,
        );
        if is_kbm {
            self.hit_regions.push(HitRegion {
                rect: rb_r,
                id: HitId::ResetKeybindsBtn,
                in_scroll_body: true,
            });
        }
        ry += 42.0;

        if is_kbm {
            let slot_labels: [(&str, &str); 8] = [
                ("Q", "Q · Power / Drop"),
                ("E", "E · Ability 1"),
                ("R", "R · Reload / Drop"),
                ("F", "F · Ability 2"),
                ("SHIFT", "SHIFT · Run"),
                ("CTRL", "CTRL · Crouch / Power"),
                ("ALT", "ALT · Secondary"),
                ("SPACE", "SPACE · Action / Vault"),
            ];
            for &slot in REBINDABLE_SLOTS {
                let lbl = slot_labels
                    .iter()
                    .find(|s| s.0 == slot)
                    .map(|s| s.1)
                    .unwrap_or(slot);
                ry = self.draw_dropdown_row_in(
                    c,
                    right_x,
                    ry,
                    right_w,
                    lbl,
                    DropdownId::KeybindSlot(slot.to_string()),
                    110.0,
                    config,
                    None,
                    None,
                    font,
                );
            }
        } else {
            c.draw_text(
                "Switch Input layout to Keyboard & Mouse to remap displayed KBM keycaps.",
                right_x + 14.0,
                ry + 12.0,
                11.0,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(right_w - 28.0),
            );
            ry += 32.0;
        }

        ly.max(ry) + 12.0
    }

    // ── Tab 3: Moonwalk Coach ────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_moonwalk_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let left_w = (w * 0.54).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;

        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = start_y;
        draw_space_header(
            c,
            x,
            ly,
            left_w - 1.0,
            30.0,
            "Moonwalk Teacher · passive A↔D / stick rhythm coach",
            None,
            false,
            font,
        );
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show Moonwalk Coach overlay",
            "show_moonwalk",
            config.show_moonwalk,
            font,
        );
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Target hold per side (ms)",
            190.0,
            SliderId::MoonwalkTargetMs,
            config.moonwalk_target_ms as f64,
            et_core::moonwalk::MIN_MOONWALK_TARGET_MS as f64,
            et_core::moonwalk::MAX_MOONWALK_TARGET_MS as f64,
            &format!("{} ms", config.moonwalk_target_ms),
            None,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Auto-hide overlay when idle (S or W + A↔D)",
            "moonwalk_auto_hide",
            config.moonwalk_auto_hide,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Only track while moonwalking (S / W + A↔D)",
            "moonwalk_only_with_s",
            config.moonwalk_only_with_s,
            font,
        );
        ly += 8.0;

        let reset_r = Rect::new(x + 14.0, ly, 160.0, 28.0);
        let pos_r = Rect::new(reset_r.x + reset_r.w + 8.0, ly, 174.0, 28.0);
        draw_button(
            c,
            reset_r,
            "Reset Moonwalk PB",
            font,
            ButtonStyle::Standard,
            self.is_hovered(reset_r, true),
            true,
        );
        draw_button(
            c,
            pos_r,
            "Position / Scale in Layout →",
            font,
            ButtonStyle::Standard,
            self.is_hovered(pos_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: reset_r,
            id: HitId::ResetMoonwalkBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: pos_r,
            id: HitId::JumpLayoutItem("moonwalk"),
            in_scroll_body: true,
        });
        ly += 40.0;

        // Right column: Rhythm guide
        let mut ry = start_y;
        draw_space_header(c, right_x, ry, right_w, 30.0, "Timing guide (100% passive)", None, false, font);
        ry += 44.0;
        let tips = [
            ("Wiggle Skill-Check bar", "Switch A ↔ D right as the needle enters the green Great Zone.", ET_GOOD),
            ("Back & forward moonwalk", "Supports both S + A↔D (rear) and W + A↔D (forward-looking).", ET_SURVIVOR),
            ("Zero running noise", "Normal W + A running stays hidden; arms on first rapid A↔D flip.", ET_AMBER),
            ("Controller support", "Tracks rear & front left-stick wobble in Xbox / PS mode.", ET_BLOOD),
        ];
        for (head, desc, col) in tips {
            c.fill_rect(right_x + 14.0, ry + 3.0, 3.0, 30.0, (col.0, col.1, col.2, 0.95));
            c.draw_text(
                head,
                right_x + 24.0,
                ry + 10.0,
                11.5,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                font,
                true,
                TextAlign::Left,
                false,
                Some(right_w - 38.0),
            );
            c.draw_text(
                desc,
                right_x + 24.0,
                ry + 26.0,
                10.5,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(right_w - 38.0),
            );
            ry += 46.0;
        }

        ly.max(ry) + 12.0
    }

    // ── Tab 4: Stats & Recent Form (Account Token with Ctrl+V + Paste) ───────

    #[allow(clippy::too_many_arguments)]
    fn render_history_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));

        // Top band: Account link (full width)
        let mut y = start_y;
        draw_space_header(
            c,
            x,
            y,
            w,
            30.0,
            "Entity Tracker account link · OS keyring (Ctrl+V or Paste supported)",
            None,
            false,
            font,
        );
        y += 40.0;

        let remove_w = 78.0_f32;
        let save_w = 122.0_f32;
        let peek_w = 34.0_f32;
        let paste_w = 64.0_f32;
        let remove_r = Rect::new(x + w - 14.0 - remove_w, y, remove_w, 28.0);
        let save_r = Rect::new(remove_r.x - 6.0 - save_w, y, save_w, 28.0);
        let peek_r = Rect::new(save_r.x - 6.0 - peek_w, y, peek_w, 28.0);
        let paste_r = Rect::new(peek_r.x - 6.0 - paste_w, y, paste_w, 28.0);
        let entry_r = Rect::new(x + 14.0, y, (paste_r.x - 6.0 - (x + 14.0)).max(160.0), 28.0);

        let placeholder = if self.has_saved_token {
            "Token stored in system keyring (et_…) — paste a new token to replace"
        } else {
            "Paste personal token et_… (Ctrl+V or click Paste)"
        };
        draw_text_entry(
            c,
            entry_r,
            &self.token_buffer,
            placeholder,
            self.token_masked,
            self.focused_field == Some(TextFieldId::ApiToken),
            font,
        );
        draw_button(
            c,
            paste_r,
            "Paste",
            font,
            ButtonStyle::Standard,
            self.is_hovered(paste_r, true),
            true,
        );
        draw_button(
            c,
            peek_r,
            if self.token_masked { "○" } else { "●" },
            font,
            ButtonStyle::Standard,
            self.is_hovered(peek_r, true),
            true,
        );
        draw_button(
            c,
            save_r,
            "Save to keyring",
            font,
            ButtonStyle::Primary,
            self.is_hovered(save_r, true),
            self.keyring_available,
        );
        draw_button(
            c,
            remove_r,
            "Remove",
            font,
            ButtonStyle::Danger,
            self.is_hovered(remove_r, true),
            self.keyring_available && self.has_saved_token,
        );
        self.hit_regions.push(HitRegion {
            rect: entry_r,
            id: HitId::TextField(TextFieldId::ApiToken),
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: paste_r,
            id: HitId::TokenPasteBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: peek_r,
            id: HitId::TokenPeekBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: save_r,
            id: HitId::TokenSaveBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: remove_r,
            id: HitId::TokenClearBtn,
            in_scroll_body: true,
        });

        let status_line = if !self.history_status.is_empty() {
            self.history_status.as_str()
        } else if !self.keyring_available {
            "System keyring unavailable — set ENTITY_TRACKER_TOKEN in your environment"
        } else if self.has_saved_token {
            "Stored in OS keyring — never written to config.toml"
        } else {
            "Create a token at app.entity-tracker.com › Settings › API tokens (read:matches + read:stats)"
        };
        c.draw_text(
            status_line,
            x + 14.0,
            y + 42.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(w - 28.0),
        );
        y += 58.0;
        c.fill_rect(x, y, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        y += 1.0;

        // Bottom 2-column split: Left = Recent form strip, Right = Home stats & streaks board
        let left_w = (w * 0.47).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;
        let rem_h = (body_h - (y - start_y)).max(120.0);
        c.fill_rect(
            right_x - 1.0,
            y,
            1.0,
            rem_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = y;
        draw_space_header(c, x, ly, left_w - 1.0, 30.0, "Recent form strip", None, false, font);
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show Recent Form strip overlay",
            "show_history",
            config.show_history,
            font,
        );
        ly = self.draw_dropdown_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Match role filter",
            DropdownId::HistoryRole,
            210.0,
            config,
            None,
            None,
            font,
        );
        ly = self.draw_dropdown_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Result colours",
            DropdownId::HistoryPalette,
            210.0,
            config,
            None,
            None,
            font,
        );
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Trials shown",
            120.0,
            SliderId::HistoryLimit,
            config.history_limit as f64,
            5.0,
            45.0,
            &format!("{}", config.history_limit),
            None,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show header (Recent form · W–L)",
            "history_header",
            config.history_header,
            font,
        );

        let mut ry = y;
        draw_space_header(
            c,
            right_x,
            ry,
            right_w,
            30.0,
            "Home stats & streaks board · mix & match",
            None,
            false,
            font,
        );
        ry += 42.0;

        ry = self.draw_switch_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Show Home Stats Board overlay",
            "show_stats",
            config.show_stats,
            font,
        );
        ry = self.draw_dropdown_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Stats timeframe (read:stats)",
            DropdownId::StatsPeriod,
            156.0,
            config,
            None,
            None,
            font,
        );
        let stat_switches: [(&str, &'static str, bool); 7] = [
            ("Overall streak (Current · High / Low)", "stats_show_overall", config.stats_show_overall),
            ("Survivor streak & escape %", "stats_show_survivor", config.stats_show_survivor),
            ("Killer streak & win %", "stats_show_killer", config.stats_show_killer),
            ("Today's session card (W–L · Best run)", "stats_show_session", config.stats_show_session),
            ("Recent Survivor form strip", "stats_show_recent_survivor", config.stats_show_recent_survivor),
            ("Recent Killer form strip", "stats_show_recent_killer", config.stats_show_recent_killer),
            ("Top Killer matchups strip (API)", "stats_show_matchups", config.stats_show_matchups),
        ];
        for (lbl, field, val) in stat_switches {
            ry = self.draw_switch_row_in(c, right_x, ry, right_w, lbl, field, val, font);
        }

        ly.max(ry) + 12.0
    }

    // ── Tab 5: Chase Stopwatch ───────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_chase_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let left_w = (w * 0.54).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;

        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = start_y;
        draw_space_header(c, x, ly, left_w - 1.0, 30.0, "Chase stopwatch", None, false, font);
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show Chase stopwatch overlay",
            "show_chase",
            config.show_chase,
            font,
        );
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Recent chase chips shown",
            190.0,
            SliderId::ChaseLimit,
            config.chase_limit as f64,
            1.0,
            15.0,
            &format!("{}", config.chase_limit),
            None,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Summary strip (# · avg · best)",
            "chase_stats",
            config.chase_stats,
            font,
        );
        ly += 8.0;

        let clr_r = Rect::new(x + 14.0, ly, 152.0, 28.0);
        let lay_r = Rect::new(clr_r.x + clr_r.w + 8.0, ly, 174.0, 28.0);
        draw_button(
            c,
            clr_r,
            "Clear chase session",
            font,
            ButtonStyle::Standard,
            self.is_hovered(clr_r, true),
            true,
        );
        draw_button(
            c,
            lay_r,
            "Position / Scale in Layout →",
            font,
            ButtonStyle::Standard,
            self.is_hovered(lay_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: clr_r,
            id: HitId::ClearChasesBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: lay_r,
            id: HitId::JumpLayoutItem("chase"),
            in_scroll_body: true,
        });
        ly += 40.0;

        let mut ry = start_y;
        draw_space_header(c, right_x, ry, right_w, 30.0, "Active Chase shortcuts", None, false, font);
        self.draw_controls_jump_btn(c, right_x, ry, right_w, font);
        ry += 42.0;

        ry = Self::draw_shortcut_chip(c, right_x, ry, right_w, "Start / stop chase", &config.chase_toggle_key, font);
        ry = Self::draw_shortcut_chip(c, right_x, ry, right_w, "Cancel current chase", &config.chase_cancel_key, font);
        ry = Self::draw_shortcut_chip(c, right_x, ry, right_w, "Reset session history", &config.chase_reset_key, font);

        ly.max(ry) + 12.0
    }

    // ── Tab 6: Recording & Clips ─────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_recording_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let left_w = (w * 0.54).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;

        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = start_y;
        draw_space_header(c, x, ly, left_w - 1.0, 30.0, "Automatic trial capture", None, false, font);
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show recording badge & enable hotkey",
            "show_recording",
            config.show_recording,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Auto-record from Dead by Daylight audio",
            "record_auto_audio",
            config.record_auto_audio,
            font,
        );
        ly = self.draw_dropdown_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Start capture on",
            DropdownId::AutoStartMode,
            274.0,
            config,
            None,
            None,
            font,
        );
        let min_m = (config.record_min_seconds as f64 / 60.0 * 10.0).round() / 10.0;
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Auto-delete clips shorter than (min)",
            220.0,
            SliderId::RecordMinMinutes,
            min_m,
            0.0,
            10.0,
            &format!("{min_m:.1}"),
            None,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Auto-tag clips with OCR map & API result (.meta.json)",
            "record_auto_tag_clips",
            config.record_auto_tag_clips,
            font,
        );
        c.draw_text(
            "Stops when you leave the post-trial tally screen — dodged lobbies & short clips delete automatically.",
            x + 14.0,
            ly + 12.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(left_w - 28.0),
        );
        ly += 26.0;
        if !self.record_status_note.is_empty() {
            let connected = self.record_status_note.contains("Connected");
            let col = if connected { ET_GOOD } else { ET_TEXT_DIM };
            c.draw_text(
                &self.record_status_note,
                x + 14.0,
                ly + 10.0,
                10.5,
                (col.0, col.1, col.2, 1.0),
                font,
                connected,
                TextAlign::Left,
                false,
                Some(left_w - 28.0),
            );
            ly += 22.0;
        }

        let mut ry = start_y;
        draw_space_header(c, right_x, ry, right_w, 30.0, "Duration cues & shortcuts", None, false, font);
        self.draw_controls_jump_btn(c, right_x, ry, right_w, font);
        ry += 42.0;

        ry = self.draw_slider_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Amber cue after (min)",
            168.0,
            SliderId::RecordWarnMinutes,
            config.record_warn_minutes as f64,
            1.0,
            30.0,
            &format!("{}", config.record_warn_minutes),
            None,
            font,
        );
        ry = self.draw_slider_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Idle remind after (sec)",
            168.0,
            SliderId::RecordIdleSeconds,
            config.record_idle_remind_sec as f64,
            15.0,
            600.0,
            &format!("{}", config.record_idle_remind_sec),
            None,
            font,
        );
        ry += 10.0;
        c.fill_rect(
            right_x,
            ry,
            right_w,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        ry += 12.0;

        ry = Self::draw_shortcut_chip(
            c,
            right_x,
            ry,
            right_w,
            "Manual start / stop capture",
            &config.record_toggle_key,
            font,
        );
        ry = Self::draw_shortcut_chip(
            c,
            right_x,
            ry,
            right_w,
            "Stamp highlight bookmark",
            &config.highlight_bookmark_key,
            font,
        );

        ly.max(ry) + 12.0
    }

    // ── Tab 7: Callout Maps ──────────────────────────────────────────────────

    #[allow(clippy::too_many_arguments)]
    fn render_maps_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
        font: &str,
    ) -> f32 {
        let left_w = (w * 0.48).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;

        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(
            right_x - 1.0,
            start_y,
            1.0,
            body_h,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        let mut ly = start_y;
        draw_space_header(
            c,
            x,
            ly,
            left_w - 1.0,
            30.0,
            "Comp clock callout overlay",
            None,
            false,
            font,
        );
        ly += 42.0;

        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show map callout overlay",
            "show_map",
            config.show_map,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Auto-detect map on trial spawn (audio + OCR)",
            "map_auto_detect",
            config.map_auto_detect,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Include Custom / Comp map variants",
            "map_custom_variants",
            config.map_custom_variants,
            font,
        );
        ly = self.draw_switch_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Show personal API map winrate badge in header",
            "map_show_api_stats",
            config.map_show_api_stats,
            font,
        );
        ly = self.draw_dropdown_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Display style",
            DropdownId::MapDisplayMode,
            210.0,
            config,
            catalog,
            map_state,
            font,
        );
        let map_pct = (config.map_alpha * 100.0).round();
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Map opacity (%)",
            162.0,
            SliderId::MapAlpha,
            map_pct,
            0.0,
            100.0,
            &format!("{}%", map_pct as i32),
            None,
            font,
        );
        let clk_pct = (config.map_clock_alpha * 100.0).round();
        ly = self.draw_slider_row_in(
            c,
            x,
            ly,
            left_w - 1.0,
            "Clock dial opacity (%)",
            162.0,
            SliderId::MapClockAlpha,
            clk_pct,
            0.0,
            100.0,
            &format!("{}%", clk_pct as i32),
            None,
            font,
        );

        // Right column top: Live map preview & override
        let mut ry = start_y;
        draw_space_header(c, right_x, ry, right_w, 30.0, "Live map preview & override", None, false, font);
        ry += 40.0;

        let dd_w = (right_w - 108.0).max(200.0);
        ry = self.draw_dropdown_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Realm",
            DropdownId::MapRealm,
            dd_w,
            config,
            catalog,
            map_state,
            font,
        );
        ry = self.draw_dropdown_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Map",
            DropdownId::MapName,
            dd_w,
            config,
            catalog,
            map_state,
            font,
        );
        ry = self.draw_dropdown_row_in(
            c,
            right_x,
            ry,
            right_w,
            "Variant",
            DropdownId::MapVariant,
            dd_w,
            config,
            catalog,
            map_state,
            font,
        );

        let bw = ((right_w - 28.0 - 18.0) / 4.0).floor();
        let btns: [(&str, HitId); 4] = [
            ("180° Flip", HitId::MapFlipBtn),
            ("Waiting", HitId::MapIdleBtn),
            ("Scan OCR", HitId::MapRescanBtn),
            ("Sync catalog", HitId::SyncCatalogBtn),
        ];
        for (i, (lbl, id)) in btns.into_iter().enumerate() {
            let br = Rect::new(right_x + 14.0 + i as f32 * (bw + 6.0), ry, bw, 28.0);
            draw_button(
                c,
                br,
                lbl,
                font,
                ButtonStyle::Standard,
                self.is_hovered(br, true),
                true,
            );
            self.hit_regions.push(HitRegion {
                rect: br,
                id,
                in_scroll_body: true,
            });
        }
        ry += 38.0;

        let map_status = if !self.map_status_note.is_empty() {
            self.map_status_note.clone()
        } else if let Some(st) = map_state {
            if st.active && !st.hidden_in_match {
                if let Some(cat) = catalog {
                    if let Some(r) = cat.realms.get(st.realm_idx) {
                        if let Some(m) = r.maps.get(st.map_idx) {
                            if let Some(v) = m.variants.get(st.variant_idx) {
                                let flip = if st.flipped_180 { " · 180° flipped" } else { "" };
                                format!("Active: {} ({}){flip}", v.title, r.short_name)
                            } else {
                                "Active".to_string()
                            }
                        } else {
                            "Active".to_string()
                        }
                    } else {
                        "Active".to_string()
                    }
                } else {
                    "Active".to_string()
                }
            } else if st.active && st.hidden_in_match {
                format!(
                    "Hidden in trial ({} to show)",
                    format_hotkey_label(&config.map_hide_key)
                )
            } else {
                format!(
                    "Waiting for trial · press {} or pick above",
                    format_hotkey_label(&config.map_picker_key)
                )
            }
        } else {
            "Waiting for trial".to_string()
        };
        c.draw_text(
            &map_status,
            right_x + 14.0,
            ry + 8.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(right_w - 28.0),
        );
        ry += 26.0;

        // Right column bottom: Active Callout shortcuts summary (dynamically reflects user's Controls!)
        c.fill_rect(
            right_x,
            ry,
            right_w,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        ry += 1.0;
        draw_space_header(c, right_x, ry, right_w, 30.0, "Active Callout shortcuts", None, false, font);
        self.draw_controls_jump_btn(c, right_x, ry, right_w, font);
        ry += 38.0;

        let summary: [(String, &str); 9] = [
            (
                format!(
                    "{} / {}",
                    format_hotkey_label(&config.map_picker_key),
                    format_hotkey_label(&config.map_picker_alt_key)
                ),
                "Type-to-filter picker",
            ),
            (format_hotkey_label(&config.map_mode_cycle_key), "Cycle Box / Clock / Min / Zen"),
            (format_hotkey_label(&config.map_flip_key), "180° clock & shack flip"),
            (format_hotkey_label(&config.map_hide_key), "Hide / show in trial"),
            (format_hotkey_label(&config.map_rescan_key), "Scan spawn banner (OCR)"),
            (format_hotkey_label(&config.map_idle_key), "Reset to waiting"),
            (
                format!(
                    "{} / {}",
                    format_hotkey_label(&config.map_prev_realm_key),
                    format_hotkey_label(&config.map_next_realm_key)
                ),
                "Prev / next Realm",
            ),
            (
                format!(
                    "{} / {}",
                    format_hotkey_label(&config.map_prev_map_key),
                    format_hotkey_label(&config.map_next_map_key)
                ),
                "Prev / next Map",
            ),
            (
                format!(
                    "{} / {}",
                    format_hotkey_label(&config.map_prev_variant_key),
                    format_hotkey_label(&config.map_next_variant_key)
                ),
                "Prev / next Variant",
            ),
        ];
        for (keys, desc) in summary {
            c.draw_text(
                &keys,
                right_x + 14.0,
                ry + 10.0,
                10.5,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                font,
                true,
                TextAlign::Left,
                false,
                Some(124.0),
            );
            c.draw_text(
                desc,
                right_x + 144.0,
                ry + 10.0,
                10.5,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(right_w - 158.0),
            );
            ry += 22.0;
        }

        ly.max(ry) + 12.0
    }

    // ── Tab 8: Controls (All 19 Hotkeys — Click & Press Any Key) ─────────────

    #[allow(clippy::too_many_arguments)]
    fn draw_hotkey_bind_row(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        y: f32,
        w: f32,
        label: &str,
        field: &'static str,
        config: &Config,
        conflicts: &HashMap<String, usize>,
        font: &str,
    ) -> f32 {
        let row_h = 30.0_f32;
        let listening = self.listening_hotkey == Some(field);
        let current = config.hotkey_field(field);
        let has_conflict = !current.is_empty() && conflicts.get(current).copied().unwrap_or(0) > 1;

        let clr_w = 26.0_f32;
        let key_w = 104.0_f32;
        let clr_r = Rect::new(x + w - 14.0 - clr_w, y + 2.0, clr_w, 26.0);
        let key_r = Rect::new(clr_r.x - 4.0 - key_w, y + 2.0, key_w, 26.0);

        let badge_reserve = if has_conflict { 68.0 } else { 0.0 };
        c.draw_text(
            label,
            x + 14.0,
            y + row_h * 0.5,
            11.5,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((key_r.x - x - 20.0 - badge_reserve).max(80.0)),
        );

        if has_conflict {
            let br = Rect::new(key_r.x - 66.0, y + 6.0, 60.0, 18.0);
            c.fill_rect(
                br.x,
                br.y,
                br.w,
                br.h,
                (ET_AMBER.0, ET_AMBER.1, ET_AMBER.2, 0.18),
            );
            c.stroke_rect(
                br.x + 0.5,
                br.y + 0.5,
                br.w - 1.0,
                br.h - 1.0,
                (ET_AMBER.0, ET_AMBER.1, ET_AMBER.2, 0.85),
                1.0,
            );
            c.draw_text(
                "CONFLICT",
                br.x + br.w * 0.5,
                br.y + br.h * 0.5,
                8.5,
                (ET_AMBER.0, ET_AMBER.1, ET_AMBER.2, 1.0),
                font,
                true,
                TextAlign::Center,
                false,
                None,
            );
        }

        let btn_lbl = if listening {
            "Press key…".to_string()
        } else {
            format_hotkey_label(current)
        };
        let style = if listening {
            ButtonStyle::Primary
        } else {
            ButtonStyle::Standard
        };
        draw_button(
            c,
            key_r,
            &btn_lbl,
            font,
            style,
            self.is_hovered(key_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: key_r,
            id: HitId::BindHotkey(field),
            in_scroll_body: true,
        });

        draw_button(
            c,
            clr_r,
            "×",
            font,
            ButtonStyle::Standard,
            self.is_hovered(clr_r, true),
            !current.is_empty(),
        );
        if !current.is_empty() {
            self.hit_regions.push(HitRegion {
                rect: clr_r,
                id: HitId::ClearHotkey(field),
                in_scroll_body: true,
            });
        }

        y + row_h + 4.0
    }

    #[allow(clippy::too_many_arguments)]
    fn render_controls_tab(
        &mut self,
        c: &mut Canvas<'_>,
        x: f32,
        start_y: f32,
        w: f32,
        body_h: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        c.fill_rect(x, start_y, w, body_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        let conflicts = Self::hotkey_conflict_counts(config);
        let conflict_groups = conflicts.values().filter(|&&n| n > 1).count();

        // Top info bar
        let bar_h = 36.0_f32;
        c.fill_rect(
            x,
            start_y,
            w,
            bar_h,
            (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0),
        );
        c.fill_rect(
            x,
            start_y + bar_h - 1.0,
            w,
            1.0,
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );
        let hint = if let Some(field) = self.listening_hotkey {
            format!("Listening for [{field}] — press ANY key (F1–F12, Numpad, PgUp/PgDn, letters, M4/M5) · ESC cancels")
        } else if conflict_groups > 0 {
            format!("Click any keycap to rebind · {conflict_groups} hotkey conflict(s) detected (highlighted in amber)")
        } else {
            "Click any shortcut button, then press ANY key to rebind · Click × to unbind · ESC cancels"
                .to_string()
        };
        let hint_col = if self.listening_hotkey.is_some() {
            ET_BLOOD
        } else if conflict_groups > 0 {
            ET_AMBER
        } else {
            ET_TEXT_DIM
        };
        c.draw_text(
            &hint,
            x + 14.0,
            start_y + bar_h * 0.5,
            11.0,
            (hint_col.0, hint_col.1, hint_col.2, 1.0),
            font,
            self.listening_hotkey.is_some() || conflict_groups > 0,
            TextAlign::Left,
            false,
            Some(w - 166.0),
        );

        let reset_r = Rect::new(x + w - 14.0 - 132.0, start_y + 5.0, 132.0, 26.0);
        draw_button(
            c,
            reset_r,
            "Reset all controls",
            font,
            ButtonStyle::Standard,
            self.is_hovered(reset_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: reset_r,
            id: HitId::ResetAllHotkeysBtn,
            in_scroll_body: true,
        });

        let col_top = start_y + bar_h;
        let left_w = (w * 0.5).floor();
        let right_x = x + left_w;
        let right_w = w - left_w;
        c.fill_rect(
            right_x - 1.0,
            col_top,
            1.0,
            (body_h - bar_h).max(120.0),
            (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
        );

        // Left Column: Global & Recording + Chase + Callout Modes (10 bindings)
        let mut ly = col_top;
        draw_space_header(c, x, ly, left_w - 1.0, 28.0, "Global & Recording", None, true, font);
        ly += 36.0;
        for (lbl, field) in [
            ("Show / hide Settings window", "settings_hotkey"),
            ("Quit Entity Tracker HUD", "quit_hotkey"),
            ("Manual start / stop recording", "record_toggle_key"),
            ("Stamp highlight bookmark", "highlight_bookmark_key"),
        ] {
            ly = self.draw_hotkey_bind_row(c, x, ly, left_w - 1.0, lbl, field, config, &conflicts, font);
        }

        ly += 4.0;
        draw_space_header(c, x, ly, left_w - 1.0, 28.0, "Chase Stopwatch", None, true, font);
        ly += 36.0;
        for (lbl, field) in [
            ("Start / stop chase", "chase_toggle_key"),
            ("Cancel current chase", "chase_cancel_key"),
            ("Reset chase session", "chase_reset_key"),
        ] {
            ly = self.draw_hotkey_bind_row(c, x, ly, left_w - 1.0, lbl, field, config, &conflicts, font);
        }

        ly += 4.0;
        draw_space_header(c, x, ly, left_w - 1.0, 28.0, "Callout Overlay Modes", None, true, font);
        ly += 36.0;
        for (lbl, field) in [
            ("Open type-to-filter map picker", "map_picker_key"),
            ("Alternate map picker key", "map_picker_alt_key"),
            ("Cycle display mode (Box/Clock/Min/Zen)", "map_mode_cycle_key"),
            ("Hide / show callout map in trial", "map_hide_key"),
        ] {
            ly = self.draw_hotkey_bind_row(c, x, ly, left_w - 1.0, lbl, field, config, &conflicts, font);
        }

        // Right Column: Callout Map Navigation & Actions (9 bindings)
        let mut ry = col_top;
        draw_space_header(
            c,
            right_x,
            ry,
            right_w,
            28.0,
            "Callout Map Navigation & Actions",
            None,
            true,
            font,
        );
        ry += 36.0;
        for (lbl, field) in [
            ("180° clock & shack flip", "map_flip_key"),
            ("Scan spawn banner now (OCR)", "map_rescan_key"),
            ("Reset map to waiting (idle)", "map_idle_key"),
            ("Previous Realm", "map_prev_realm_key"),
            ("Next Realm", "map_next_realm_key"),
            ("Previous Map", "map_prev_map_key"),
            ("Next Map", "map_next_map_key"),
            ("Previous Variant", "map_prev_variant_key"),
            ("Next Variant", "map_next_variant_key"),
        ] {
            ry = self.draw_hotkey_bind_row(c, right_x, ry, right_w, lbl, field, config, &conflicts, font);
        }

        ly.max(ry) + 12.0
    }
}

fn uikey_to_hotkey_token(key: UiKey) -> Option<String> {
    match key {
        UiKey::Enter => Some("ENTER".to_string()),
        UiKey::Backspace => Some("BACKSPACE".to_string()),
        UiKey::Delete => Some("DELETE".to_string()),
        UiKey::Tab => Some("TAB".to_string()),
        UiKey::Home => Some("HOME".to_string()),
        UiKey::End => Some("END".to_string()),
        UiKey::Left => Some("LEFT".to_string()),
        UiKey::Right => Some("RIGHT".to_string()),
        UiKey::Up => Some("UP".to_string()),
        UiKey::Down => Some("DOWN".to_string()),
        UiKey::Char(' ') => Some("SPACE".to_string()),
        UiKey::Char(ch) => {
            let s = ch.to_ascii_uppercase().to_string();
            if is_valid_hotkey(&s) {
                Some(s)
            } else {
                None
            }
        }
        UiKey::Escape => None,
    }
}

/// Convenience helper: render Settings UI into a fresh `WINDOW_WIDTH × WINDOW_HEIGHT` Pixmap.
pub fn render_settings_pixmap(
    ui: &mut SettingsUi,
    text: &mut TextEngine,
    config: &Config,
    catalog: Option<&MapCatalog>,
    map_state: Option<&MapCalloutState>,
) -> Pixmap {
    let mut pm = Pixmap::new(ui.width.max(1), ui.height.max(1)).expect("settings pixmap");
    ui.render(&mut pm, text, config, catalog, map_state);
    pm
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_all_eight_tabs_without_scroll_and_supports_paste_resize_and_controls() {
        let mut cfg = Config::default();
        let cat = et_core::map_callout::load_embedded_catalog();
        let mut map_st = MapCalloutState::new(cat.clone(), false);
        let mut ui = SettingsUi::new(&cfg, vec!["DP-1".into(), "DP-2".into(), "HDMI-A-1".into()], true);
        let mut text = TextEngine::new();

        // Every single tab must render at full size with ZERO vertical overflow (no scroll needed!)
        for &(tab, label) in SettingsTab::ALL {
            ui.active_tab = tab;
            let pm = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
            assert_eq!(pm.width(), WINDOW_WIDTH);
            assert_eq!(pm.height(), WINDOW_HEIGHT);
            assert_eq!(
                ui.max_scroll_y, 0.0,
                "Tab '{label}' overflowed vertically (max_scroll_y={})",
                ui.max_scroll_y
            );
            assert!(pm.pixels().iter().any(|p| p.alpha() == 255));
        }

        // Verify Linux permission banner + Grant button works
        ui.input_access.has_access = false;
        ui.active_tab = SettingsTab::Layout;
        let _ = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
        let grant_rect = ui
            .hit_regions
            .iter()
            .find(|r| r.id == HitId::GrantInputAccessBtn)
            .expect("grant button present")
            .rect;
        let actions = ui.handle_event(
            UiEvent::PointerDown {
                x: grant_rect.x + 10.0,
                y: grant_rect.y + 10.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert_eq!(actions, vec![SettingsAction::GrantInputAccess]);
        ui.input_access.has_access = true;

        // Layout tab: toggle Stats switch & drag-resize selected overlay via bottom-right grip handle
        let _ = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
        let stats_sw = ui
            .hit_regions
            .iter()
            .find(|r| r.id == HitId::Switch("show_stats"))
            .expect("stats switch present")
            .rect;
        assert!(!cfg.show_stats);
        let actions = ui.handle_event(
            UiEvent::PointerDown {
                x: stats_sw.x + 5.0,
                y: stats_sw.y + 5.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert!(cfg.show_stats);
        assert_eq!(actions, vec![SettingsAction::ConfigChanged("show_stats".into())]);

        // Direct corner resize handle on selected Input overlay box
        let cr = ui.canvas_rect;
        let (bx, by, bw, bh) = canvas_box_for_item(
            &cfg,
            "input",
            cr.w as f64,
            cr.h as f64,
            ui.monitor_size.0,
            ui.monitor_size.1,
            &ui.overlay_dims,
        );
        let gx = cr.x + (bx + bw - 2.0) as f32;
        let gy = cr.y + (by + bh - 2.0) as f32;
        let _ = ui.handle_event(
            UiEvent::PointerDown {
                x: gx,
                y: gy,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        let resize_actions = ui.handle_event(
            UiEvent::PointerMove {
                x: gx + 30.0,
                y: gy + 15.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert!(
            resize_actions.contains(&SettingsAction::ConfigChanged("scale".into())),
            "Expected direct corner resize to update scale, got {resize_actions:?}"
        );
        assert!(cfg.scale > 1.0);
        let _ = ui.handle_event(
            UiEvent::PointerUp {
                x: gx + 30.0,
                y: gy + 15.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );

        // Stats & Form tab: focus API token field, verify Ctrl+V requests paste & UiEvent::Paste populates token
        ui.active_tab = SettingsTab::History;
        let _ = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
        let tok_rect = ui
            .hit_regions
            .iter()
            .find(|r| r.id == HitId::TextField(TextFieldId::ApiToken))
            .expect("api token field present")
            .rect;
        let _ = ui.handle_event(
            UiEvent::PointerDown {
                x: tok_rect.x + 12.0,
                y: tok_rect.y + 10.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        let ctrl_v_actions = ui.handle_event(
            UiEvent::KeyDown {
                key: UiKey::Char('v'),
                mods: Modifiers {
                    ctrl: true,
                    ..Default::default()
                },
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert_eq!(ctrl_v_actions, vec![SettingsAction::RequestPaste]);
        assert!(ui.token_buffer.is_empty(), "Ctrl+V must not insert literal 'v'");

        let _ = ui.handle_event(
            UiEvent::Paste("  et_live_test_token_12345 \n".to_string()),
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert_eq!(ui.token_buffer, "et_live_test_token_12345");

        // Controls tab: click Callout flip binding & rebind it to PGUP
        ui.active_tab = SettingsTab::Controls;
        let _ = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
        let flip_rect = ui
            .hit_regions
            .iter()
            .find(|r| r.id == HitId::BindHotkey("map_flip_key"))
            .expect("map_flip_key button present")
            .rect;
        let _ = ui.handle_event(
            UiEvent::PointerDown {
                x: flip_rect.x + 10.0,
                y: flip_rect.y + 10.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert!(ui.is_capturing_hotkey());
        let bind_actions = ui.capture_hotkey_token("PGUP", &mut cfg);
        assert_eq!(
            bind_actions,
            vec![SettingsAction::ConfigChanged("map_flip_key".into())]
        );
        assert_eq!(cfg.map_flip_key, "PGUP");
        assert!(!ui.is_capturing_hotkey());
    }
}
