//! Pure-Rust X11 / XWayland overlay & Settings host built on `x11rb`.
//!
//! Creates 32-bit ARGB click-through windows (`XFixes` empty input region, `override_redirect`,
//! `_NET_WM_WINDOW_TYPE_DOCK`, `_NET_WM_STATE_ABOVE`) for all 6 HUD overlays, and an interactive
//! `656 × 736` frameless Obsidian Settings window. Cleanly handles 24-bit TrueColor fallback
//! under minimal X servers like `xvfb-run`.

use std::collections::HashMap;
use std::sync::mpsc::Receiver;
use std::thread;
use std::time::Duration;

use et_render::settings_canvas::{WINDOW_HEIGHT, WINDOW_WIDTH};
use et_settings::events::{Modifiers, UiEvent, UiKey};
use x11rb::connection::Connection;
use x11rb::protocol::shape::SK;
use x11rb::protocol::xfixes::{self, ConnectionExt as XFixesExt};
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ClientMessageEvent, ColormapAlloc, ConfigureWindowAux, ConnectionExt,
    CreateGCAux, CreateWindowAux, EventMask, ImageFormat, KeyButMask, PropMode, StackMode,
    VisualClass, Window, WindowClass,
};
use x11rb::protocol::Event;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as WrapperExt;

use crate::platform::linux::system::read_linux_clipboard_text;
use crate::platform::{OverlayFrame, OverlayKind, PlatformEvent};
use crate::runtime::HudRuntime;

struct X11OverlayWin {
    win: Window,
    gc: u32,
    depth: u8,
    mapped: bool,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
}

struct X11SettingsWin {
    win: Window,
    gc: u32,
    depth: u8,
    mapped: bool,
    w: u32,
    h: u32,
    last_root_pos: (i32, i32),
}

fn find_argb32_visual(screen: &x11rb::protocol::xproto::Screen) -> Option<(u8, u32)> {
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for vis in &depth.visuals {
                if vis.class == VisualClass::TRUE_COLOR {
                    return Some((32, vis.visual_id));
                }
            }
        }
    }
    None
}

fn intern(conn: &RustConnection, name: &str) -> Result<Atom, String> {
    conn.intern_atom(false, name.as_bytes())
        .map_err(|e| e.to_string())?
        .reply()
        .map(|r| r.atom)
        .map_err(|e| e.to_string())
}

fn mods_from_mask(mask: KeyButMask) -> Modifiers {
    Modifiers {
        shift: mask.contains(KeyButMask::SHIFT),
        ctrl: mask.contains(KeyButMask::CONTROL),
        alt: mask.contains(KeyButMask::MOD1),
    }
}

