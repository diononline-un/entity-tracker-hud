//! Native Wayland `zwlr_layer_shell_v1` overlay & `xdg_toplevel` Settings host via pure-Rust
//! `smithay-client-toolkit` (`default-features = false`, ZERO `libwayland-client.so` or `libxkbcommon.so`!).
//!
//! Binds `zwlr_layer_shell_v1` (`Layer::Overlay`, `Anchor::TOP | Anchor::LEFT`, exclusive zone `-1`,
//! empty `wl_region` input shape for 100% click-through) on niri, Hyprland, Sway, and KDE Plasma
//! Wayland. Returns `Err(...)` cleanly when `WAYLAND_DISPLAY` is absent or layer-shell is
//! unsupported so the caller automatically falls back to `x11_host`.

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

use et_render::settings_canvas::{WINDOW_HEIGHT, WINDOW_WIDTH};
use et_settings::events::{Modifiers, UiEvent, UiKey};
use smithay_client_toolkit::compositor::{CompositorHandler, CompositorState, Region};
use smithay_client_toolkit::output::{OutputHandler, OutputState};
use smithay_client_toolkit::registry::{ProvidesRegistryState, RegistryState};
use smithay_client_toolkit::seat::pointer::{
    PointerEvent, PointerEventKind, PointerHandler, BTN_LEFT,
};
use smithay_client_toolkit::seat::{Capability, SeatHandler, SeatState};
use smithay_client_toolkit::shell::wlr_layer::{
    Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
    LayerSurfaceConfigure,
};
use smithay_client_toolkit::shell::xdg::window::{
    Window, WindowConfigure, WindowDecorations, WindowHandler,
};
use smithay_client_toolkit::shell::xdg::XdgShell;
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, delegate_xdg_shell, delegate_xdg_window, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

use crate::platform::{OverlayFrame, OverlayKind, PlatformEvent};
use crate::runtime::HudRuntime;

struct WlOverlaySlot {
    layer: LayerSurface,
    configured: bool,
    visible: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

struct WaylandApp {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor_state: CompositorState,
    shm: Shm,
    layer_shell: LayerShell,
    xdg_shell: XdgShell,
    pool: SlotPool,

