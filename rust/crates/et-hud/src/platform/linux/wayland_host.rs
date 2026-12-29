//! Native Wayland `zwlr_layer_shell_v1` overlay & Settings host via pure-Rust
//! `smithay-client-toolkit` (`default-features = false`, ZERO `libwayland-client.so` or `libxkbcommon.so`!).
//!
//! Both the 7 click-through HUD overlays (empty `wl_region` input shape) AND the interactive
//! `1140 × 760` Settings surface run on `Layer::Overlay` (`KeyboardInteractivity::OnDemand` for
//! Settings), so pressing the Settings hotkey (`F8` / `F1`) pops Settings straight into the
//! foreground even over fullscreen Dead by Daylight on niri, Hyprland, Sway, and KDE Wayland!

use std::collections::HashMap;
use std::os::fd::AsFd;
use std::os::unix::io::AsRawFd;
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
use smithay_client_toolkit::shell::WaylandSurface;
use smithay_client_toolkit::shm::slot::SlotPool;
use smithay_client_toolkit::shm::{Shm, ShmHandler};
use smithay_client_toolkit::{
    delegate_compositor, delegate_layer, delegate_output, delegate_pointer, delegate_registry,
    delegate_seat, delegate_shm, registry_handlers,
};
use wayland_client::globals::registry_queue_init;
use wayland_client::protocol::{wl_keyboard, wl_output, wl_pointer, wl_seat, wl_shm, wl_surface};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum};

use crate::platform::linux::system::read_linux_clipboard_text;
use crate::platform::{MonitorInfo, OverlayFrame, OverlayKind, PlatformEvent};
use crate::runtime::HudRuntime;

struct WlOverlaySlot {
    layer: LayerSurface,
    output_name: String,
    bound_explicit_output: bool,
    configured: bool,
    visible: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    last_bgra: Option<(u32, u32, Vec<u8>)>,
    needs_blit: bool,
}

struct WlSettingsLayer {
    layer: LayerSurface,
    output_name: String,
    mon_w: i32,
    mon_h: i32,
    x: i32,
    y: i32,
    configured: bool,
}

struct WaylandApp {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor_state: CompositorState,
    shm: Shm,
    layer_shell: LayerShell,
    pool: SlotPool,

    overlays: HashMap<OverlayKind, WlOverlaySlot>,
    outputs_changed: bool,

    settings_layer: Option<WlSettingsLayer>,
    settings_focused: bool,
    settings_dragging: bool,
    settings_drag_anchor: (f32, f32),
    last_pointer_local: (f32, f32),
    saved_settings_pos: Option<(i32, i32)>,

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
        26 => Some(UiKey::Char(if shift { '{' } else { '[' })),
        27 => Some(UiKey::Char(if shift { '}' } else { ']' })),
        39 => Some(UiKey::Char(if shift { ':' } else { ';' })),
        40 => Some(UiKey::Char(if shift { '"' } else { '\'' })),
        41 => Some(UiKey::Char(if shift { '~' } else { '`' })),
        51 => Some(UiKey::Char(if shift { '<' } else { ',' })),
        52 => Some(UiKey::Char(if shift { '>' } else { '.' })),
        53 => Some(UiKey::Char(if shift { '?' } else { '/' })),
        43 => Some(UiKey::Char(if shift { '|' } else { '\\' })),
        _ => None,
    }
}

impl WaylandApp {
    /// Extract compositor-native logical monitor geometry directly from Wayland `wl_output` /
    /// `zxdg_output_v1` — immune to Hyprland/Sway/KDE fractional scaling and portrait transform drift.
    fn wayland_monitors(&self) -> Vec<MonitorInfo> {
        let mut out = Vec::new();
        for wl_out in self.output_state.outputs() {
            let Some(info) = self.output_state.info(&wl_out) else {
                continue;
            };
            let name = info.name.clone().unwrap_or_default();
            if name.is_empty() {
                continue;
            }
            let (x, y) = info.logical_position.unwrap_or((0, 0));
            let (w, h) = if let Some((lw, lh)) = info.logical_size {
                (lw, lh)
            } else if let Some(mode) = info.modes.iter().find(|m| m.current).or_else(|| info.modes.first()) {
                let sf = info.scale_factor.max(1);
                let mut mw = (mode.dimensions.0 + sf / 2) / sf;
                let mut mh = (mode.dimensions.1 + sf / 2) / sf;
                if matches!(
                    info.transform,
                    wl_output::Transform::_90
                        | wl_output::Transform::_270
                        | wl_output::Transform::Flipped90
                        | wl_output::Transform::Flipped270
                ) {
                    std::mem::swap(&mut mw, &mut mh);
                }
                (mw, mh)
            } else {
                continue;
            };
            if w > 0 && h > 0 {
                out.push(MonitorInfo {
                    name,
                    x,
                    y,
                    width: w,
                    height: h,
                    is_primary: x == 0 && y == 0,
                });
            }
        }
        if !out.is_empty() && !out.iter().any(|m| m.is_primary) {
            out[0].is_primary = true;
        }
        out
    }