fn decode_x11_keycode(keycode: u8, shift: bool) -> Option<UiKey> {
    // Standard evdev + 8 X11 keycodes
    match keycode {
        9 => Some(UiKey::Escape),
        22 => Some(UiKey::Backspace),
        23 => Some(UiKey::Tab),
        36 => Some(UiKey::Enter),
        119 => Some(UiKey::Delete),
        113 => Some(UiKey::Left),
        114 => Some(UiKey::Right),
        111 => Some(UiKey::Up),
        116 => Some(UiKey::Down),
        110 => Some(UiKey::Home),
        115 => Some(UiKey::End),
        65 => Some(UiKey::Char(' ')),
        10..=19 => {
            let digits = ['1', '2', '3', '4', '5', '6', '7', '8', '9', '0'];
            let shifted = ['!', '@', '#', '$', '%', '^', '&', '*', '(', ')'];
            let idx = (keycode - 10) as usize;
            Some(UiKey::Char(if shift { shifted[idx] } else { digits[idx] }))
        }
        20 => Some(UiKey::Char(if shift { '_' } else { '-' })),
        21 => Some(UiKey::Char(if shift { '+' } else { '=' })),
        24..=33 => {
            let row = ['q', 'w', 'e', 'r', 't', 'y', 'u', 'i', 'o', 'p'];
            let ch = row[(keycode - 24) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        38..=46 => {
            let row = ['a', 's', 'd', 'f', 'g', 'h', 'j', 'k', 'l'];
            let ch = row[(keycode - 38) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        52..=58 => {
            let row = ['z', 'x', 'c', 'v', 'b', 'n', 'm'];
            let ch = row[(keycode - 52) as usize];
            Some(UiKey::Char(if shift { ch.to_ascii_uppercase() } else { ch }))
        }
        59 => Some(UiKey::Char(if shift { '<' } else { ',' })),
        60 => Some(UiKey::Char(if shift { '>' } else { '.' })),
        61 => Some(UiKey::Char(if shift { '?' } else { '/' })),
        51 => Some(UiKey::Char(if shift { '|' } else { '\\' })),
        _ => None,
    }
}

pub fn run_x11_loop(
    runtime: &mut HudRuntime,
    rx: &Receiver<PlatformEvent>,
) -> Result<(), String> {
    let (conn, screen_num) = RustConnection::connect(None)
        .map_err(|e| format!("X11 connect failed (is DISPLAY set?): {e}"))?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    let (ov_depth, ov_visual, ov_colormap) = if let Some((d, v)) = find_argb32_visual(screen) {
        let cm = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_colormap(ColormapAlloc::NONE, cm, root, v)
            .map_err(|e| e.to_string())?;
        (d, v, cm)
    } else {
        (screen.root_depth, screen.root_visual, screen.default_colormap)
    };

    let has_xfixes = xfixes::query_version(&conn, 5, 0)
        .ok()
        .and_then(|c| c.reply().ok())
        .is_some();

    let atom_wm_protocols = intern(&conn, "WM_PROTOCOLS")?;
    let atom_wm_delete = intern(&conn, "WM_DELETE_WINDOW")?;
    let atom_net_wm_name = intern(&conn, "_NET_WM_NAME")?;
    let atom_utf8 = intern(&conn, "UTF8_STRING")?;
    let atom_net_wm_type = intern(&conn, "_NET_WM_WINDOW_TYPE")?;
    let atom_net_wm_dock = intern(&conn, "_NET_WM_WINDOW_TYPE_DOCK")?;
    let atom_net_wm_state = intern(&conn, "_NET_WM_STATE")?;
    let atom_net_wm_above = intern(&conn, "_NET_WM_STATE_ABOVE")?;
    let atom_net_wm_moveresize = intern(&conn, "_NET_WM_MOVERESIZE")?;
    let atom_motif_hints = intern(&conn, "_MOTIF_WM_HINTS")?;

    // 1. Create the 6 borderless click-through overlay windows
    let mut overlay_wins: HashMap<OverlayKind, X11OverlayWin> = HashMap::new();
    for &kind in OverlayKind::ALL {
        let win = conn.generate_id().map_err(|e| e.to_string())?;
        let aux = CreateWindowAux::new()
            .background_pixel(0)
            .border_pixel(0)
            .override_redirect(1)
            .colormap(ov_colormap);
        conn.create_window(
            ov_depth,
            win,
            root,
            0,
            0,
            16,
            16,
            0,
            WindowClass::INPUT_OUTPUT,
            ov_visual,
            &aux,
        )
        .map_err(|e| e.to_string())?;

        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            atom_net_wm_type,
            AtomEnum::ATOM,
            &[atom_net_wm_dock],
        );
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            atom_net_wm_state,
            AtomEnum::ATOM,
            &[atom_net_wm_above],
        );
        let _ = conn.change_property8(
            PropMode::REPLACE,
            win,
            atom_net_wm_name,
            atom_utf8,
            kind.namespace().as_bytes(),
        );

        // Set empty XFixes input region -> 100% click-through to Dead by Daylight
        if has_xfixes {
            if let Ok(region) = conn.generate_id() {
                if conn.xfixes_create_region(region, &[]).is_ok() {
                    let _ = conn.xfixes_set_window_shape_region(win, SK::INPUT, 0, 0, region);
                    let _ = conn.xfixes_destroy_region(region);
                }
            }
        }

        let gc = conn.generate_id().map_err(|e| e.to_string())?;
        conn.create_gc(gc, win, &CreateGCAux::new())
            .map_err(|e| e.to_string())?;

        overlay_wins.insert(
            kind,
            X11OverlayWin {
                win,
                gc,
                depth: ov_depth,
                mapped: false,
                x: 0,
                y: 0,
                w: 16,
                h: 16,
            },
        );
    }

    // 2. Create interactive 656 × 736 frameless Obsidian Settings window
    let set_win = conn.generate_id().map_err(|e| e.to_string())?;
    let mon = runtime.active_monitor();
    let sx = mon.x + (mon.width - WINDOW_WIDTH as i32) / 2;
    let sy = mon.y + (mon.height - WINDOW_HEIGHT as i32) / 2;
    let set_aux = CreateWindowAux::new()
        .background_pixel(0x09090b)
        .border_pixel(0)
        .colormap(screen.default_colormap)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION
                | EventMask::LEAVE_WINDOW
                | EventMask::KEY_PRESS,
        );
    conn.create_window(
        screen.root_depth,
        set_win,
        root,
        sx as i16,
        sy as i16,
        WINDOW_WIDTH as u16,
        WINDOW_HEIGHT as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        screen.root_visual,
        &set_aux,
    )
    .map_err(|e| e.to_string())?;

    // Borderless Motif hint (flags=2 decorations, decorations=0)
    let _ = conn.change_property32(
        PropMode::REPLACE,
        set_win,
        atom_motif_hints,
        atom_motif_hints,
        &[2, 0, 0, 0, 0],
    );
    let _ = conn.change_property32(
        PropMode::REPLACE,
        set_win,
        atom_wm_protocols,
        AtomEnum::ATOM,
        &[atom_wm_delete],
    );
    let _ = conn.change_property8(
        PropMode::REPLACE,
        set_win,
        atom_net_wm_name,
        atom_utf8,
        b"Entity Tracker HUD",
    );

    let set_gc = conn.generate_id().map_err(|e| e.to_string())?;
    conn.create_gc(set_gc, set_win, &CreateGCAux::new())
        .map_err(|e| e.to_string())?;

    let mut settings_win = X11SettingsWin {
        win: set_win,
        gc: set_gc,
        depth: screen.root_depth,
        mapped: false,
        w: WINDOW_WIDTH,
        h: WINDOW_HEIGHT,
        last_root_pos: (sx, sy),
    };
    let mut last_settings_bgra: Vec<u8> = Vec::new();
    let mut force_settings_blit = false;

    let _ = conn.flush();

    // 3. Main 60 Hz event + render loop
    while !runtime.quit_requested {
        // Drain platform events (evdev, audio, OCR, etc.)
        while let Ok(ev) = rx.try_recv() {
            runtime.handle_event(ev);
        }

        // Drain X11 events for Settings window
        while let Ok(Some(xev)) = conn.poll_for_event() {
            match xev {
                Event::Expose(e) if e.window == settings_win.win => {
                    force_settings_blit = true;
                }
                Event::MotionNotify(e) if e.event == settings_win.win => {
                    settings_win.last_root_pos = (e.root_x as i32, e.root_y as i32);
                    runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::PointerMove {
                        x: e.event_x as f32,
                        y: e.event_y as f32,
                        mods: mods_from_mask(e.state),
                    }));
                }
                Event::LeaveNotify(e) if e.event == settings_win.win => {
                    runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::PointerLeave));
                }
                Event::ButtonPress(e) if e.event == settings_win.win => {
                    settings_win.last_root_pos = (e.root_x as i32, e.root_y as i32);
                    match e.detail {
                        1 => runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::PointerDown {
                            x: e.event_x as f32,
                            y: e.event_y as f32,
                            mods: mods_from_mask(e.state),
                        })),
                        4 => runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::Scroll {
                            dx: 0.0,
                            dy: -1.0,
                        })),
                        5 => runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::Scroll {
                            dx: 0.0,
                            dy: 1.0,
                        })),
                        _ => {}
                    }
                }
                Event::ButtonRelease(e) if e.event == settings_win.win && e.detail == 1 => {
                    runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::PointerUp {
                        x: e.event_x as f32,
                        y: e.event_y as f32,
                        mods: mods_from_mask(e.state),
                    }));
                }
                Event::KeyPress(e) if e.event == settings_win.win => {
                    let mods = mods_from_mask(e.state);
                    // Ctrl+V (keycode 55) or Shift+Insert (keycode 118) -> clipboard paste
                    if (e.detail == 55 && mods.ctrl) || (e.detail == 118 && mods.shift) {
                        if let Some(text) = read_linux_clipboard_text() {
                            runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::Paste(text)));
                        }
                    } else if let Some(key) = decode_x11_keycode(e.detail, mods.shift) {
                        runtime.handle_event(PlatformEvent::SettingsUi(UiEvent::KeyDown {
                            key,
                            mods,
                        }));
                    }
                }
                Event::ClientMessage(e) if e.window == settings_win.win => {
                    if e.type_ == atom_wm_protocols && e.data.as_data32()[0] == atom_wm_delete {
                        runtime.settings_visible = false;
                    }
                }
                _ => {}
            }
        }

        if runtime.start_window_drag_requested {
            runtime.start_window_drag_requested = false;
            let _ = conn.ungrab_pointer(x11rb::CURRENT_TIME);
            let msg = ClientMessageEvent::new(
                32,
                settings_win.win,
                atom_net_wm_moveresize,
                [
                    settings_win.last_root_pos.0 as u32,
                    settings_win.last_root_pos.1 as u32,
                    8, // _NET_WM_MOVERESIZE_MOVE
                    1,
                    1,
                ],
            );
            let _ = conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                msg,
            );
        }

        // Tick & upload all 6 HUD overlays
        let frames = runtime.tick();
        for frame in frames {
            if let Some(ow) = overlay_wins.get_mut(&frame.kind) {
                sync_overlay_window(&conn, ow, &frame);
            }
        }

        // Sync Settings window visibility & blit pixels
        if runtime.force_reopen_settings {
            runtime.force_reopen_settings = false;
            if settings_win.mapped {
                let _ = conn.configure_window(
                    settings_win.win,
                    &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
                );
                force_settings_blit = true;
            }
        }
        if runtime.settings_visible != settings_win.mapped {
            if runtime.settings_visible {
                let _ = conn.map_window(settings_win.win);
                settings_win.mapped = true;
                force_settings_blit = true;
            } else {
                let _ = conn.unmap_window(settings_win.win);
                settings_win.mapped = false;
            }
        }
        if settings_win.mapped {
            if let Some((w, h, bgra)) = runtime.render_settings_if_dirty() {
                settings_win.w = w;
                settings_win.h = h;
                last_settings_bgra = bgra;
                force_settings_blit = true;
            }
            if force_settings_blit && !last_settings_bgra.is_empty() {
                force_settings_blit = false;
                put_bgra_image(
                    &conn,
                    settings_win.win,
                    settings_win.gc,
                    settings_win.depth,
                    settings_win.w,
                    settings_win.h,
                    &last_settings_bgra,
                );
            }
        }

        let _ = conn.flush();
        thread::sleep(Duration::from_millis(16));
    }

    Ok(())
}