    overlays: HashMap<OverlayKind, WlOverlaySlot>,
    settings_win: Option<Window>,
    settings_configured: bool,
    settings_serial: u32,
    seat: Option<wl_seat::WlSeat>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    mods: Modifiers,
    pending_ui_events: Vec<UiEvent>,
    settings_closed_by_wm: bool,
    exit_requested: bool,
}

fn decode_evdev_key_to_uikey(key: u32, shift: bool) -> Option<UiKey> {
    match key {
        1 => Some(UiKey::Escape),
        14 => Some(UiKey::Backspace),
        15 => Some(UiKey::Tab),
        28 | 96 => Some(UiKey::Enter),
        111 => Some(UiKey::Delete),
        105 => Some(UiKey::Left),
        106 => Some(UiKey::Right),
        103 => Some(UiKey::Up),
        108 => Some(UiKey::Down),
        102 => Some(UiKey::Home),
        107 => Some(UiKey::End),
        57 => Some(UiKey::Char(' ')),
        2..=11 => {
            let digits = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
            let shifted = ['!', '@', '#', '$', '%', '^', '&', '*', '(', ')'];
            let i = (key - 2) as usize;
            Some(UiKey::Char(if shift { shifted[i] } else { digits[i] }))
        }
        12 => Some(UiKey::Char(if shift { '_' } else { '-' })),
        13 => Some(UiKey::Char(if shift { '+' } else { '=' })),
        16..=25 => {
            let row = ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p'];
            let ch = row[(key - 16) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        30..=38 => {
            let row = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l'];
            let ch = row[(key - 30) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        44..=50 => {
            let row = ['z', 'x', 'c', 'v', 'b', 'n', 'm'];
            let ch = row[(key - 44) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        51 => Some(UiKey::Char(if shift { '<' } else { ',' })),
        52 => Some(UiKey::Char(if shift { '>' } else { '.' })),
        53 => Some(UiKey::Char(if shift { '?' } else { '/' })),
        43 => Some(UiKey::Char(if shift { '|' } else { '\\' })),
        _ => None,
    }
}

impl WaylandApp {
    fn ensure_overlay(&mut self, qh: &QueueHandle<Self>, kind: OverlayKind) -> &mut WlOverlaySlot {
        if !self.overlays.contains_key(&kind) {
            let surface = self.compositor_state.create_surface(qh);
            if let Ok(empty_region) = Region::new(&self.compositor_state) {
                surface.set_input_region(Some(empty_region.wl_region()));
            }
            let layer = self.layer_shell.create_layer_surface(
                qh,
                surface,
                Layer::Overlay,
                Some(kind.namespace()),
                None,
            );
            layer.set_anchor(Anchor::TOP | Anchor::LEFT);
            layer.set_exclusive_zone(-1);
            layer.set_keyboard_interactivity(KeyboardInteractivity::None);
            layer.set_size(16, 16);
            layer.commit();
            self.overlays.insert(
                kind,
                WlOverlaySlot {
                    layer,
                    configured: false,
                    visible: false,
                    x: 0,
                    y: 0,
                    w: 16,
                    h: 16,
                },
            );
        }
        self.overlays.get_mut(&kind).unwrap()
    }

    fn sync_overlay(&mut self, qh: &QueueHandle<Self>, frame: &OverlayFrame) {
        if !frame.visible {
            if let Some(slot) = self.overlays.remove(&frame.kind) {
                drop(slot.layer);
            }
            return;
        }

        let _ = self.ensure_overlay(qh, frame.kind);
        let slot = self.overlays.get_mut(&frame.kind).unwrap();
        let w = frame.width.max(1);
        let h = frame.height.max(1);

        let geom_changed =
            !slot.visible || slot.x != frame.x || slot.y != frame.y || slot.w != w || slot.h != h;
        if geom_changed {
            slot.x = frame.x;
            slot.y = frame.y;
            slot.w = w;
            slot.h = h;
            slot.visible = true;
            slot.layer.set_margin(frame.y, 0, 0, frame.x);
            slot.layer.set_size(w, h);
        }

        if frame.pixels_dirty && !frame.bgra.is_empty() && slot.configured {
            let stride = (w as i32) * 4;
            if let Ok((buffer, canvas)) =
                self.pool
                    .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Argb8888)
            {
                let copy_len = canvas.len().min(frame.bgra.len());
                canvas[..copy_len].copy_from_slice(&frame.bgra[..copy_len]);
                let wl_surf = slot.layer.wl_surface();
                wl_surf.damage_buffer(0, 0, w as i32, h as i32);
                let _ = buffer.attach_to(wl_surf);
                slot.layer.commit();
            }
        } else if geom_changed {
            slot.layer.commit();
        }
    }

    fn ensure_settings_window(&mut self, qh: &QueueHandle<Self>) {
        if self.settings_win.is_some() {
            return;
        }
        let surface = self.compositor_state.create_surface(qh);
        let win = self
            .xdg_shell
            .create_window(surface, WindowDecorations::None, qh);
        win.set_title("Entity Tracker HUD");
        win.set_app_id("entity-tracker-hud");
        win.set_min_size(Some((WINDOW_WIDTH, WINDOW_HEIGHT)));
        win.set_max_size(Some((WINDOW_WIDTH, WINDOW_HEIGHT)));
        win.commit();
        self.settings_win = Some(win);
        self.settings_configured = false;
    }

    fn blit_settings(&mut self, w: u32, h: u32, bgra: &[u8]) {
        if !self.settings_configured {
            return;
        }
        let Some(win) = &self.settings_win else {
            return;
        };
        let stride = (w as i32) * 4;
        if let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Xrgb8888)
        {
            let copy_len = canvas.len().min(bgra.len());
            canvas[..copy_len].copy_from_slice(&bgra[..copy_len]);
            let surf = win.wl_surface();
            surf.damage_buffer(0, 0, w as i32, h as i32);
            let _ = buffer.attach_to(surf);
            win.commit();
        }
    }
}

impl CompositorHandler for WaylandApp {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for WaylandApp {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for WaylandApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        self.overlays
            .retain(|_, s| s.layer.wl_surface() != layer.wl_surface());
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        layer: &LayerSurface,
        _configure: LayerSurfaceConfigure,
        _serial: u32,
    ) {
        for slot in self.overlays.values_mut() {
            if slot.layer.wl_surface() == layer.wl_surface() {
                slot.configured = true;
            }
        }
    }
}

impl WindowHandler for WaylandApp {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.settings_closed_by_wm = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &Window,
        _configure: WindowConfigure,
        _serial: u32,
    ) {
        self.settings_configured = true;
    }
}

impl SeatHandler for WaylandApp {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: wl_seat::WlSeat) {
        if self.seat.is_none() {
            self.seat = Some(seat);
        }
    }
    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if self.seat.is_none() {
            self.seat = Some(seat.clone());
        }
        if cap == Capability::Pointer && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
        if cap == Capability::Keyboard && self.keyboard.is_none() {
            self.keyboard = Some(seat.get_keyboard(qh, ()));
        }
    }
    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        cap: Capability,
    ) {
        if cap == Capability::Pointer {
            if let Some(p) = self.pointer.take() {
                p.release();
            }
        }
        if cap == Capability::Keyboard {
            if let Some(k) = self.keyboard.take() {
                k.release();
            }
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for WaylandApp {
    fn event(
        state: &mut Self,
        _: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => {
                state.mods = Modifiers {
                    shift: (mods_depressed & 1) != 0,
                    ctrl: (mods_depressed & 4) != 0,
                    alt: (mods_depressed & 8) != 0,
                };
            }
            wl_keyboard::Event::Key {
                key,
                state: WEnum::Value(wl_keyboard::KeyState::Pressed),
                ..
            } => {
                if let Some(k) = decode_evdev_key_to_uikey(key, state.mods.shift) {
                    state.pending_ui_events.push(UiEvent::KeyDown {
                        key: k,
                        mods: state.mods,
                    });
                }
            }
            _ => {}
        }
    }
}

impl PointerHandler for WaylandApp {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let Some(win) = &self.settings_win else {
            return;
        };
        let target = win.wl_surface().clone();
        for ev in events {
            if ev.surface != target {
                continue;
            }
            let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
            match ev.kind {
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                    self.pending_ui_events
                        .push(UiEvent::PointerMove { x, y, mods: self.mods });
                }
                PointerEventKind::Leave { .. } => {
                    self.pending_ui_events.push(UiEvent::PointerLeave);
                }
                PointerEventKind::Press { button, serial, .. } if button == BTN_LEFT => {
                    self.settings_serial = serial;
                    self.pending_ui_events
                        .push(UiEvent::PointerDown { x, y, mods: self.mods });
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    self.pending_ui_events
                        .push(UiEvent::PointerUp { x, y, mods: self.mods });
                }
                PointerEventKind::Axis { vertical, .. } => {
                    let dy = if vertical.discrete != 0 {
                        vertical.discrete as f32
                    } else if vertical.absolute.abs() > 0.1 {
                        vertical.absolute.signum() as f32
                    } else {
                        0.0
                    };
                    if dy != 0.0 {
                        self.pending_ui_events.push(UiEvent::Scroll { dx: 0.0, dy });
                    }
                }
                _ => {}
            }
        }
    }
}

impl ShmHandler for WaylandApp {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for WaylandApp {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

delegate_compositor!(WaylandApp);
delegate_output!(WaylandApp);
delegate_shm!(WaylandApp);
delegate_seat!(WaylandApp);
delegate_pointer!(WaylandApp);
delegate_layer!(WaylandApp);
delegate_xdg_shell!(WaylandApp);
delegate_xdg_window!(WaylandApp);
delegate_registry!(WaylandApp);

pub fn run_wayland_loop(
    runtime: &mut HudRuntime,
    rx: &Receiver<PlatformEvent>,
) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| format!("Wayland connect failed: {e}"))?;
    let (globals, mut event_queue) =
        registry_queue_init(&conn).map_err(|e| format!("Wayland registry failed: {e}"))?;
    let qh = event_queue.handle();

