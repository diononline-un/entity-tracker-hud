//! Pure-Rust 0 px Seamless Tiling Obsidian Settings UI (`656 × 736`) built directly on `et-render`.
//!
//! Renders pixel-identically on Linux (Wayland `xdg_toplevel` / X11) and Windows (`CreateWindowExW` +
//! `StretchDIBits`) with zero GTK, tkinter, or GPU dependencies, and is 100% headlessly testable.

pub mod events;
pub mod widgets;

use std::collections::HashMap;

use et_core::chase::F_KEYS;
use et_core::colors::{
    is_valid_hex, parse_hex_default, ET_BG, ET_BLOOD, ET_BORDER, ET_BORDER_STRONG, ET_PANEL,
    ET_PANEL_2, ET_TEXT, ET_TEXT_BRIGHT, ET_TEXT_DIM,
};
use et_core::config::{
    normalize_key_bindings, Config, BINDABLE_KEYS, INPUT_MODES, MAP_DISPLAY_MODES, REBINDABLE_SLOTS,
};
use et_core::history::{HISTORY_ROLES, PALETTES, STATS_PERIODS};
use et_core::map_callout::{MapCalloutState, MapCatalog};
use et_core::position::{anchor_origin, origin_to_ratios};
use et_core::recorder::AUTO_START_MODES;
use et_core::VERSION;
use et_render::canvas::{Canvas, TextAlign, TextEngine};
use et_render::settings_canvas::{
    canvas_height_for_monitor, compute_canvas_drag_ratios, draw_monitor_canvas, get_item_scale,
    hit_test_canvas_item, hit_test_canvas_snap, item_enabled, item_origin, set_item_ratios,
    set_item_scale, CANVAS_WIDTH, OVERLAY_ITEMS, SNAP_EDGE_MARGIN_PX, SWATCHES, WINDOW_HEIGHT,
    WINDOW_WIDTH,
};
use et_render::sigil::{draw_hud_sigil, draw_overlays_hub_mark};
use tiny_skia::Pixmap;

use crate::events::{
    InputAccessState, Modifiers, SettingsAction, SettingsTab, UiEvent, UiKey, UpdateBannerState,
};
use crate::widgets::{
    draw_button, draw_dropdown_box, draw_live_pill, draw_popup_menu, draw_slider,
    draw_space_header, draw_switch, draw_text_entry, ButtonStyle, Rect, ET_ACTIVE_BG, ET_DANGER_BG,
    ET_TOPBAR_BG,
};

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