fn sync_overlay_window(conn: &RustConnection, ow: &mut X11OverlayWin, frame: &OverlayFrame) {
    if !frame.visible {
        if ow.mapped {
            let _ = conn.unmap_window(ow.win);
            ow.mapped = false;
        }
        return;
    }

    let geom_changed = ow.x != frame.x || ow.y != frame.y || ow.w != frame.width || ow.h != frame.height;
    if geom_changed {
        ow.x = frame.x;
        ow.y = frame.y;
        ow.w = frame.width.max(1);
        ow.h = frame.height.max(1);
        let aux = ConfigureWindowAux::new()
            .x(ow.x)
            .y(ow.y)
            .width(ow.w)
            .height(ow.h);
        let _ = conn.configure_window(ow.win, &aux);
    }

    if !ow.mapped {
        let _ = conn.map_window(ow.win);
        ow.mapped = true;
    }

    if frame.pixels_dirty && !frame.bgra.is_empty() {
        put_bgra_image(conn, ow.win, ow.gc, ow.depth, ow.w, ow.h, &frame.bgra);
    }
}

/// Chunked `put_image` so large overlays / Settings windows never exceed X11 max request size.
fn put_bgra_image(
    conn: &RustConnection,
    win: Window,
    gc: u32,
    depth: u8,
    w: u32,
    h: u32,
    bgra: &[u8],
) {
    let stride = (w as usize) * 4;
    if stride == 0 || bgra.len() < stride * (h as usize) {
        return;
    }
    let max_chunk_bytes = 240_000usize;
    let rows_per_chunk = (max_chunk_bytes / stride).max(1) as u32;
    let mut y = 0u32;
    while y < h {
        let chunk_h = rows_per_chunk.min(h - y);
        let start = (y as usize) * stride;
        let end = ((y + chunk_h) as usize) * stride;
        let _ = conn.put_image(
            ImageFormat::Z_PIXMAP,
            win,
            gc,
            w as u16,
            chunk_h as u16,
            0,
            y as i16,
            0,
            depth,
            &bgra[start..end],
        );
        y += chunk_h;
    }
}