    let compositor_state = CompositorState::bind(&globals, &qh)
        .map_err(|e| format!("wl_compositor unavailable: {e}"))?;
    let layer_shell = LayerShell::bind(&globals, &qh)
        .map_err(|e| format!("zwlr_layer_shell_v1 unavailable: {e}"))?;
    let xdg_shell =
        XdgShell::bind(&globals, &qh).map_err(|e| format!("xdg_wm_base unavailable: {e}"))?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| format!("wl_shm unavailable: {e}"))?;
    let pool = SlotPool::new((WINDOW_WIDTH * WINDOW_HEIGHT * 4 * 4) as usize, &shm)
        .map_err(|e| format!("wl_shm pool failed: {e}"))?;

    let mut app = WaylandApp {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor_state,
        shm,
        layer_shell,
        xdg_shell,
        pool,
        overlays: HashMap::new(),
        settings_win: None,
        settings_configured: false,
        settings_serial: 0,
        seat: None,
        pointer: None,
        keyboard: None,
        mods: Modifiers::default(),
        pending_ui_events: Vec::new(),
        settings_closed_by_wm: false,
        exit_requested: false,
    };

    let _ = event_queue.roundtrip(&mut app);

    let mut last_settings_bgra: Option<(u32, u32, Vec<u8>)> = None;

    while !runtime.quit_requested && !app.exit_requested {
        while let Ok(ev) = rx.try_recv() {
            runtime.handle_event(ev);
        }

        let _ = event_queue.dispatch_pending(&mut app);
        if let Some(guard) = conn.prepare_read() {
            let _ = guard.read();
            let _ = event_queue.dispatch_pending(&mut app);
        }

        if app.settings_closed_by_wm {
            app.settings_closed_by_wm = false;
            runtime.settings_visible = false;
        }
        for ui_ev in app.pending_ui_events.drain(..) {
            runtime.handle_event(PlatformEvent::SettingsUi(ui_ev));
        }
        if runtime.start_window_drag_requested {
            runtime.start_window_drag_requested = false;
            if let (Some(win), Some(seat)) = (&app.settings_win, &app.seat) {
                win.move_(seat, app.settings_serial);
            }
        }

        let frames = runtime.tick();
        for frame in &frames {
            app.sync_overlay(&qh, frame);
        }

        if runtime.settings_visible {
            app.ensure_settings_window(&qh);
            if let Some((w, h, bgra)) = runtime.render_settings_if_dirty() {
                app.blit_settings(w, h, &bgra);
                last_settings_bgra = Some((w, h, bgra));
            } else if app.settings_configured {
                if let Some((w, h, bgra)) = last_settings_bgra.take() {
                    app.blit_settings(w, h, &bgra);
                }
            }
        } else if app.settings_win.is_some() {
            app.settings_win = None;
            app.settings_configured = false;
        }

        let _ = conn.flush();
        thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}