    fn find_wl_output(&self, output_name: &str) -> Option<wl_output::WlOutput> {
        if output_name.is_empty() {
            return None;
        }
        for out in self.output_state.outputs() {
            if let Some(info) = self.output_state.info(&out) {
                if info.name.as_deref() == Some(output_name) {
                    return Some(out);
                }
            }
        }
        None
    }

    /// Pick a wide-enough landscape output for Settings (preferring the active HUD output so
    /// Settings pops straight above fullscreen Dead by Daylight and never clips on portrait screens).
    fn pick_settings_output(
        &self,
        preferred_name: &str,
        fallback_w: i32,
        fallback_h: i32,
    ) -> (Option<wl_output::WlOutput>, String, i32, i32) {
        if let Some(out) = self.find_wl_output(preferred_name) {
            if let Some(info) = self.output_state.info(&out) {
                let (w, h) = info
                    .logical_size
                    .unwrap_or((fallback_w.max(1280), fallback_h.max(800)));
                if w >= WINDOW_WIDTH as i32 && h >= WINDOW_HEIGHT as i32 {
                    return (Some(out), preferred_name.to_string(), w, h);
                }
            }
        }
        // Fallback: widest output that fits WINDOW_WIDTH × WINDOW_HEIGHT
        let mut best: Option<(wl_output::WlOutput, String, i32, i32)> = None;
        for out in self.output_state.outputs() {
            if let Some(info) = self.output_state.info(&out) {
                let name = info.name.clone().unwrap_or_default();
                let (w, h) = info.logical_size.unwrap_or((1920, 1080));
                let better = match &best {
                    None => true,
                    Some((_, _, bw, bh)) => (w * h) > (bw * bh),
                };
                if better {
                    best = Some((out, name, w, h));
                }
            }
        }
        if let Some((out, name, w, h)) = best {
            (Some(out), name, w, h)
        } else {
            (None, preferred_name.to_string(), fallback_w, fallback_h)
        }
    }

    fn create_overlay_slot(
        &mut self,
        qh: &QueueHandle<Self>,
        kind: OverlayKind,
        output_name: &str,
        local_x: i32,
        local_y: i32,
        w: u32,
        h: u32,
        preserved_bgra: Option<(u32, u32, Vec<u8>)>,
    ) {
        let target_output = self.find_wl_output(output_name);
        let bound_explicit = target_output.is_some();
        let surface = self.compositor_state.create_surface(qh);
        if let Ok(empty_region) = Region::new(&self.compositor_state) {
            surface.set_input_region(Some(empty_region.wl_region()));
        }
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some(kind.namespace()),
            target_output.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_margin(local_y.max(0), 0, 0, local_x.max(0));
        layer.set_size(w.max(1), h.max(1));
        layer.commit();

        let has_prev = preserved_bgra.is_some();
        self.overlays.insert(
            kind,
            WlOverlaySlot {
                layer,
                output_name: output_name.to_string(),
                bound_explicit_output: bound_explicit,
                configured: false,
                visible: true,
                x: local_x.max(0),
                y: local_y.max(0),
                w: w.max(1),
                h: h.max(1),
                last_bgra: preserved_bgra,
                needs_blit: has_prev,
            },
        );
    }

