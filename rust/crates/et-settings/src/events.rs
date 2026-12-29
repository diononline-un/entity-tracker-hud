//! Platform-neutral input events, actions, and UI state types for `et-settings`.

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Modifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiKey {
    Escape,
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Tab,
    Up,
    Down,
    Char(char),
}

#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    PointerMove { x: f32, y: f32, mods: Modifiers },
    PointerDown { x: f32, y: f32, mods: Modifiers },
    PointerUp { x: f32, y: f32, mods: Modifiers },
    PointerLeave,
    Scroll { dx: f32, dy: f32 },
    KeyDown { key: UiKey, mods: Modifiers },
    Paste(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingsAction {
    /// A config field (or `"reset"`, `"all_scales"`, `"all_hotkeys"`, `"pos_<item>"`) changed live.
    ConfigChanged(String),
    /// Ask the host OS to read the system clipboard and dispatch `UiEvent::Paste` into the focused field.
    RequestPaste,
    /// Save personal API token to OS keyring.
    SaveToken(String),
    /// Remove personal API token from OS keyring.
    ClearToken,
    /// Clear current chase session history.
    ResetChases,
    /// Reset Moonwalk Teacher session streak & personal best.
    ResetMoonwalkSession,
    /// Passively sync canonical map callouts JSON from entity-tracker.com.
    SyncMapCatalog,
    /// Map preview / override / flip / idle / rescan triggered.
    MapAction(String),
    /// User clicked "Check updates".
    CheckUpdates,
    /// User clicked "Update to vX & Restart".
    ApplyUpdate,
    /// User clicked "Grant input access" (Linux udev helper).
    GrantInputAccess,
    /// Copy token-free local diagnostics snapshot (OS, monitors, audio, OCR log) to clipboard.
    CopyDiagnostics,
    /// User pressed topbar drag handle — host OS should begin interactive window drag.
    StartWindowDrag,
    /// Hide Settings window (Done / × / Escape).
    HideWindow,
    /// Quit entire HUD application.
    QuitApp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    Layout,
    Input,
    Moonwalk,
    History,
    Chase,
    Recording,
    Maps,
    Controls,
}

impl SettingsTab {
    pub const ALL: &'static [(SettingsTab, &'static str)] = &[
        (SettingsTab::Layout, "Layout"),
        (SettingsTab::Input, "Input"),
        (SettingsTab::Moonwalk, "Moonwalk"),
        (SettingsTab::History, "Stats & Form"),
        (SettingsTab::Chase, "Chase"),
        (SettingsTab::Recording, "Recording"),
        (SettingsTab::Maps, "Callouts"),
        (SettingsTab::Controls, "Controls"),
    ];
}

#[derive(Debug, Clone, Default)]
pub struct UpdateBannerState {
    pub busy: bool,
    pub button_label: String,
    pub visible: bool,
    pub message: String,
    pub can_apply: bool,
    pub apply_label: String,
}

#[derive(Debug, Clone)]
pub struct InputAccessState {
    pub has_access: bool,
    pub busy: bool,
    pub message: String,
}

impl Default for InputAccessState {
    fn default() -> Self {
        Self {
            has_access: true,
            busy: false,
            message: "Input access not granted — enable Linux read access for keyboard, mouse, controller & hotkeys".to_string(),
        }
    }
}
