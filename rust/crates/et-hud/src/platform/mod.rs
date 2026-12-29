//! OS platform abstraction layer (strictly passive user-mode OS APIs per AGENTS.md).

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

use et_settings::events::UiEvent;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayKind {
    Input,
    History,
    Stats,
    Chase,
    Record,
    Map,
    Moonwalk,
}

impl OverlayKind {
    pub const ALL: &'static [OverlayKind] = &[
        OverlayKind::Input,
        OverlayKind::History,
        OverlayKind::Stats,
        OverlayKind::Chase,
        OverlayKind::Record,
        OverlayKind::Map,
        OverlayKind::Moonwalk,
    ];

    pub fn id(self) -> &'static str {
        match self {
            OverlayKind::Input => "input",
            OverlayKind::History => "history",
            OverlayKind::Stats => "stats",
            OverlayKind::Chase => "chase",
            OverlayKind::Record => "record",
            OverlayKind::Map => "map",
            OverlayKind::Moonwalk => "moonwalk",
        }
    }

    pub fn namespace(self) -> &'static str {
        match self {
            OverlayKind::Input => "entity-tracker-hud-input",
            OverlayKind::History => "entity-tracker-hud-history",
            OverlayKind::Stats => "entity-tracker-hud-stats",
            OverlayKind::Chase => "entity-tracker-hud-chase",
            OverlayKind::Record => "entity-tracker-hud-record",
            OverlayKind::Map => "entity-tracker-hud-map",
            OverlayKind::Moonwalk => "entity-tracker-hud-moonwalk",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MonitorInfo {
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub is_primary: bool,
}

impl Default for MonitorInfo {
    fn default() -> Self {
        Self {
            name: "Primary".to_string(),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            is_primary: true,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct OcrCaptureResult {
    /// Candidate OCR text passes in priority order (white-text mask, contrast-inverted, raw 2x).
    pub passes: Vec<String>,
    /// Mean capture luminance (`0.0..=255.0`); values `< 2.0` flag solid-black Exclusive Fullscreen frames.
    pub avg_luma: Option<f64>,
    /// Optional capture or OCR engine diagnostic error.
    pub error: Option<String>,
}

#[allow(dead_code)]
#[derive(Debug, Clone)]
pub enum PlatformEvent {
    /// Passive keyboard key press/release (`Q`, `W`, `E`, `SPACE`, `SHIFT_L`, `1`..`5`, etc.)
    Key { name: String, pressed: bool, source: String },
    /// Passive F-key hotkey press/release (`F1`..`F12`)
    Hotkey { key: String, pressed: bool, source: String },
    /// Passive modifier press/release (`CTRL_L`, `ALT_L`, `META_L`, etc.)
    Modifier { name: String, pressed: bool, source: String },
    /// Passive mouse button (`M1`..`M5`)
    MouseButton { name: String, pressed: bool, source: String },
    /// Passive relative mouse movement
    MouseMotion { dx: f64, dy: f64 },
    /// Passive mouse scroll notch (+1 up, -1 down)
    MouseScroll { direction: i32 },
    /// Passive gamepad button (`SOUTH`, `EAST`, `WEST`, `NORTH`, `LB`, `RB`, `L3`, `R3`, `BACK`, `START`, `DPAD_*`)
    GamepadButton { name: String, pressed: bool, source: String },
    /// Passive gamepad D-pad hat axis (`"X"` or `"Y"`, `-1 | 0 | 1`)
    GamepadHat { axis: &'static str, value: i32, source: String },
    /// Passive gamepad analog stick / trigger axis (`LX`, `LY`, `RX`, `RY`, `LT`, `RT`)
    GamepadAxis { axis: &'static str, value: f64 },
    /// Passive numpad blind-grid keydown (`KP0`..`KP9`, `KPDOT`, `KPENTER`)
    Numpad { key: String },
    /// Passive letter/control keydown for open F5 map picker (`A`..`Z`, `BACKSPACE`, `ENTER`, `ESC`)
    PickerKey { key: String },
    /// Passive per-app Dead by Daylight audio peak/RMS level in dBFS
    AudioSample { dbd_running: bool, level_db: f64, steam_overlay_open: bool },
    /// Completed passive bottom-left screen banner OCR result (all 3 preprocessing passes + luma)
    OcrBannerResult(OcrCaptureResult),
    /// Completed passive HTTPS callout catalog sync from entity-tracker.com
    CatalogSynced { result: Result<(et_core::map_callout::MapCatalog, usize), String> },
    /// Completed background GitHub Releases update check
    UpdateChecked { info: et_core::updater::UpdateInfo, manual: bool },
    /// Completed background 1-click SHA-256 update download & binary apply
    UpdateApplied { result: Result<et_core::updater::UpdateApplyOutcome, String> },
    /// Settings window UI event
    SettingsUi(UiEvent),
    /// Single-instance wake signal or menu "Open Settings": always show & raise Settings window
    ShowSettings,
    /// Smart tray icon click: open & focus Settings if hidden/unfocused, hide only if focused
    TrayActivate,
    /// Global hotkey requested toggling Settings window
    ToggleSettings,
    /// Background monitor / Dead by Daylight window output refresh
    MonitorUpdate {
        monitors: Vec<MonitorInfo>,
        dbd_monitor: Option<String>,
        active_monitor: String,
    },
    /// System tray menu requested toggling an overlay on/off
    TrayToggleOverlay(OverlayKind),
    /// System tray menu requested checking GitHub Releases for updates
    TrayCheckUpdates,
    /// System tray or OS signal requested clean application quit
    Quit,
}

#[derive(Debug, Clone)]
pub struct OverlayFrame {
    pub kind: OverlayKind,
    pub visible: bool,
    /// Global virtual-desktop coordinates (used by X11 & Win32 hosts).
    pub x: i32,
    pub y: i32,
    /// Output-local coordinates within `output_name` (used by Wayland `zwlr_layer_shell_v1`).
    pub local_x: i32,
    pub local_y: i32,
    /// Target display name (e.g. `"DP-1"`, `"DP-2"`, `"HDMI-A-1"`).
    pub output_name: String,
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA pixels (`width * height * 4`), empty when `visible == false` or unchanged.
    pub bgra: Vec<u8>,
    pub pixels_dirty: bool,
}

pub trait PlatformSystem: Send + Sync {
    fn is_linux(&self) -> bool;
    fn read_token(&self) -> (String, bool);
    fn save_token(&self, token: &str) -> (bool, String);
    fn clear_token(&self) -> (bool, String);
    fn check_input_access(&self) -> (bool, String);
    fn grant_input_access(&self) -> (bool, String);
    fn detect_monitors(&self) -> Vec<MonitorInfo>;
    fn active_monitor_name(&self) -> String;
    /// Name of the monitor currently hosting the Dead by Daylight game window, if running.
    fn dbd_monitor_name(&self) -> Option<String> {
        None
    }
    /// Read plain UTF-8 text from the OS clipboard for Settings `Ctrl+V` / Paste button.
    fn read_clipboard_text(&self) -> Option<String> {
        None
    }
    /// Write plain UTF-8 text to the OS clipboard (used by "Copy diagnostics").
    fn write_clipboard_text(&self, _text: &str) -> bool {
        false
    }
    /// Concise, token-free local OS/audio/OCR diagnostics block for bug reports.
    fn platform_diagnostics_summary(&self) -> String {
        String::new()
    }
    #[allow(dead_code)]
    fn is_dbd_focused(&self) -> bool;
    fn capture_banner_ocr(
        &self,
        monitor: &MonitorInfo,
        exclude_screen_rects: &[(i32, i32, i32, i32)],
    ) -> OcrCaptureResult;
    fn start_recording(
        &self,
        min_seconds: i32,
        monitor: &str,
        mic_source: &str,
    ) -> Result<String, String>;
    fn stop_recording(&self, min_seconds: i32) -> Result<String, String>;
    fn is_recording(&self) -> bool;
    /// Human-readable active recording backend label shown in Settings -> Recording.
    fn recorder_backend_label(&self) -> String {
        "Recording".to_string()
    }
    /// True when an external upload queue / post-save hook owns finalized clips (e.g. personal GDrive rclone service).
    fn has_external_post_save_hook(&self) -> bool {
        false
    }
    /// Launch freshly applied executable or Windows MSI installer right before exiting.
    fn launch_updated_binary(
        &self,
        outcome: &et_core::updater::UpdateApplyOutcome,
    ) -> Result<(), String>;
}