    fn sync_overlay(&mut self, qh: &QueueHandle<Self>, frame: &OverlayFrame) {
        if !frame.visible {
            if let Some(slot) = self.overlays.remove(&frame.kind) {
                drop(slot.layer);
            }
            return;
        }

        let w = frame.width.max(1);
        let h = frame.height.max(1);
        let (lx, ly) = if let Some(out) = self.find_wl_output(&frame.output_name) {
            if let Some((ow, oh)) = self.output_state.info(&out).and_then(|i| i.logical_size) {
                let max_x = (ow - w as i32).max(0);
                let max_y = (oh - h as i32).max(0);
                (frame.local_x.clamp(0, max_x), frame.local_y.clamp(0, max_y))
            } else {
                (frame.local_x.max(0), frame.local_y.max(0))
            }
        } else {
            (frame.local_x.max(0), frame.local_y.max(0))
        };

        let needs_recreate = match self.overlays.get(&frame.kind) {
            None => true,
            Some(slot) => {
                slot.output_name != frame.output_name
                    || (!slot.bound_explicit_output
                        && self.find_wl_output(&frame.output_name).is_some())
            }
        };

        if needs_recreate {
            let prev_bgra = self
                .overlays
                .remove(&frame.kind)
                .and_then(|s| s.last_bgra);
            let next_bgra = if frame.pixels_dirty && !frame.bgra.is_empty() {
                Some((w, h, frame.bgra.clone()))
            } else {
                prev_bgra
            };
            self.create_overlay_slot(qh, frame.kind, &frame.output_name, lx, ly, w, h, next_bgra);
            return;
        }

        let slot = self.overlays.get_mut(&frame.kind).unwrap();
        let geom_changed =
            !slot.visible || slot.x != lx || slot.y != ly || slot.w != w || slot.h != h;
        if geom_changed {
            slot.x = lx;
            slot.y = ly;
            slot.w = w;
            slot.h = h;
            slot.visible = true;
            slot.layer.set_margin(ly, 0, 0, lx);
            slot.layer.set_size(w, h);
        }

        if frame.pixels_dirty && !frame.bgra.is_empty() {
            slot.last_bgra = Some((w, h, frame.bgra.clone()));
            slot.needs_blit = true;
        }

        if slot.configured && slot.needs_blit {
            if let Some((bw, bh, ref bgra)) = slot.last_bgra {
                let stride = (bw as i32) * 4;
                if let Ok((buffer, canvas)) =
                    self.pool
                        .create_buffer(bw as i32, bh as i32, stride, wl_shm::Format::Argb8888)
                {
                    let copy_len = canvas.len().min(bgra.len());
                    canvas[..copy_len].copy_from_slice(&bgra[..copy_len]);
                    let wl_surf = slot.layer.wl_surface();
                    wl_surf.damage_buffer(0, 0, bw as i32, bh as i32);
                    let _ = buffer.attach_to(wl_surf);
                    slot.layer.commit();
                    slot.needs_blit = false;
                }
            }
        } else if geom_changed {
            slot.layer.commit();
        }
    }

    fn ensure_settings_layer(
        &mut self,
        qh: &QueueHandle<Self>,
        preferred_output: &str,
        fallback_w: i32,
        fallback_h: i32,
    ) {
        if self.settings_layer.is_some() {
            return;
        }
        let (target_out, out_name, mon_w, mon_h) =
            self.pick_settings_output(preferred_output, fallback_w, fallback_h);
        let max_x = (mon_w - WINDOW_WIDTH as i32).max(0);
        let max_y = (mon_h - WINDOW_HEIGHT as i32).max(0);
        let (sx, sy) = match self.saved_settings_pos {
            Some((px, py)) => (px.clamp(0, max_x), py.clamp(0, max_y)),
            None => (max_x / 2, max_y / 2),
        };

        let surface = self.compositor_state.create_surface(qh);
        let layer = self.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Overlay,
            Some("entity-tracker-hud-settings"),
            target_out.as_ref(),
        );
        layer.set_anchor(Anchor::TOP | Anchor::LEFT);
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::OnDemand);
        layer.set_size(WINDOW_WIDTH, WINDOW_HEIGHT);
        layer.set_margin(sy, 0, 0, sx);
        layer.commit();

        self.settings_layer = Some(WlSettingsLayer {
            layer,
            output_name: out_name,
            mon_w,
            mon_h,
            x: sx,
            y: sy,
            configured: false,
        });
        self.settings_focused = false;
        self.settings_dragging = false;
    }

    fn blit_settings(&mut self, w: u32, h: u32, bgra: &[u8]) -> bool {
        let Some(sl) = &self.settings_layer else {
            return false;
        };
        if !sl.configured {
            return false;
        }
        let stride = (w as i32) * 4;
        if let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(w as i32, h as i32, stride, wl_shm::Format::Xrgb8888)
        {
            let copy_len = canvas.len().min(bgra.len());
            canvas[..copy_len].copy_from_slice(&bgra[..copy_len]);
            let surf = sl.layer.wl_surface();
            surf.damage_buffer(0, 0, w as i32, h as i32);
            let _ = buffer.attach_to(surf);
            sl.layer.commit();
            return true;
        }
        false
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
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_changed = true;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_changed = true;
    }
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.outputs_changed = true;
    }
}