#[derive(Debug, Clone, PartialEq, Eq)]
enum TextFieldId {
    AccentHex,
    ApiToken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DropdownId {
    Monitor,
    SettingsHotkey,
    AutoStartMode,
    RecordToggleKey,
    HighlightBookmarkKey,
    InputMode,
    KeybindSlot(String),
    ChaseToggleKey,
    ChaseCancelKey,
    ChaseResetKey,
    HistoryRole,
    HistoryPalette,
    StatsPeriod,
    MapDisplayMode,
    MapPickerKey,
    MapModeCycleKey,
    MapRealm,
    MapName,
    MapVariant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SliderId {
    MasterScale,
    ItemScale,
    RecordMinMinutes,
    RecordWarnMinutes,
    RecordIdleSeconds,
    PanelAlpha,
    ChaseLimit,
    MoonwalkTargetMs,
    HistoryLimit,
    MapAlpha,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HitId {
    TopbarDrag,
    CloseBtn,
    Tab(SettingsTab),
    UpdateCheckBtn,
    UpdateApplyBtn,
    GrantInputAccessBtn,
    Canvas,
    SelectItem(&'static str),
    Switch(&'static str),
    Slider(SliderId),
    Dropdown(DropdownId),
    TextField(TextFieldId),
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

pub struct SettingsUi {
    pub width: u32,
    pub height: u32,
    pub active_tab: SettingsTab,
    pub selected_item: &'static str,
    pub monitor_size: (i32, i32),
    pub monitor_names: Vec<String>,
    pub overlay_dims: HashMap<&'static str, (i32, i32)>,
    pub has_saved_token: bool,
    pub keyring_available: bool,
    pub history_status: String,
    pub map_status_note: String,
    pub update_banner: UpdateBannerState,
    pub input_access: InputAccessState,
    pub is_linux: bool,

    // Interactive widget state
    scroll_y: [f32; 5],
    max_scroll_y: f32,
    body_rect: Rect,
    canvas_rect: Rect,
    hover_pos: Option<(f32, f32)>,
    hover_canvas_item: Option<&'static str>,
    hover_canvas_snap: Option<&'static str>,
    drag_canvas_item: Option<&'static str>,
    drag_canvas_start_mouse: (f32, f32),
    drag_canvas_start_origin: (f64, f64),
    dragging_slider: Option<(SliderId, Rect)>,
    open_popup: Option<OpenPopup>,
    focused_field: Option<TextFieldId>,
    hex_buffer: String,
    token_buffer: String,
    token_masked: bool,
    hit_regions: Vec<HitRegion>,
    map_variant_indices: Vec<usize>,
}

impl SettingsUi {
    pub fn new(config: &Config, monitor_names: Vec<String>, is_linux: bool) -> Self {
        let mut overlay_dims = HashMap::new();
        overlay_dims.insert("input", (240, 120));
        overlay_dims.insert("history", (160, 56));
        overlay_dims.insert("stats", (346, 108));
        overlay_dims.insert("chase", (240, 62));
        overlay_dims.insert("record", (180, 48));
        overlay_dims.insert("map", (244, 276));

        Self {
            width: WINDOW_WIDTH,
            height: WINDOW_HEIGHT,
            active_tab: SettingsTab::Layout,
            selected_item: "input",
            monitor_size: (2560, 1440),
            monitor_names,
            overlay_dims,
            has_saved_token: false,
            keyring_available: true,
            history_status: String::new(),
            map_status_note: String::new(),
            update_banner: UpdateBannerState {
                busy: false,
                button_label: format!("v{VERSION} · Check updates"),
                visible: false,
                message: String::new(),
                can_apply: false,
                apply_label: "Update & Restart".to_string(),
            },
            input_access: InputAccessState::default(),
            is_linux,
            scroll_y: [0.0; 5],
            max_scroll_y: 0.0,
            body_rect: Rect::new(0.0, 148.0, WINDOW_WIDTH as f32, 536.0),
            canvas_rect: Rect::default(),
            hover_pos: None,
            hover_canvas_item: None,
            hover_canvas_snap: None,
            drag_canvas_item: None,
            drag_canvas_start_mouse: (0.0, 0.0),
            drag_canvas_start_origin: (0.0, 0.0),
            dragging_slider: None,
            open_popup: None,
            focused_field: None,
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
        self.overlay_dims = dims;
    }

    fn tab_idx(tab: SettingsTab) -> usize {
        match tab {
            SettingsTab::Layout => 0,
            SettingsTab::Recording => 1,
            SettingsTab::InputChase => 2,
            SettingsTab::History => 3,
            SettingsTab::Maps => 4,
        }
    }

    fn monitor_labels(&self, config: &Config) -> Vec<String> {
        let mut labels = vec!["Active display".to_string()];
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
            DropdownId::SettingsHotkey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.settings_hotkey).unwrap_or(7),
            ),
            DropdownId::AutoStartMode => (
                AUTO_START_LABELS.iter().map(|s| s.to_string()).collect(),
                AUTO_START_MODES
                    .iter()
                    .position(|&m| m == config.record_auto_start)
                    .unwrap_or(0),
            ),
            DropdownId::RecordToggleKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.record_toggle_key).unwrap_or(3),
            ),
            DropdownId::HighlightBookmarkKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS
                    .iter()
                    .position(|&k| k == config.highlight_bookmark_key)
                    .unwrap_or(6),
            ),
            DropdownId::InputMode => (
                INPUT_MODE_LABELS.iter().map(|s| s.to_string()).collect(),
                INPUT_MODES.iter().position(|&m| m == config.input_mode).unwrap_or(0),
            ),
            DropdownId::KeybindSlot(slot) => {
                let bound = config.bound_key(slot);
                (
                    BINDABLE_KEYS.iter().map(|s| s.to_string()).collect(),
                    BINDABLE_KEYS.iter().position(|&k| k == bound).unwrap_or(0),
                )
            }
            DropdownId::ChaseToggleKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.chase_toggle_key).unwrap_or(5),
            ),
            DropdownId::ChaseCancelKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.chase_cancel_key).unwrap_or(6),
            ),
            DropdownId::ChaseResetKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.chase_reset_key).unwrap_or(9),
            ),
            DropdownId::HistoryRole => (
                HISTORY_ROLE_LABELS.iter().map(|s| s.to_string()).collect(),
                HISTORY_ROLES.iter().position(|&r| r == config.history_role).unwrap_or(0),
            ),
            DropdownId::HistoryPalette => (
                PALETTE_LABELS.iter().map(|s| s.to_string()).collect(),
                PALETTES.iter().position(|&p| p == config.history_palette).unwrap_or(0),
            ),
            DropdownId::StatsPeriod => (
                STATS_PERIOD_LABELS.iter().map(|s| s.to_string()).collect(),
                STATS_PERIODS.iter().position(|&p| p == config.stats_period).unwrap_or(0),
            ),
            DropdownId::MapDisplayMode => (
                MAP_DISPLAY_LABELS.iter().map(|s| s.to_string()).collect(),
                MAP_DISPLAY_MODES
                    .iter()
                    .position(|&m| m == config.map_display_mode)
                    .unwrap_or(0),
            ),
            DropdownId::MapPickerKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.map_picker_key).unwrap_or(4),
            ),
            DropdownId::MapModeCycleKey => (
                F_KEYS.iter().map(|s| s.to_string()).collect(),
                F_KEYS.iter().position(|&k| k == config.map_mode_cycle_key).unwrap_or(3),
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
            DropdownId::SettingsHotkey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.settings_hotkey = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("settings_hotkey".to_string()));
                }
            }
            DropdownId::AutoStartMode => {
                if let Some(&m) = AUTO_START_MODES.get(sel) {
                    config.record_auto_start = m.to_string();
                    actions.push(SettingsAction::ConfigChanged("record_auto_start".to_string()));
                }
            }
            DropdownId::RecordToggleKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.record_toggle_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("record_toggle_key".to_string()));
                }
            }
            DropdownId::HighlightBookmarkKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.highlight_bookmark_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("highlight_bookmark_key".to_string()));
                }
            }
            DropdownId::InputMode => {
                if let Some(&m) = INPUT_MODES.get(sel) {
                    config.input_mode = m.to_string();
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
            DropdownId::ChaseToggleKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.chase_toggle_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("chase_toggle_key".to_string()));
                }
            }
            DropdownId::ChaseCancelKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.chase_cancel_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("chase_cancel_key".to_string()));
                }
            }
            DropdownId::ChaseResetKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.chase_reset_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("chase_reset_key".to_string()));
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
                    actions.push(SettingsAction::ConfigChanged("map_display_mode".to_string()));
                }
            }
            DropdownId::MapPickerKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.map_picker_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("map_picker_key".to_string()));
                }
            }
            DropdownId::MapModeCycleKey => {
                if let Some(&k) = F_KEYS.get(sel) {
                    config.map_mode_cycle_key = k.to_string();
                    actions.push(SettingsAction::ConfigChanged("map_mode_cycle_key".to_string()));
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
        &self,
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
                    actions.push(SettingsAction::ConfigChanged("master_scale".to_string()));
                }
            }
            SliderId::ItemScale => {
                let raw = 0.6 + frac * 1.4;
                let stepped = ((raw / 0.05).round() * 0.05).clamp(0.6, 2.0);
                let rounded = (stepped * 100.0).round() / 100.0;
                if (get_item_scale(config, self.selected_item) - rounded).abs() > 1e-4 {
                    let field = set_item_scale(config, self.selected_item, rounded);
                    actions.push(SettingsAction::ConfigChanged(field.to_string()));
                }
            }
            SliderId::RecordMinMinutes => {
                let raw = frac * 10.0;
                let stepped = ((raw / 0.5).round() * 0.5).clamp(0.0, 10.0);
                let sec = (stepped * 60.0).round() as i32;
                if config.record_min_seconds != sec {
                    config.record_min_seconds = sec;
                    actions.push(SettingsAction::ConfigChanged("record_min_seconds".to_string()));
                }
            }
            SliderId::RecordWarnMinutes => {
                let val = (1.0 + frac * 29.0).round().clamp(1.0, 30.0) as i32;
                if config.record_warn_minutes != val {
                    config.record_warn_minutes = val;
                    actions.push(SettingsAction::ConfigChanged("record_warn_minutes".to_string()));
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
                if (config.panel_alpha - val).abs() > 1e-4 {
                    config.panel_alpha = val;
                    actions.push(SettingsAction::ConfigChanged("panel_alpha".to_string()));
                }
            }
            SliderId::ChaseLimit => {
                let val = (1.0 + frac * 14.0).round().clamp(1.0, 15.0) as i32;
                if config.chase_limit != val {
                    config.chase_limit = val;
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
                    actions.push(SettingsAction::ConfigChanged("moonwalk_target_ms".to_string()));
                }
            }
            SliderId::HistoryLimit => {
                let val = (5.0 + frac * 40.0).round().clamp(5.0, 45.0) as i32;
                if config.history_limit != val {
                    config.history_limit = val;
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
            }
            UiEvent::PointerMove { x, y, mods } => {
                self.hover_pos = Some((x, y));

                if let Some((slider_id, rect)) = self.dragging_slider {
                    self.update_slider_from_x(slider_id, rect, x, config, &mut actions);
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
                    let hit_item = hit_test_canvas_item(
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
                    let hit_snap = if hit_item.is_some() {
                        None
                    } else {
                        hit_test_canvas_snap(lx, ly, cw, ch)
                    };
                    self.hover_canvas_item = hit_item;
                    self.hover_canvas_snap = hit_snap;
                } else {
                    self.hover_canvas_item = None;
                    self.hover_canvas_snap = None;
                }
            }
            UiEvent::PointerUp { .. } => {
                self.drag_canvas_item = None;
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
                let ti = Self::tab_idx(self.active_tab);
                self.scroll_y[ti] = (self.scroll_y[ti] + dy * 42.0).clamp(0.0, self.max_scroll_y);
            }
            UiEvent::PointerDown { x, y, .. } => {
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
                        // Fall through so clicking another control responds immediately
                    }
                }

                // Clear text focus unless clicking inside a text entry
                let hit = self.hit_test(x, y);
                if !matches!(hit.as_ref().map(|h| &h.id), Some(HitId::TextField(_))) {
                    self.focused_field = None;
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
                        if let Some(item_id) = hit_test_canvas_item(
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
                    HitId::Switch(field) => {
                        if Self::toggle_switch_field(field, config) {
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
                            let visible_rows = items.len().min(8);
                            let popup_h = visible_rows as f32 * row_h + 2.0;
                            let popup_w = reg.rect.w.max(150.0).min(self.width as f32 - 20.0);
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
                            st.handle_numpad("KP5", 0.0);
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
                        self.map_status_note = "Syncing callout catalog from entity-tracker.com…".to_string();
                        actions.push(SettingsAction::SyncMapCatalog);
                    }
                    HitId::ResetDefaultsBtn => {
                        *config = Config::default();
                        self.hex_buffer = config.accent.clone();
                        actions.push(SettingsAction::ConfigChanged("reset".to_string()));
                    }
                }
            }
            UiEvent::KeyDown { key, mods } => {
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
                    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
                    match tf {
                        TextFieldId::AccentHex => {
                            self.hex_buffer = clean.chars().take(7).collect();
                            self.apply_hex_if_valid(config, &mut actions);
                        }
                        TextFieldId::ApiToken => {
                            self.token_buffer.push_str(&clean);
                            if self.token_buffer.len() > 256 {
                                self.token_buffer.truncate(256);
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
        if mods.ctrl && matches!(key, UiKey::Char('a') | UiKey::Char('A')) {
            match tf {
                TextFieldId::AccentHex => self.hex_buffer.clear(),
                TextFieldId::ApiToken => self.token_buffer.clear(),
            }
            return;
        }
        match tf {
            TextFieldId::AccentHex => match key {
                UiKey::Backspace => {
                    self.hex_buffer.pop();
                    self.apply_hex_if_valid(config, actions);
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

        // Refresh allowed map variant indices for dropdown selection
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
        c.fill_rect(0.0, 0.0, w, topbar_h, (ET_TOPBAR_BG.0, ET_TOPBAR_BG.1, ET_TOPBAR_BG.2, 1.0));
        c.fill_rect(0.0, topbar_h - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        self.hit_regions.push(HitRegion {
            rect: Rect::new(0.0, 0.0, w, topbar_h),
            id: HitId::TopbarDrag,
            in_scroll_body: false,
        });

        draw_hud_sigil(&mut c, 27.0, topbar_h * 0.5, 20.0, true);
        let w_ent = c.draw_text(
            "ENTITY",
            44.0,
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
            44.0 + w_ent + 5.0,
            topbar_h * 0.5,
            12.5,
            (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
            &font,
            true,
            TextAlign::Left,
            false,
            None,
        );
        let badge_x = 44.0 + w_ent + 5.0 + w_trk + 8.0;
        let badge_r = Rect::new(badge_x, topbar_h * 0.5 - 9.0, 34.0, 18.0);
        c.fill_rect(badge_r.x, badge_r.y, badge_r.w, badge_r.h, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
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

        let close_r = Rect::new(w - 42.0, 6.0, 32.0, 32.0);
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

        let mon_r = Rect::new(close_r.x - 144.0, 7.0, 136.0, 30.0);
        let (mon_items, mon_sel) =
            self.current_dropdown_options(&DropdownId::Monitor, config, catalog, map_state);
        let mon_label = mon_items.get(mon_sel).map(|s| s.as_str()).unwrap_or("Active display");
        draw_dropdown_box(
            &mut c,
            mon_r,
            mon_label,
            &font,
            self.is_hovered(mon_r, false),
            matches!(self.open_popup.as_ref().map(|p| &p.id), Some(DropdownId::Monitor)),
        );
        self.hit_regions.push(HitRegion {
            rect: mon_r,
            id: HitId::Dropdown(DropdownId::Monitor),
            in_scroll_body: false,
        });

        let pill_r = Rect::new(mon_r.x - 104.0, 9.0, 96.0, 26.0);
        draw_live_pill(&mut c, pill_r, self.has_saved_token, &font);

        // ── 2. Docked 5-tab HubDockNav (36 px) ───────────────────────────────
        let tab_y = topbar_h;
        let tab_h = 36.0_f32;
        let tab_count = SettingsTab::ALL.len() as f32;
        let tab_w = w / tab_count;
        c.fill_rect(0.0, tab_y, w, tab_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        for (idx, &(tab, title)) in SettingsTab::ALL.iter().enumerate() {
            let rx = (idx as f32 * tab_w).floor();
            let rw = if idx + 1 == SettingsTab::ALL.len() {
                w - rx
            } else {
                ((idx + 1) as f32 * tab_w).floor() - rx
            };
            let tr = Rect::new(rx, tab_y, rw, tab_h);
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
            if idx + 1 < SettingsTab::ALL.len() {
                c.fill_rect(
                    tr.x + tr.w - 1.0,
                    tr.y,
                    1.0,
                    tr.h,
                    (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
                );
            }
            if active {
                c.fill_rect(
                    tr.x,
                    tr.y + tr.h - 2.0,
                    tr.w,
                    2.0,
                    (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
                );
            }
            let fg = if active || hov { ET_TEXT_BRIGHT } else { ET_TEXT };
            c.draw_text(
                title,
                tr.x + tr.w * 0.5,
                tr.y + tr.h * 0.5,
                12.0,
                (fg.0, fg.1, fg.2, 1.0),
                &font,
                true,
                TextAlign::Center,
                false,
                None,
            );
            self.hit_regions.push(HitRegion {
                rect: tr,
                id: HitId::Tab(tab),
                in_scroll_body: false,
            });
        }
        c.fill_rect(0.0, tab_y + tab_h - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // ── 3. PageHead band ─────────────────────────────────────────────────
        let mut head_y = tab_y + tab_h;
        let show_input_banner = self.is_linux && !self.input_access.has_access;
        let head_h = 66.0
            + if self.update_banner.visible { 40.0 } else { 0.0 }
            + if show_input_banner { 44.0 } else { 0.0 };
        c.fill_rect(0.0, head_y, w, head_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));

        draw_overlays_hub_mark(&mut c, 16.0, head_y + 11.0, 22.0);
        c.draw_text(
            "Desktop Overlays",
            46.0,
            head_y + 22.0,
            17.5,
            (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
            &font,
            true,
            TextAlign::Left,
            false,
            None,
        );

        let upd_btn_w = 198.0_f32;
        let upd_btn_r = Rect::new(w - 16.0 - upd_btn_w, head_y + 8.0, upd_btn_w, 28.0);
        draw_button(
            &mut c,
            upd_btn_r,
            &self.update_banner.button_label,
            &font,
            ButtonStyle::Standard,
            self.is_hovered(upd_btn_r, false),
            !self.update_banner.busy,
        );
        self.hit_regions.push(HitRegion {
            rect: upd_btn_r,
            id: HitId::UpdateCheckBtn,
            in_scroll_body: false,
        });

        c.draw_text(
            "Position every HUD element, auto-record full trials, view 1–12 clock callouts & sync form",
            16.0,
            head_y + 49.0,
            11.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            &font,
            false,
            TextAlign::Left,
            false,
            Some(w - 32.0),
        );

        let mut banner_y = head_y + 62.0;
        if self.update_banner.visible {
            let br = Rect::new(16.0, banner_y, w - 32.0, 32.0);
            c.fill_rect(br.x, br.y, br.w, br.h, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
            c.stroke_rect(
                br.x + 0.5,
                br.y + 0.5,
                br.w - 1.0,
                br.h - 1.0,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
                1.0,
            );
            let msg_max = if self.update_banner.can_apply {
                br.w - 178.0
            } else {
                br.w - 18.0
            };
            c.draw_text(
                &self.update_banner.message,
                br.x + 10.0,
                br.y + br.h * 0.5,
                11.0,
                (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
                &font,
                false,
                TextAlign::Left,
                false,
                Some(msg_max),
            );
            if self.update_banner.can_apply {
                let ar = Rect::new(br.x + br.w - 160.0, br.y + 3.0, 156.0, 26.0);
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
            banner_y += 38.0;
        }

        if show_input_banner {
            let br = Rect::new(16.0, banner_y, w - 32.0, 34.0);
            c.fill_rect(br.x, br.y, br.w, br.h, (ET_DANGER_BG.0, ET_DANGER_BG.1, ET_DANGER_BG.2, 1.0));
            c.stroke_rect(
                br.x + 0.5,
                br.y + 0.5,
                br.w - 1.0,
                br.h - 1.0,
                (ET_BLOOD.0, ET_BLOOD.1, ET_BLOOD.2, 1.0),
                1.0,
            );
            c.draw_text(
                &self.input_access.message,
                br.x + 10.0,
                br.y + br.h * 0.5,
                10.5,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                &font,
                false,
                TextAlign::Left,
                false,
                Some(br.w - 156.0),
            );
            let btn_lbl = if self.input_access.busy {
                "Authorizing…"
            } else {
                "Grant input access"
            };
            let gr = Rect::new(br.x + br.w - 138.0, br.y + 4.0, 134.0, 26.0);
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
        }
        head_y += head_h;
        c.fill_rect(0.0, head_y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // ── 4. Scrollable Space-Board Body ───────────────────────────────────
        let footer_h = 50.0_f32;
        let body_h = (h - head_y - footer_h).max(120.0);
        self.body_rect = Rect::new(0.0, head_y, w, body_h);
        let ti = Self::tab_idx(self.active_tab);
        let scroll = self.scroll_y[ti];

        let mut content_end_y = head_y - scroll;
        c.with_clip(0.0, head_y, w, body_h, |cc| {
            content_end_y = match self.active_tab {
                SettingsTab::Layout => self.render_layout_tab(cc, head_y - scroll, w, config, &font),
                SettingsTab::Recording => {
                    self.render_recording_tab(cc, head_y - scroll, w, config, &font)
                }
                SettingsTab::InputChase => {
                    self.render_input_chase_tab(cc, head_y - scroll, w, config, &font)
                }
                SettingsTab::History => {
                    self.render_history_tab(cc, head_y - scroll, w, config, &font)
                }
                SettingsTab::Maps => {
                    self.render_maps_tab(cc, head_y - scroll, w, config, catalog, map_state, &font)
                }
            };
        });

        let content_h = (content_end_y - (head_y - scroll)).max(0.0);
        self.max_scroll_y = (content_h - body_h).max(0.0);
        if self.scroll_y[ti] > self.max_scroll_y {
            self.scroll_y[ti] = self.max_scroll_y;
        }

        // Scrollbar thumb when body overflows
        if self.max_scroll_y > 1.0 {
            let track_h = body_h - 8.0;
            let thumb_h = (track_h * (body_h / content_h.max(1.0))).max(28.0);
            let frac = (self.scroll_y[ti] / self.max_scroll_y).clamp(0.0, 1.0);
            let thumb_y = head_y + 4.0 + (track_h - thumb_h) * frac;
            c.fill_rect(
                w - 5.0,
                thumb_y,
                3.0,
                thumb_h,
                (ET_BORDER_STRONG.0, ET_BORDER_STRONG.1, ET_BORDER_STRONG.2, 0.75),
            );
        }

        // ── 5. Footer (50 px) ────────────────────────────────────────────────
        let fy = h - footer_h;
        c.fill_rect(0.0, fy, w, footer_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        c.fill_rect(0.0, fy, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        let status_txt = format!(
            "Changes apply live · press {} anywhere to show/hide Settings",
            config.settings_hotkey
        );
        c.draw_text(
            &status_txt,
            16.0,
            fy + footer_h * 0.5,
            10.0,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            &font,
            false,
            TextAlign::Left,
            false,
            Some(w - 346.0),
        );

        let done_r = Rect::new(w - 16.0 - 66.0, fy + 10.0, 66.0, 30.0);
        let quit_r = Rect::new(done_r.x - 8.0 - 98.0, fy + 10.0, 98.0, 30.0);
        let reset_r = Rect::new(quit_r.x - 8.0 - 124.0, fy + 10.0, 124.0, 30.0);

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

    fn draw_switch_row(
        &mut self,
        c: &mut Canvas<'_>,
        y: f32,
        w: f32,
        label: &str,
        field: &'static str,
        value: bool,
        font: &str,
    ) -> f32 {
        let row_h = 30.0_f32;
        c.draw_text(
            label,
            16.0,
            y + row_h * 0.5,
            12.0,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(w - 84.0),
        );
        let sw_r = Rect::new(w - 16.0 - 40.0, y + 5.0, 40.0, 20.0);
        draw_switch(c, sw_r, value, self.is_hovered(sw_r, true));
        self.hit_regions.push(HitRegion {
            rect: Rect::new(16.0, y, w - 32.0, row_h),
            id: HitId::Switch(field),
            in_scroll_body: true,
        });
        y + row_h + 4.0
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_slider_row(
        &mut self,
        c: &mut Canvas<'_>,
        y: f32,
        w: f32,
        label: &str,
        slider_id: SliderId,
        val: f64,
        min: f64,
        max: f64,
        val_txt: &str,
        right_btn: Option<(&str, HitId, f32)>,
        font: &str,
    ) -> f32 {
        let row_h = 30.0_f32;
        let label_w = if right_btn.is_some() { 136.0 } else { 250.0 };
        c.draw_text(
            label,
            16.0,
            y + row_h * 0.5,
            12.0,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(label_w - 6.0),
        );
        let right_reserve = right_btn.as_ref().map(|b| b.2 + 10.0).unwrap_or(0.0);
        let slider_x = 16.0 + label_w;
        let slider_w = (w - 16.0 - right_reserve - slider_x).max(110.0);
        let sr = Rect::new(slider_x, y + 3.0, slider_w, 24.0);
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
            let br = Rect::new(w - 16.0 - bw, y + 1.0, bw, 28.0);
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
    fn draw_dropdown_row(
        &mut self,
        c: &mut Canvas<'_>,
        y: f32,
        w: f32,
        label: &str,
        dd_id: DropdownId,
        dd_w: f32,
        extra_btn: Option<(&str, HitId, f32)>,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
        font: &str,
    ) -> f32 {
        let row_h = 30.0_f32;
        let extra_reserve = extra_btn.as_ref().map(|b| b.2 + 8.0).unwrap_or(0.0);
        let dd_x = w - 16.0 - extra_reserve - dd_w;
        c.draw_text(
            label,
            16.0,
            y + row_h * 0.5,
            12.0,
            (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some((dd_x - 24.0).max(80.0)),
        );
        let dr = Rect::new(dd_x, y, dd_w, 28.0);
        let (items, sel) = self.current_dropdown_options(&dd_id, config, catalog, map_state);
        let shown = items.get(sel).map(|s| s.as_str()).unwrap_or("—");
        let is_open = self.open_popup.as_ref().map(|p| &p.id) == Some(&dd_id);
        draw_dropdown_box(c, dr, shown, font, self.is_hovered(dr, true), is_open);
        self.hit_regions.push(HitRegion {
            rect: dr,
            id: HitId::Dropdown(dd_id),
            in_scroll_body: true,
        });
        if let Some((btn_lbl, btn_id, bw)) = extra_btn {
            let br = Rect::new(w - 16.0 - bw, y, bw, 28.0);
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

    fn render_layout_tab(
        &mut self,
        c: &mut Canvas<'_>,
        start_y: f32,
        w: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let mut y = start_y;

        // Space 1: Live-Verschieber Monitor Canvas + Element Tiles
        let space_start = y;
        let canvas_w = CANVAS_WIDTH.min((w as u32).saturating_sub(32));
        let canvas_h = canvas_height_for_monitor(self.monitor_size.0, self.monitor_size.1, canvas_w);
        let grid_rows = (OVERLAY_ITEMS.len() + 2) / 3;
        let grid_h = grid_rows as f32 * 34.0 + (grid_rows.saturating_sub(1)) as f32 * 4.0;
        let space_h = 32.0 + 12.0 + canvas_h as f32 + 12.0 + grid_h + 12.0;
        c.fill_rect(0.0, space_start, w, space_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(
            c,
            0.0,
            y,
            w,
            32.0,
            "Display layout · drag freely or click snap points",
            Some("Hold Shift to bypass snap"),
            true,
            font,
        );
        y += 44.0;

        let cx = ((w - canvas_w as f32) * 0.5).floor();
        self.canvas_rect = Rect::new(cx, y, canvas_w as f32, canvas_h as f32);
        draw_monitor_canvas(
            c,
            cx,
            y,
            canvas_w as f32,
            canvas_h as f32,
            config,
            self.monitor_size.0,
            self.monitor_size.1,
            &self.overlay_dims,
            self.selected_item,
            self.hover_canvas_item,
            self.hover_canvas_snap,
        );
        self.hit_regions.push(HitRegion {
            rect: self.canvas_rect,
            id: HitId::Canvas,
            in_scroll_body: true,
        });
        y += canvas_h as f32 + 12.0;

        // 3-column Overlay selector tiles + live visibility switches
        let grid_w = w - 32.0;
        let gap = 4.0_f32;
        let cell_w = ((grid_w - gap * 2.0) / 3.0).floor();
        let cell_h = 34.0_f32;
        let toggle_map: [(&str, &'static str); 7] = [
            ("input", "show_input"),
            ("history", "show_history"),
            ("stats", "show_stats"),
            ("chase", "show_chase"),
            ("record", "show_recording"),
            ("map", "show_map"),
            ("moonwalk", "show_moonwalk"),
        ];
        for (idx, &(item_id, label_text, _rgb)) in OVERLAY_ITEMS.iter().enumerate() {
            let col = (idx % 3) as f32;
            let row = (idx / 3) as f32;
            let tx = 16.0 + col * (cell_w + gap);
            let ty = y + row * (cell_h + gap);
            let tile_r = Rect::new(tx, ty, cell_w, cell_h);
            c.fill_rect(tile_r.x, tile_r.y, tile_r.w, tile_r.h, (ET_PANEL_2.0, ET_PANEL_2.1, ET_PANEL_2.2, 1.0));
            c.stroke_rect(
                tile_r.x + 0.5,
                tile_r.y + 0.5,
                tile_r.w - 1.0,
                tile_r.h - 1.0,
                (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0),
                1.0,
            );

            let sel_w = cell_w - 50.0;
            let sel_r = Rect::new(tx + 1.0, ty + 1.0, sel_w, cell_h - 2.0);
            draw_button(
                c,
                sel_r,
                label_text,
                font,
                ButtonStyle::TileSelect {
                    active: self.selected_item == item_id,
                },
                self.is_hovered(sel_r, true),
                true,
            );
            self.hit_regions.push(HitRegion {
                rect: sel_r,
                id: HitId::SelectItem(item_id),
                in_scroll_body: true,
            });

            let field = toggle_map
                .iter()
                .find(|t| t.0 == item_id)
                .map(|t| t.1)
                .unwrap_or("show_input");
            let sw_r = Rect::new(tx + cell_w - 42.0, ty + 7.0, 36.0, 20.0);
            draw_switch(c, sw_r, item_enabled(config, item_id), self.is_hovered(sw_r, true));
            self.hit_regions.push(HitRegion {
                rect: Rect::new(tx + sel_w + 1.0, ty, cell_w - sel_w - 1.0, cell_h),
                id: HitId::Switch(field),
                in_scroll_body: true,
            });
        }
        y = space_start + space_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 2: Scale & Global Shortcut
        let s2_start = y;
        let s2_h = 32.0 + 12.0 + 36.0 * 3.0 + 12.0;
        c.fill_rect(0.0, s2_start, w, s2_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Scale & quick shortcut", None, true, font);
        y += 44.0;

        y = self.draw_slider_row(
            c,
            y,
            w,
            "Master scale (all)",
            SliderId::MasterScale,
            config.master_scale,
            0.6,
            2.0,
            &format!("{:.2}", config.master_scale),
            Some(("1.0×", HitId::MasterResetBtn, 72.0)),
            font,
        );

        let sel_name = match self.selected_item {
            "history" => "Form",
            "stats" => "Stats",
            "chase" => "Chase",
            "record" => "REC",
            "map" => "Map",
            _ => "Input",
        };
        let item_sc = get_item_scale(config, self.selected_item);
        y = self.draw_slider_row(
            c,
            y,
            w,
            &format!("Element: {sel_name}"),
            SliderId::ItemScale,
            item_sc,
            0.6,
            2.0,
            &format!("{:.2}", item_sc),
            Some(("Match all", HitId::EqualizeScalesBtn, 86.0)),
            font,
        );

        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Show / hide Settings shortcut (global)",
            DropdownId::SettingsHotkey,
            92.0,
            None,
            config,
            None,
            None,
            font,
        );
        let _ = y;
        let end = s2_start + s2_h;
        c.fill_rect(0.0, end - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        end
    }

    fn render_recording_tab(
        &mut self,
        c: &mut Canvas<'_>,
        start_y: f32,
        w: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let mut y = start_y;

        // Space 1: Automatic trial capture
        let s1_start = y;
        let s1_h = 32.0 + 12.0 + 34.0 * 2.0 + 36.0 * 2.0 + 36.0 + 12.0;
        c.fill_rect(0.0, s1_start, w, s1_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Automatic trial capture", None, false, font);
        y += 44.0;

        y = self.draw_switch_row(
            c,
            y,
            w,
            "Show recording badge & enable hotkey",
            "show_recording",
            config.show_recording,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Auto-record from Dead by Daylight audio",
            "record_auto_audio",
            config.record_auto_audio,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Start capture on",
            DropdownId::AutoStartMode,
            310.0,
            None,
            config,
            None,
            None,
            font,
        );
        let min_m = (config.record_min_seconds as f64 / 60.0 * 10.0).round() / 10.0;
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Auto-delete clips shorter than (min, 0 = off)",
            SliderId::RecordMinMinutes,
            min_m,
            0.0,
            10.0,
            &format!("{min_m:.1}"),
            None,
            font,
        );
        c.draw_text(
            "Stops when you leave the post-trial tally screen — dodged lobbies & short clips delete automatically.",
            16.0,
            y + 12.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(w - 32.0),
        );
        y = s1_start + s1_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 2: Manual override, bookmarks & duration cues
        let s2_start = y;
        let s2_h = 32.0 + 12.0 + 36.0 * 4.0 + 34.0 + 14.0;
        c.fill_rect(0.0, s2_start, w, s2_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Manual override, bookmarks & duration cues", None, false, font);
        y += 44.0;

        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Manual start / stop hotkey",
            DropdownId::RecordToggleKey,
            92.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Highlight bookmark hotkey (stamps clip time)",
            DropdownId::HighlightBookmarkKey,
            92.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Auto-tag clips with OCR map & API result (.meta.json)",
            "record_auto_tag_clips",
            config.record_auto_tag_clips,
            font,
        );
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Amber duration cue after (minutes)",
            SliderId::RecordWarnMinutes,
            config.record_warn_minutes as f64,
            1.0,
            30.0,
            &format!("{}", config.record_warn_minutes),
            None,
            font,
        );
        let _ = self.draw_slider_row(
            c,
            y,
            w,
            "Pulse idle reminder after (seconds, manual mode)",
            SliderId::RecordIdleSeconds,
            config.record_idle_remind_sec as f64,
            15.0,
            600.0,
            &format!("{}", config.record_idle_remind_sec),
            None,
            font,
        );

        let end = s2_start + s2_h;
        c.fill_rect(0.0, end - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        end
    }

    fn render_input_chase_tab(
        &mut self,
        c: &mut Canvas<'_>,
        start_y: f32,
        w: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let mut y = start_y;
        let is_kbm = config.input_mode == "kbm";

        // Space 1: Input HUD & surface
        let s1_start = y;
        let toggles_h = if is_kbm { 108.0 } else { 32.0 };
        let s1_h = 32.0 + 12.0 + 34.0 + 36.0 + 36.0 + 36.0 + toggles_h + 12.0;
        c.fill_rect(0.0, s1_start, w, s1_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Input HUD & surface", None, false, font);
        y += 44.0;

        y = self.draw_switch_row(c, y, w, "Show input overlay", "show_input", config.show_input, font);
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Input layout",
            DropdownId::InputMode,
            210.0,
            None,
            config,
            None,
            None,
            font,
        );

        // Swatches + hex entry
        let mut sx = 16.0_f32;
        for (idx, &hex) in SWATCHES.iter().enumerate() {
            let sr = Rect::new(sx, y + 2.0, 24.0, 24.0);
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
            sx += 31.0;
        }
        let hex_r = Rect::new(w - 16.0 - 96.0, y, 96.0, 28.0);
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
        y += 36.0;

        let alpha_pct = (config.panel_alpha * 100.0).round();
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Card background opacity (%)",
            SliderId::PanelAlpha,
            alpha_pct,
            0.0,
            100.0,
            &format!("{}", alpha_pct as i32),
            None,
            font,
        );

        if is_kbm {
            let items: [(&str, &'static str, bool); 6] = [
                ("Number row 1–5", "show_numbers", config.show_numbers),
                ("Killer & extra keys", "show_extra_keys", config.show_extra_keys),
                ("Mouse cluster", "show_mouse", config.show_mouse),
                ("Scroll wheel & M3", "show_scroll", config.show_scroll),
                ("Thumb button M4", "show_m4", config.show_m4),
                ("Thumb button M5", "show_m5", config.show_m5),
            ];
            let col_w = (w - 32.0 - 24.0) * 0.5;
            for (idx, (lbl, field, val)) in items.iter().enumerate() {
                let col = (idx % 2) as f32;
                let row = (idx / 2) as f32;
                let rx = 16.0 + col * (col_w + 24.0);
                let ry = y + row * 34.0;
                c.draw_text(
                    lbl,
                    rx,
                    ry + 15.0,
                    11.5,
                    (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
                    font,
                    false,
                    TextAlign::Left,
                    false,
                    Some(col_w - 48.0),
                );
                let sw_r = Rect::new(rx + col_w - 40.0, ry + 5.0, 40.0, 20.0);
                draw_switch(c, sw_r, *val, self.is_hovered(sw_r, true));
                self.hit_regions.push(HitRegion {
                    rect: Rect::new(rx, ry, col_w, 30.0),
                    id: HitId::Switch(field),
                    in_scroll_body: true,
                });
            }
        } else {
            c.draw_text(
                "Passive controller overlay — supports Xbox, PlayStation DualSense/DualShock & Steam Input gamepads.",
                16.0,
                y + 14.0,
                10.5,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(w - 32.0),
            );
        }

        y = s1_start + s1_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 2 (KBM only): Custom keybinds
        if is_kbm {
            let s2_start = y;
            let s2_h = 32.0 + 12.0 + 36.0 * 4.0 + 10.0;
            c.fill_rect(0.0, s2_start, w, s2_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
            draw_space_header(
                c,
                0.0,
                y,
                w,
                32.0,
                "Custom keybinds · remap displayed keycaps",
                None,
                true,
                font,
            );
            let rb_r = Rect::new(w - 16.0 - 94.0, y + 3.0, 94.0, 26.0);
            draw_button(
                c,
                rb_r,
                "Reset binds",
                font,
                ButtonStyle::Standard,
                self.is_hovered(rb_r, true),
                true,
            );
            self.hit_regions.push(HitRegion {
                rect: rb_r,
                id: HitId::ResetKeybindsBtn,
                in_scroll_body: true,
            });
            y += 44.0;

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
            let col_w = (w - 32.0 - 18.0) * 0.5;
            for (idx, &slot) in REBINDABLE_SLOTS.iter().enumerate() {
                let col = (idx % 2) as f32;
                let row = (idx / 2) as f32;
                let rx = 16.0 + col * (col_w + 18.0);
                let ry = y + row * 34.0;
                let lbl = slot_labels
                    .iter()
                    .find(|s| s.0 == slot)
                    .map(|s| s.1)
                    .unwrap_or(slot);
                c.draw_text(
                    lbl,
                    rx,
                    ry + 14.0,
                    11.5,
                    (ET_TEXT.0, ET_TEXT.1, ET_TEXT.2, 1.0),
                    font,
                    false,
                    TextAlign::Left,
                    false,
                    Some(col_w - 88.0),
                );
                let dd_id = DropdownId::KeybindSlot(slot.to_string());
                let dr = Rect::new(rx + col_w - 82.0, ry, 82.0, 28.0);
                let is_open = self.open_popup.as_ref().map(|p| &p.id) == Some(&dd_id);
                let bound = config.bound_key(slot);
                draw_dropdown_box(
                    c,
                    dr,
                    &bound,
                    font,
                    self.is_hovered(dr, true),
                    is_open,
                );
                self.hit_regions.push(HitRegion {
                    rect: dr,
                    id: HitId::Dropdown(dd_id),
                    in_scroll_body: true,
                });
            }
            y = s2_start + s2_h;
            c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        }

        // Space 3: Chase stopwatch
        let s3_start = y;
        let s3_h = 32.0 + 12.0 + 36.0 * 4.0 + 34.0 + 12.0;
        c.fill_rect(0.0, s3_start, w, s3_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Chase stopwatch", None, false, font);
        y += 44.0;

        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Start / stop hotkey",
            DropdownId::ChaseToggleKey,
            92.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Cancel current chase",
            DropdownId::ChaseCancelKey,
            92.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Reset session history",
            DropdownId::ChaseResetKey,
            92.0,
            Some(("Clear now", HitId::ClearChasesBtn, 86.0)),
            config,
            None,
            None,
            font,
        );
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Recent chase chips shown",
            SliderId::ChaseLimit,
            config.chase_limit as f64,
            1.0,
            15.0,
            &format!("{}", config.chase_limit),
            None,
            font,
        );
        let _ = self.draw_switch_row(
            c,
            y,
            w,
            "Summary strip (# · avg · best)",
            "chase_stats",
            config.chase_stats,
            font,
        );

        y = s3_start + s3_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 4: Moonwalk Teacher / Rhythm Coach (100% passive timing indicator)
        let s4_start = y;
        let s4_h = 32.0 + 12.0 + 34.0 * 3.0 + 36.0 + 36.0 + 12.0;
        c.fill_rect(0.0, s4_start, w, s4_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(
            c,
            0.0,
            y,
            w,
            32.0,
            "Moonwalk Teacher · passive A↔D / stick rhythm coach",
            None,
            false,
            font,
        );
        y += 44.0;

        y = self.draw_switch_row(
            c,
            y,
            w,
            "Show Moonwalk Coach overlay",
            "show_moonwalk",
            config.show_moonwalk,
            font,
        );
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Target hold per side (ms)",
            SliderId::MoonwalkTargetMs,
            config.moonwalk_target_ms as f64,
            et_core::moonwalk::MIN_MOONWALK_TARGET_MS as f64,
            et_core::moonwalk::MAX_MOONWALK_TARGET_MS as f64,
            &format!("{} ms", config.moonwalk_target_ms),
            None,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Auto-hide overlay when idle (shows on S + strafe)",
            "moonwalk_auto_hide",
            config.moonwalk_auto_hide,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Require S key held (off = dry A↔D practice)",
            "moonwalk_only_with_s",
            config.moonwalk_only_with_s,
            font,
        );

        let reset_mw_r = Rect::new(16.0, y + 2.0, 148.0, 28.0);
        draw_button(
            c,
            reset_mw_r,
            "Reset Moonwalk PB",
            font,
            ButtonStyle::Standard,
            self.is_hovered(reset_mw_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: reset_mw_r,
            id: HitId::ResetMoonwalkBtn,
            in_scroll_body: true,
        });

        let end = s4_start + s4_h;
        c.fill_rect(0.0, end - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        end
    }

    fn render_history_tab(
        &mut self,
        c: &mut Canvas<'_>,
        start_y: f32,
        w: f32,
        config: &Config,
        font: &str,
    ) -> f32 {
        let mut y = start_y;

        // Space 1: Entity Tracker account link
        let s1_start = y;
        let s1_h = 32.0 + 12.0 + 34.0 + 26.0 + 12.0;
        c.fill_rect(0.0, s1_start, w, s1_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Entity Tracker account link", None, false, font);
        y += 44.0;

        let remove_w = 78.0_f32;
        let save_w = 122.0_f32;
        let peek_w = 34.0_f32;
        let remove_r = Rect::new(w - 16.0 - remove_w, y, remove_w, 28.0);
        let save_r = Rect::new(remove_r.x - 6.0 - save_w, y, save_w, 28.0);
        let peek_r = Rect::new(save_r.x - 6.0 - peek_w, y, peek_w, 28.0);
        let entry_r = Rect::new(16.0, y, (peek_r.x - 4.0 - 16.0).max(120.0), 28.0);

        let placeholder = if self.has_saved_token {
            "Token stored in system keyring (et_…)"
        } else {
            "Personal token et_… (read:matches + read:stats)"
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
            ButtonStyle::Standard,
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
            16.0,
            y + 44.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(w - 32.0),
        );
        y = s1_start + s1_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 2: Recent form strip
        let s2_start = y;
        let s2_h = 32.0 + 12.0 + 34.0 * 2.0 + 36.0 * 3.0 + 12.0;
        c.fill_rect(0.0, s2_start, w, s2_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Recent form strip", None, false, font);
        y += 44.0;

        y = self.draw_switch_row(
            c,
            y,
            w,
            "Show Recent Form strip overlay",
            "show_history",
            config.show_history,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Match role filter",
            DropdownId::HistoryRole,
            230.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Result colours",
            DropdownId::HistoryPalette,
            230.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Trials shown",
            SliderId::HistoryLimit,
            config.history_limit as f64,
            5.0,
            45.0,
            &format!("{}", config.history_limit),
            None,
            font,
        );
        let _ = self.draw_switch_row(
            c,
            y,
            w,
            "Show header (Recent form · W–L)",
            "history_header",
            config.history_header,
            font,
        );
        y = s2_start + s2_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 3: Home stats & streaks board (mix & match any element)
        let s3_start = y;
        let s3_h = 32.0 + 12.0 + 34.0 * 8.0 + 36.0 + 12.0;
        c.fill_rect(0.0, s3_start, w, s3_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(
            c,
            0.0,
            y,
            w,
            32.0,
            "Home stats & streaks board · mix & match",
            None,
            false,
            font,
        );
        y += 44.0;

        y = self.draw_switch_row(
            c,
            y,
            w,
            "Show Home Stats Board overlay",
            "show_stats",
            config.show_stats,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Stats timeframe (read:stats for all-time)",
            DropdownId::StatsPeriod,
            150.0,
            None,
            config,
            None,
            None,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Overall streak (Current · High / Low)",
            "stats_show_overall",
            config.stats_show_overall,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Survivor streak & escape % (High / Low)",
            "stats_show_survivor",
            config.stats_show_survivor,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Killer streak & win % (High / Low)",
            "stats_show_killer",
            config.stats_show_killer,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Today's session card (W–L · Best run)",
            "stats_show_session",
            config.stats_show_session,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Recent Survivor form strip",
            "stats_show_recent_survivor",
            config.stats_show_recent_survivor,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Recent Killer form strip",
            "stats_show_recent_killer",
            config.stats_show_recent_killer,
            font,
        );
        let _ = self.draw_switch_row(
            c,
            y,
            w,
            "Top Killer matchups strip (from API matches)",
            "stats_show_matchups",
            config.stats_show_matchups,
            font,
        );

        let end = s3_start + s3_h;
        c.fill_rect(0.0, end - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        end
    }

    #[allow(clippy::too_many_arguments)]
    fn render_maps_tab(
        &mut self,
        c: &mut Canvas<'_>,
        start_y: f32,
        w: f32,
        config: &Config,
        catalog: Option<&MapCatalog>,
        map_state: Option<&MapCalloutState>,
        font: &str,
    ) -> f32 {
        let mut y = start_y;

        // Space 1: Comp clock callout overlay
        let s1_start = y;
        let s1_h = 32.0 + 12.0 + 34.0 * 4.0 + 36.0 * 4.0 + 12.0;
        c.fill_rect(0.0, s1_start, w, s1_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Comp clock callout overlay", None, false, font);
        y += 44.0;

        y = self.draw_switch_row(c, y, w, "Show map callout overlay", "show_map", config.show_map, font);
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Auto-detect map on trial spawn (audio + banner OCR)",
            "map_auto_detect",
            config.map_auto_detect,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Include Custom / Comp map variants",
            "map_custom_variants",
            config.map_custom_variants,
            font,
        );
        y = self.draw_switch_row(
            c,
            y,
            w,
            "Show personal API map winrate badge in header",
            "map_show_api_stats",
            config.map_show_api_stats,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Display style",
            DropdownId::MapDisplayMode,
            230.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );
        let map_pct = (config.map_alpha * 100.0).round();
        y = self.draw_slider_row(
            c,
            y,
            w,
            "Map backdrop opacity (%)",
            SliderId::MapAlpha,
            map_pct,
            0.0,
            100.0,
            &format!("{}", map_pct as i32),
            None,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Type-to-filter picker hotkey",
            DropdownId::MapPickerKey,
            92.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );
        let _ = self.draw_dropdown_row(
            c,
            y,
            w,
            "Cycle display mode hotkey",
            DropdownId::MapModeCycleKey,
            92.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );
        y = s1_start + s1_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 2: Live map preview & override
        let s2_start = y;
        let s2_h = 32.0 + 12.0 + 36.0 * 3.0 + 36.0 + 26.0 + 10.0;
        c.fill_rect(0.0, s2_start, w, s2_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Live map preview & override", None, false, font);
        y += 44.0;

        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Realm",
            DropdownId::MapRealm,
            340.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Map",
            DropdownId::MapName,
            340.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );
        y = self.draw_dropdown_row(
            c,
            y,
            w,
            "Variant",
            DropdownId::MapVariant,
            340.0,
            None,
            config,
            catalog,
            map_state,
            font,
        );

        let flip_r = Rect::new(16.0, y, 98.0, 28.0);
        let idle_r = Rect::new(flip_r.x + flip_r.w + 8.0, y, 114.0, 28.0);
        let scan_r = Rect::new(idle_r.x + idle_r.w + 8.0, y, 134.0, 28.0);
        let sync_r = Rect::new(scan_r.x + scan_r.w + 8.0, y, 126.0, 28.0);
        draw_button(
            c,
            flip_r,
            "180° Flip",
            font,
            ButtonStyle::Standard,
            self.is_hovered(flip_r, true),
            true,
        );
        draw_button(
            c,
            idle_r,
            "Waiting (idle)",
            font,
            ButtonStyle::Standard,
            self.is_hovered(idle_r, true),
            true,
        );
        draw_button(
            c,
            scan_r,
            "Scan banner now",
            font,
            ButtonStyle::Standard,
            self.is_hovered(scan_r, true),
            true,
        );
        draw_button(
            c,
            sync_r,
            "Sync catalog",
            font,
            ButtonStyle::Standard,
            self.is_hovered(sync_r, true),
            true,
        );
        self.hit_regions.push(HitRegion {
            rect: flip_r,
            id: HitId::MapFlipBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: idle_r,
            id: HitId::MapIdleBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: scan_r,
            id: HitId::MapRescanBtn,
            in_scroll_body: true,
        });
        self.hit_regions.push(HitRegion {
            rect: sync_r,
            id: HitId::SyncCatalogBtn,
            in_scroll_body: true,
        });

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
                "Hidden in trial (KP0 to show)".to_string()
            } else {
                format!(
                    "Waiting for trial · press {} or pick above",
                    config.map_picker_key
                )
            }
        } else {
            "Waiting for trial".to_string()
        };
        c.draw_text(
            &map_status,
            16.0,
            y + 42.0,
            10.5,
            (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
            font,
            false,
            TextAlign::Left,
            false,
            Some(w - 32.0),
        );

        y = s2_start + s2_h;
        c.fill_rect(0.0, y - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));

        // Space 3: Numpad blind controls cheat sheet
        let s3_start = y;
        let s3_h = 32.0 + 12.0 + 24.0 * 4.0 + 14.0;
        c.fill_rect(0.0, s3_start, w, s3_h, (ET_PANEL.0, ET_PANEL.1, ET_PANEL.2, 1.0));
        draw_space_header(c, 0.0, y, w, 32.0, "Numpad blind controls (in-game)", None, false, font);
        y += 44.0;

        let bindings: [(&str, &str); 8] = [
            ("KP7 / KP9", "Prev / next Realm"),
            ("KP4 / KP6", "Prev / next Map"),
            ("KP1 / KP3", "Prev / next Variant"),
            ("KP5", "180° clock & shack flip"),
            ("KP8", "Scan spawn banner now"),
            ("KP0", "Hide / show in trial"),
            ("KP2", "Reset to waiting"),
            ("F5 / KP.", "Type-to-filter (1–5 pick)"),
        ];
        let col_w = (w - 32.0 - 18.0) * 0.5;
        for (idx, (keys, desc)) in bindings.iter().enumerate() {
            let col = (idx % 2) as f32;
            let row = (idx / 2) as f32;
            let rx = 16.0 + col * (col_w + 18.0);
            let ry = y + row * 24.0;
            c.draw_text(
                keys,
                rx,
                ry + 10.0,
                10.5,
                (ET_TEXT_BRIGHT.0, ET_TEXT_BRIGHT.1, ET_TEXT_BRIGHT.2, 1.0),
                font,
                true,
                TextAlign::Left,
                false,
                Some(82.0),
            );
            c.draw_text(
                desc,
                rx + 84.0,
                ry + 10.0,
                10.5,
                (ET_TEXT_DIM.0, ET_TEXT_DIM.1, ET_TEXT_DIM.2, 1.0),
                font,
                false,
                TextAlign::Left,
                false,
                Some(col_w - 86.0),
            );
        }

        let end = s3_start + s3_h;
        c.fill_rect(0.0, end - 1.0, w, 1.0, (ET_BORDER.0, ET_BORDER.1, ET_BORDER.2, 1.0));
        end
    }
}

/// Convenience helper: render Settings UI into a fresh `656 × 736` Pixmap.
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
    fn renders_all_five_tabs_and_handles_clicks_and_live_drag() {
        let mut cfg = Config::default();
        let cat = et_core::map_callout::load_embedded_catalog();
        let mut map_st = MapCalloutState::new(cat.clone(), false);
        let mut ui = SettingsUi::new(&cfg, vec!["DP-1".into(), "HDMI-A-1".into()], true);
        ui.input_access.has_access = false; // verify Linux permission banner renders
        let mut text = TextEngine::new();

        for &(tab, _) in SettingsTab::ALL {
            ui.active_tab = tab;
            let pm = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&cat), Some(&map_st));
            assert_eq!(pm.width(), WINDOW_WIDTH);
            assert_eq!(pm.height(), WINDOW_HEIGHT);
            assert!(pm.pixels().iter().any(|p| p.alpha() == 255));
        }

        // Back to Layout tab: click Grant input access banner button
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

        // Toggle Stats overlay switch from Layout tile grid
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

        // Click snap point (center) on Live-Verschieber canvas (uncovered by default overlays)
        let cr = ui.canvas_rect;
        let snap_actions = ui.handle_event(
            UiEvent::PointerDown {
                x: cr.x + cr.w * 0.5,
                y: cr.y + cr.h * 0.5,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert!(snap_actions
            .iter()
            .any(|a| matches!(a, SettingsAction::ConfigChanged(f) if f == "pos_input")));
        assert!(cfg.pos_x.is_some() && cfg.pos_y.is_some());

        // Now drag the centered input box with Shift held (bypass snap)
        let _ = ui.handle_event(
            UiEvent::PointerDown {
                x: cr.x + cr.w * 0.5,
                y: cr.y + cr.h * 0.5,
                mods: Modifiers { shift: true, ..Default::default() },
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        let drag_actions = ui.handle_event(
            UiEvent::PointerMove {
                x: cr.x + cr.w * 0.5 + 45.0,
                y: cr.y + cr.h * 0.5 - 30.0,
                mods: Modifiers { shift: true, ..Default::default() },
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
        assert!(drag_actions
            .iter()
            .any(|a| matches!(a, SettingsAction::ConfigChanged(f) if f == "pos_input")));
        let _ = ui.handle_event(
            UiEvent::PointerUp {
                x: cr.x + cr.w * 0.5 + 45.0,
                y: cr.y + cr.h * 0.5 - 30.0,
                mods: Modifiers::default(),
            },
            &mut cfg,
            Some(&cat),
            Some(&mut map_st),
        );
    }
}
