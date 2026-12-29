//! Pure-Rust Linux System Tray (KDE Plasma 6 / Noctalia / Waybar / GNOME AppIndicator)
//! built on `ksni` + `zbus` (100% pure Rust over D-Bus Unix socket — zero libdbus/GTK deps).

use std::sync::mpsc::Sender;

use et_render::canvas::{Canvas, TextEngine};
use et_render::sigil::draw_hud_sigil;
use ksni::blocking::{Handle, TrayMethods};
use ksni::{Icon, MenuItem, ToolTip};
use tiny_skia::Pixmap;

use crate::platform::{OverlayKind, PlatformEvent};

pub struct LinuxTrayHandle {
    _handle: Handle<EntityHudTray>,
}

struct EntityHudTray {
    tx: Sender<PlatformEvent>,
    icon_argb: Vec<u8>,
}

/// Render our canonical 0 px Clairvoyance eye sigil into a crisp 32×32 ARGB32 big-endian tray icon.
fn build_clairvoyance_tray_argb32() -> Vec<u8> {
    let size = 32u32;
    let mut pm = Pixmap::new(size, size).expect("32x32 tray pixmap");
    let mut te = TextEngine::new();
    {
        let mut c = Canvas::new(&mut pm, &mut te, 1.0, 0.0, 0.0);
        // 0 px Obsidian square backing with subtle border so it pops on both dark & light panels
        c.fill_and_stroke_rect(
            1.0,
            1.0,
            30.0,
            30.0,
            (0.035, 0.035, 0.043, 0.98),
            (0.149, 0.149, 0.173, 1.0),
            1.2,
        );
        draw_hud_sigil(&mut c, 16.0, 16.0, 24.0, true);
    }
    // tiny-skia stores premultiplied RGBA; SNI Icon expects network-order (big-endian) ARGB32.
    let src = pm.data();
    let mut argb = Vec::with_capacity(src.len());
    for px in src.chunks_exact(4) {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a == 0 {
            argb.extend_from_slice(&[0, 0, 0, 0]);
        } else if a == 255 {
            argb.extend_from_slice(&[255, r, g, b]);
        } else {
            let af = a as f32 / 255.0;
            let ur = ((r as f32 / af).round().clamp(0.0, 255.0)) as u8;
            let ug = ((g as f32 / af).round().clamp(0.0, 255.0)) as u8;
            let ub = ((b as f32 / af).round().clamp(0.0, 255.0)) as u8;
            argb.extend_from_slice(&[a, ur, ug, ub]);
        }
    }
    argb
}

impl ksni::Tray for EntityHudTray {
    fn id(&self) -> String {
        "entity-tracker-hud".to_string()
    }

    fn title(&self) -> String {
        "Entity Tracker HUD".to_string()
    }

    fn icon_name(&self) -> String {
        "entity-tracker-hud".to_string()
    }

    fn icon_pixmap(&self) -> Vec<Icon> {
        vec![Icon {
            width: 32,
            height: 32,
            data: self.icon_argb.clone(),
        }]
    }

    fn tool_tip(&self) -> ToolTip {
        ToolTip {
            title: "Entity Tracker HUD".to_string(),
            description: "Click or press F8 to toggle Settings".to_string(),
            ..Default::default()
        }
    }

    fn activate(&mut self, _x: i32, _y: i32, _xdg_token: Option<String>) {
        let _ = self.tx.send(PlatformEvent::TrayActivate);
    }

    fn menu(&self) -> Vec<MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: "Open / Focus Settings".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(PlatformEvent::ShowSettings);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Toggle Settings Window".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(PlatformEvent::TrayActivate);
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Toggle Moonwalk Coach".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this
                        .tx
                        .send(PlatformEvent::TrayToggleOverlay(OverlayKind::Moonwalk));
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Toggle Callout Maps".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this
                        .tx
                        .send(PlatformEvent::TrayToggleOverlay(OverlayKind::Map));
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Toggle Home Stats Board".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this
                        .tx
                        .send(PlatformEvent::TrayToggleOverlay(OverlayKind::Stats));
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Check for Updates".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(PlatformEvent::TrayCheckUpdates);
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Quit Entity Tracker HUD".to_string(),
                activate: Box::new(|this: &mut Self, _| {
                    let _ = this.tx.send(PlatformEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

/// Spawn the native Linux StatusNotifierItem tray icon in the background.
/// Gracefully returns `None` when running headless (e.g. Xvfb CI without a session D-Bus).
pub fn spawn_linux_tray(tx: Sender<PlatformEvent>) -> Option<LinuxTrayHandle> {
    if std::env::var_os("DBUS_SESSION_BUS_ADDRESS").is_none() {
        return None;
    }
    let tray = EntityHudTray {
        tx,
        icon_argb: build_clairvoyance_tray_argb32(),
    };
    match tray.spawn() {
        Ok(handle) => Some(LinuxTrayHandle { _handle: handle }),
        Err(_) => None,
    }
}