impl LayerShellHandler for WaylandApp {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(sl) = &self.settings_layer {
            if sl.layer.wl_surface() == layer.wl_surface() {
                self.settings_layer = None;
                self.settings_closed_by_wm = true;
                return;
            }
        }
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
        if let Some(sl) = &mut self.settings_layer {
            if sl.layer.wl_surface() == layer.wl_surface() {
                sl.configured = true;
                return;
            }
        }
        for slot in self.overlays.values_mut() {
            if slot.layer.wl_surface() == layer.wl_surface() {
                slot.configured = true;
                slot.needs_blit = true;
            }
        }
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
            wl_keyboard::Event::Enter { surface, .. } => {
                if state
                    .settings_layer
                    .as_ref()
                    .map(|s| s.layer.wl_surface() == &surface)
                    .unwrap_or(false)
                {
                    state.settings_focused = true;
                }
            }
            wl_keyboard::Event::Leave { surface, .. } => {
                if state
                    .settings_layer
                    .as_ref()
                    .map(|s| s.layer.wl_surface() == &surface)
                    .unwrap_or(false)
                {
                    state.settings_focused = false;
                }
            }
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
                if (key == 47 && state.mods.ctrl) || (key == 110 && state.mods.shift) {
                    if let Some(text) = read_linux_clipboard_text() {
                        state.pending_ui_events.push(UiEvent::Paste(text));
                    }
                    return;
                }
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
        let Some(target) = self
            .settings_layer
            .as_ref()
            .map(|s| s.layer.wl_surface().clone())
        else {
            return;
        };
        for ev in events {
            if ev.surface != target {
                continue;
            }
            let (x, y) = (ev.position.0 as f32, ev.position.1 as f32);
            self.last_pointer_local = (x, y);
            match ev.kind {
                PointerEventKind::Motion { .. } | PointerEventKind::Enter { .. } => {
                    if self.settings_dragging {
                        if let Some(sl) = &mut self.settings_layer {
                            let dx = (x - self.settings_drag_anchor.0).round() as i32;
                            let dy = (y - self.settings_drag_anchor.1).round() as i32;
                            if dx != 0 || dy != 0 {
                                let max_x = (sl.mon_w - WINDOW_WIDTH as i32).max(0);
                                let max_y = (sl.mon_h - WINDOW_HEIGHT as i32).max(0);
                                sl.x = (sl.x + dx).clamp(0, max_x);
                                sl.y = (sl.y + dy).clamp(0, max_y);
                                self.saved_settings_pos = Some((sl.x, sl.y));
                                sl.layer.set_margin(sl.y, 0, 0, sl.x);
                                sl.layer.commit();
                            }
                        }
                        continue;
                    }
                    self.pending_ui_events
                        .push(UiEvent::PointerMove { x, y, mods: self.mods });
                }
                PointerEventKind::Leave { .. } => {
                    self.settings_dragging = false;
                    self.pending_ui_events.push(UiEvent::PointerLeave);
                }
                PointerEventKind::Press { button, .. } if button == BTN_LEFT => {
                    self.pending_ui_events
                        .push(UiEvent::PointerDown { x, y, mods: self.mods });
                }
                PointerEventKind::Release { button, .. } if button == BTN_LEFT => {
                    if self.settings_dragging {
                        self.settings_dragging = false;
                        continue;
                    }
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
delegate_registry!(WaylandApp);

fn wayland_fd_readable(conn: &Connection) -> bool {
    let mut pfd = libc::pollfd {
        fd: conn.as_fd().as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let rc = unsafe { libc::poll(&mut pfd, 1, 0) };
    rc > 0 && (pfd.revents & libc::POLLIN) != 0
}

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
    let shm = Shm::bind(&globals, &qh).map_err(|e| format!("wl_shm unavailable: {e}"))?;
    let pool = SlotPool::new((WINDOW_WIDTH * WINDOW_HEIGHT * 4 * 2) as usize, &shm)
        .map_err(|e| format!("wl_shm pool failed: {e}"))?;

    let mut app = WaylandApp {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor_state,
        shm,
        layer_shell,
        pool,
        overlays: HashMap::new(),
        outputs_changed: false,
        settings_layer: None,
        settings_focused: false,
        settings_dragging: false,
        settings_drag_anchor: (0.0, 0.0),
        last_pointer_local: (0.0, 0.0),
        saved_settings_pos: None,
        seat: None,
        pointer: None,
        keyboard: None,
        mods: Modifiers::default(),
        pending_ui_events: Vec::new(),
        settings_closed_by_wm: false,
        exit_requested: false,
    };

    // Layer::Overlay Settings is ALWAYS on top of fullscreen apps & never buried behind windows
    runtime.settings_always_on_top = true;

    // Two roundtrips ensure wl_output names & xdg-output logical sizes are populated before first layer surface
    let _ = event_queue.roundtrip(&mut app);
    let _ = event_queue.roundtrip(&mut app);
    let initial_wl_mons = app.wayland_monitors();
    if !initial_wl_mons.is_empty() {
        runtime.apply_compositor_monitors(initial_wl_mons);
    }
    app.outputs_changed = false;

    let mut last_settings_bgra: Option<(u32, u32, Vec<u8>)> = None;
    let mut settings_needs_blit = false;

    while !runtime.quit_requested && !app.exit_requested {
        runtime.settings_focused = app.settings_focused;

        while let Ok(ev) = rx.try_recv() {
            runtime.handle_event(ev);
        }

        let _ = event_queue.dispatch_pending(&mut app);
        if wayland_fd_readable(&conn) {
            if let Some(guard) = conn.prepare_read() {
                let _ = guard.read();
                let _ = event_queue.dispatch_pending(&mut app);
            }
        }

        if app.outputs_changed {
            app.outputs_changed = false;
            let wl_mons = app.wayland_monitors();
            if !wl_mons.is_empty() {
                runtime.apply_compositor_monitors(wl_mons);
            }
            runtime.mark_all_dirty();
        }

        if app.settings_closed_by_wm {
            app.settings_closed_by_wm = false;
            runtime.settings_visible = false;
            app.settings_focused = false;
            app.settings_dragging = false;
        }
        for ui_ev in app.pending_ui_events.drain(..) {
            runtime.handle_event(PlatformEvent::SettingsUi(ui_ev));
        }
        if runtime.start_window_drag_requested {
            runtime.start_window_drag_requested = false;
            if app.settings_layer.is_some() {
                app.settings_dragging = true;
                app.settings_drag_anchor = app.last_pointer_local;
            }
        }

        let frames = runtime.tick();
        for frame in &frames {
            app.sync_overlay(&qh, frame);
        }

        let mon = runtime.active_monitor().clone();

        // If user switched target display while Settings is open, move Settings onto that display too
        let output_switched = app
            .settings_layer
            .as_ref()
            .map(|sl| !mon.name.is_empty() && sl.output_name != mon.name && mon.width >= WINDOW_WIDTH as i32)
            .unwrap_or(false);

        if runtime.force_reopen_settings || output_switched {
            runtime.force_reopen_settings = false;
            if app.settings_layer.is_some() {
                app.settings_layer = None;
                app.settings_focused = false;
                app.settings_dragging = false;
                if output_switched {
                    app.saved_settings_pos = None;
                }
                let _ = conn.flush();
            }
            runtime.mark_settings_dirty();
        }

        if runtime.settings_visible {
            let was_none = app.settings_layer.is_none();
            app.ensure_settings_layer(&qh, &mon.name, mon.width, mon.height);
            if was_none {
                settings_needs_blit = true;
            }
            if let Some((w, h, bgra)) = runtime.render_settings_if_dirty() {
                last_settings_bgra = Some((w, h, bgra));
                settings_needs_blit = true;
            }
            if settings_needs_blit
                && app
                    .settings_layer
                    .as_ref()
                    .map(|s| s.configured)
                    .unwrap_or(false)
            {
                if let Some((w, h, ref bgra)) = last_settings_bgra {
                    if app.blit_settings(w, h, bgra) {
                        settings_needs_blit = false;
                    }
                }
            }
        } else if app.settings_layer.is_some() {
            app.settings_layer = None;
            app.settings_focused = false;
            app.settings_dragging = false;
            settings_needs_blit = false;
        }

        let _ = conn.flush();
        thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}
