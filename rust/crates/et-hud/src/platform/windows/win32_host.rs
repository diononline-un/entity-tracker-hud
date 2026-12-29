//! Native Win32 host owning all 6 click-through `UpdateLayeredWindow` overlays, the frameless
//! `0 px` Obsidian Settings window (`StretchDIBits`), passive Raw Input, and System Tray icon.

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::Receiver;

use et_render::canvas::{pixmap_to_bgra_premul, Canvas, TextEngine};
use et_render::settings_canvas::{WINDOW_HEIGHT, WINDOW_WIDTH};
use et_render::sigil::draw_hud_sigil;
use et_settings::events::{Modifiers, UiEvent, UiKey};
use tiny_skia::Pixmap;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, COLORREF, ERROR_ALREADY_EXISTS, HANDLE, HINSTANCE, HWND, LPARAM,
    LRESULT, POINT, SIZE, WPARAM,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateBitmap, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject,
    EndPaint, GetDC, InvalidateRect, ReleaseDC, SelectObject, StretchDIBits, AC_SRC_ALPHA,
    AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP,
    PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, VK_BACK, VK_CONTROL, VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_HOME, VK_INSERT, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BringWindowToTop, CreateIconIndirect, CreatePopupMenu, CreateWindowExW,
    DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW,
    GetCursorPos, KillTimer, LoadCursorW, LoadIconW, PeekMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SendMessageW, SetForegroundWindow, SetTimer,
    SetWindowPos, ShowWindow, TrackPopupMenu, TranslateMessage, UpdateLayeredWindow, CS_HREDRAW,
    CS_VREDRAW, HICON, HTCAPTION, HWND_BROADCAST, HWND_TOPMOST, ICONINFO, IDC_ARROW,
    IDI_APPLICATION, MF_SEPARATOR, MF_STRING, MSG, PM_REMOVE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SW_HIDE, SW_SHOW, SW_SHOWNOACTIVATE, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, ULW_ALPHA, WM_APP, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_INPUT,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEWHEEL, WM_MOUSEMOVE, WM_NCLBUTTONDOWN,
    WM_PAINT, WM_RBUTTONUP, WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use crate::platform::windows::input::{decode_wm_input, register_passive_raw_input};
use crate::platform::windows::system::read_win32_clipboard_text;
use crate::platform::{OverlayFrame, OverlayKind, PlatformEvent};
use crate::runtime::HudRuntime;

const WM_TRAY_ICON: u32 = WM_APP + 42;
const CMD_TRAY_SETTINGS: usize = 1001;
const CMD_TRAY_MOONWALK: usize = 1002;
const CMD_TRAY_MAP: usize = 1003;
const CMD_TRAY_STATS: usize = 1004;
const CMD_TRAY_UPDATE: usize = 1005;
const CMD_TRAY_QUIT: usize = 1009;
const TICK_TIMER_ID: usize = 1;

static WAKE_MSG_ID: AtomicU32 = AtomicU32::new(0);

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wake_message_id() -> u32 {
    let cached = WAKE_MSG_ID.load(Ordering::Relaxed);
    if cached != 0 {
        return cached;
    }
    let name = wide_z("EntityTrackerHUD_WakeSettings_v2");
    let id = unsafe { RegisterWindowMessageW(PCWSTR(name.as_ptr())) };
    WAKE_MSG_ID.store(id, Ordering::Relaxed);
    id
}

pub struct WindowsInstanceGuard {
    handle: HANDLE,
}

impl Drop for WindowsInstanceGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

/// Acquire per-user Win32 single-instance mutex. If an instance is already active,
/// wakes its Settings window so launching from Start Menu / Desktop never stacks overlays.
pub fn acquire_windows_single_instance() -> Option<WindowsInstanceGuard> {
    let mutex_name = wide_z("Local\\EntityTrackerHUD_SingleInstance_v2");
    let wake_id = wake_message_id();
    unsafe {
        let Ok(handle) = CreateMutexW(None, false, PCWSTR(mutex_name.as_ptr())) else {
            return None;
        };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let cls = wide_z("EntityTrackerHudSettings");
            if let Ok(existing) = FindWindowW(PCWSTR(cls.as_ptr()), PCWSTR::null()) {
                if !existing.0.is_null() {
                    let _ = PostMessageW(existing, wake_id, WPARAM(0), LPARAM(0));
                } else {
                    let _ = PostMessageW(HWND_BROADCAST, wake_id, WPARAM(0), LPARAM(0));
                }
            } else {
                let _ = PostMessageW(HWND_BROADCAST, wake_id, WPARAM(0), LPARAM(0));
            }
            let _ = CloseHandle(handle);
            return None;
        }
        Some(WindowsInstanceGuard { handle })
    }
}

/// Render our canonical 0 px Clairvoyance eye sigil into a native 32×32 Win32 HICON.
fn build_clairvoyance_hicon() -> Option<HICON> {
    let size = 32i32;
    let mut pm = Pixmap::new(size as u32, size as u32)?;
    let mut te = TextEngine::new();
    {
        let mut c = Canvas::new(&mut pm, &mut te, 1.0, 0.0, 0.0);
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
    let bgra = pixmap_to_bgra_premul(&pm);
    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size,
            biHeight: -size,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        let color_bmp = match CreateDIBSection(
            screen_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            None,
            0,
        ) {
            Ok(b) => b,
            Err(_) => {
                let _ = ReleaseDC(HWND::default(), screen_dc);
                return None;
            }
        };
        if !bits_ptr.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (size * size * 4) as usize);
            dst.copy_from_slice(&bgra[..dst.len()]);
        }
        let mask_bmp: HBITMAP = CreateBitmap(size, size, 1, 1, None);
        let ii = ICONINFO {
            fIcon: true.into(),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        let hicon = CreateIconIndirect(&ii).ok();
        let _ = DeleteObject(color_bmp);
        let _ = DeleteObject(mask_bmp);
        let _ = ReleaseDC(HWND::default(), screen_dc);
        hicon
    }
}

fn current_mods() -> Modifiers {
    unsafe {
        Modifiers {
            shift: (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0,
            ctrl: (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0,
            alt: (GetKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0,
        }
    }
}

struct SettingsPaintBuf {
    w: u32,
    h: u32,
    bgra: Vec<u8>,
}

thread_local! {
    static PENDING_EVENTS: RefCell<Vec<PlatformEvent>> = const { RefCell::new(Vec::new()) };
    static SETTINGS_BUF: RefCell<SettingsPaintBuf> = const {
        RefCell::new(SettingsPaintBuf { w: 0, h: 0, bgra: Vec::new() })
    };
}

unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let wake_id = WAKE_MSG_ID.load(Ordering::Relaxed);
    if wake_id != 0 && msg == wake_id {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::ShowSettings));
        return LRESULT(0);
    }

    match msg {
        WM_INPUT => {
            PENDING_EVENTS.with(|q| decode_wm_input(lparam.0, &mut q.borrow_mut()));
            return LRESULT(0);
        }
        WM_TRAY_ICON => {
            let sub = (lparam.0 & 0xFFFF) as u32;
            if sub == WM_LBUTTONUP {
                PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::TrayActivate));
            } else if sub == WM_RBUTTONUP {
                show_tray_menu(hwnd);
            }
            return LRESULT(0);
        }
        WM_COMMAND => {
            let cmd = wparam.0 & 0xFFFF;
            match cmd {
                CMD_TRAY_SETTINGS => {
                    PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::ShowSettings));
                }
                CMD_TRAY_MOONWALK => {
                    PENDING_EVENTS.with(|q| {
                        q.borrow_mut()
                            .push(PlatformEvent::TrayToggleOverlay(OverlayKind::Moonwalk));
                    });
                }
                CMD_TRAY_MAP => {
                    PENDING_EVENTS.with(|q| {
                        q.borrow_mut()
                            .push(PlatformEvent::TrayToggleOverlay(OverlayKind::Map));
                    });
                }
                CMD_TRAY_STATS => {
                    PENDING_EVENTS.with(|q| {
                        q.borrow_mut()
                            .push(PlatformEvent::TrayToggleOverlay(OverlayKind::Stats));
                    });
                }
                CMD_TRAY_UPDATE => {
                    PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::TrayCheckUpdates));
                }
                CMD_TRAY_QUIT => {
                    PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::Quit));
                }
                _ => {}
            }
            return LRESULT(0);
        }
        WM_CLOSE => {
            // Hide to tray cleanly instead of freezing or terminating
            let _ = ShowWindow(hwnd, SW_HIDE);
            PENDING_EVENTS.with(|q| q.borrow_mut().push(PlatformEvent::ToggleSettings));
            return LRESULT(0);
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mods = current_mods();
            PENDING_EVENTS.with(|q| {
                q.borrow_mut()
                    .push(PlatformEvent::SettingsUi(UiEvent::PointerMove { x, y, mods }));
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mods = current_mods();
            PENDING_EVENTS.with(|q| {
                q.borrow_mut()
                    .push(PlatformEvent::SettingsUi(UiEvent::PointerDown { x, y, mods }));
            });
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            let x = (lparam.0 & 0xFFFF) as i16 as f32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
            let mods = current_mods();
            PENDING_EVENTS.with(|q| {
                q.borrow_mut()
                    .push(PlatformEvent::SettingsUi(UiEvent::PointerUp { x, y, mods }));
            });
            return LRESULT(0);
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            let dy = if delta > 0 { -1.0 } else { 1.0 };
            PENDING_EVENTS.with(|q| {
                q.borrow_mut()
                    .push(PlatformEvent::SettingsUi(UiEvent::Scroll { dx: 0.0, dy }));
            });
            return LRESULT(0);
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            let mods = current_mods();
            if (vk == b'V' as u16 && mods.ctrl) || (vk == VK_INSERT.0 && mods.shift) {
                if let Some(text) = read_win32_clipboard_text() {
                    PENDING_EVENTS.with(|q| {
                        q.borrow_mut()
                            .push(PlatformEvent::SettingsUi(UiEvent::Paste(text)));
                    });
                }
                return LRESULT(0);
            }
            if vk == b'A' as u16 && mods.ctrl {
                PENDING_EVENTS.with(|q| {
                    q.borrow_mut().push(PlatformEvent::SettingsUi(UiEvent::KeyDown {
                        key: UiKey::Char('a'),
                        mods,
                    }));
                });
                return LRESULT(0);
            }
            let key = match vk {
                v if v == VK_ESCAPE.0 => Some(UiKey::Escape),
                v if v == VK_RETURN.0 => Some(UiKey::Enter),
                v if v == VK_BACK.0 => Some(UiKey::Backspace),
                v if v == VK_DELETE.0 => Some(UiKey::Delete),
                v if v == VK_LEFT.0 => Some(UiKey::Left),
                v if v == VK_RIGHT.0 => Some(UiKey::Right),
                v if v == VK_UP.0 => Some(UiKey::Up),
                v if v == VK_DOWN.0 => Some(UiKey::Down),
                v if v == VK_HOME.0 => Some(UiKey::Home),
                v if v == VK_END.0 => Some(UiKey::End),
                v if v == VK_TAB.0 => Some(UiKey::Tab),
                _ => None,
            };
            if let Some(k) = key {
                PENDING_EVENTS.with(|q| {
                    q.borrow_mut()
                        .push(PlatformEvent::SettingsUi(UiEvent::KeyDown { key: k, mods }));
                });
            }
            return LRESULT(0);
        }
        WM_CHAR => {
            let mods = current_mods();
            if !mods.ctrl && !mods.alt {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if !ch.is_control() {
                        PENDING_EVENTS.with(|q| {
                            q.borrow_mut().push(PlatformEvent::SettingsUi(UiEvent::KeyDown {
                                key: UiKey::Char(ch),
                                mods,
                            }));
                        });
                    }
                }
            }
            return LRESULT(0);
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_BUF.with(|b| {
                let buf = b.borrow();
                if buf.w > 0 && buf.h > 0 && !buf.bgra.is_empty() {
                    let mut bmi = BITMAPINFO::default();
                    bmi.bmiHeader = BITMAPINFOHEADER {
                        biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: buf.w as i32,
                        biHeight: -(buf.h as i32), // top-down
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    };
                    let _ = StretchDIBits(
                        hdc,
                        0,
                        0,
                        buf.w as i32,
                        buf.h as i32,
                        0,
                        0,
                        buf.w as i32,
                        buf.h as i32,
                        Some(buf.bgra.as_ptr() as *const _),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
            });
            let _ = EndPaint(hwnd, &ps);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else {
        return;
    };
    let show_lbl = wide_z("Show / Hide Settings (F8)");
    let mw_lbl = wide_z("Toggle Moonwalk Coach");
    let map_lbl = wide_z("Toggle Callout Maps");
    let stats_lbl = wide_z("Toggle Home Stats Board");
    let upd_lbl = wide_z("Check for Updates");
    let quit_lbl = wide_z("Quit Entity Tracker HUD");
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_SETTINGS, PCWSTR(show_lbl.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_MOONWALK, PCWSTR(mw_lbl.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_MAP, PCWSTR(map_lbl.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_STATS, PCWSTR(stats_lbl.as_ptr()));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_UPDATE, PCWSTR(upd_lbl.as_ptr()));
    let _ = AppendMenuW(menu, MF_STRING, CMD_TRAY_QUIT, PCWSTR(quit_lbl.as_ptr()));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(menu, TPM_LEFTALIGN | TPM_BOTTOMALIGN, pt.x, pt.y, 0, hwnd, None);
    let _ = DestroyMenu(menu);
}

fn add_tray_icon(hwnd: HWND, custom_icon: Option<HICON>) -> NOTIFYICONDATAW {
    let hicon = custom_icon.unwrap_or_else(|| unsafe {
        LoadIconW(HINSTANCE::default(), IDI_APPLICATION).unwrap_or_default()
    });
    let mut nid = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
        uCallbackMessage: WM_TRAY_ICON,
        hIcon: hicon,
        ..Default::default()
    };
    let tip = "Entity Tracker HUD (F8 Settings)";
    for (dst, src) in nid.szTip.iter_mut().zip(tip.encode_utf16()) {
        *dst = src;
    }
    unsafe {
        let _ = Shell_NotifyIconW(NIM_ADD, &nid);
    }
    nid
}

fn update_layered_overlay(hwnd: HWND, frame: &OverlayFrame) {
    if !frame.visible {
        unsafe {
            let _ = ShowWindow(hwnd, SW_HIDE);
        }
        return;
    }
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    if !frame.pixels_dirty || frame.bgra.is_empty() {
        unsafe {
            let _ = SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                frame.x,
                frame.y,
                frame.width as i32,
                frame.height as i32,
                SWP_NOACTIVATE | SWP_NOSIZE,
            );
        }
        return;
    }

    let w = frame.width as i32;
    let h = frame.height as i32;
    unsafe {
        let screen_dc = GetDC(HWND::default());
        let mem_dc = CreateCompatibleDC(screen_dc);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let mut bits_ptr: *mut std::ffi::c_void = std::ptr::null_mut();
        if let Ok(hbmp) =
            CreateDIBSection(screen_dc, &bmi, DIB_RGB_COLORS, &mut bits_ptr, None, 0)
        {
            if !bits_ptr.is_null() {
                let dst = std::slice::from_raw_parts_mut(bits_ptr as *mut u8, (w * h * 4) as usize);
                let copy_len = dst.len().min(frame.bgra.len());
                dst[..copy_len].copy_from_slice(&frame.bgra[..copy_len]);

                let old = SelectObject(mem_dc, hbmp);
                let dst_pt = POINT {
                    x: frame.x,
                    y: frame.y,
                };
                let size = SIZE { cx: w, cy: h };
                let src_pt = POINT { x: 0, y: 0 };
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let _ = UpdateLayeredWindow(
                    hwnd,
                    screen_dc,
                    Some(&dst_pt),
                    Some(&size),
                    mem_dc,
                    Some(&src_pt),
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    frame.x,
                    frame.y,
                    w,
                    h,
                    SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE,
                );
                SelectObject(mem_dc, old);
            }
            let _ = DeleteObject(hbmp);
        }
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);
    }
}

pub fn run_win32_loop(
    runtime: &mut HudRuntime,
    rx: Receiver<PlatformEvent>,
) -> Result<(), String> {
    let _ = wake_message_id();
    let custom_hicon = build_clairvoyance_hicon();
    let hinstance: HINSTANCE = unsafe { GetModuleHandleW(None).map_err(|e| e.to_string())?.into() };
    let ov_class = wide_z("EntityTrackerHudOverlay");
    let set_class = wide_z("EntityTrackerHudSettings");
    let cursor = unsafe { LoadCursorW(HINSTANCE::default(), IDC_ARROW).unwrap_or_default() };

    unsafe {
        let wc_ov = WNDCLASSW {
            lpfnWndProc: Some(overlay_wnd_proc),
            hInstance: hinstance,
            lpszClassName: PCWSTR(ov_class.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc_ov);

        let wc_set = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(settings_wnd_proc),
            hInstance: hinstance,
            hIcon: custom_hicon.unwrap_or_default(),
            hCursor: cursor,
            lpszClassName: PCWSTR(set_class.as_ptr()),
            ..Default::default()
        };
        RegisterClassW(&wc_set);
    }

    // 1. Create the click-through layered overlay windows
    let mut overlay_hwnds: HashMap<OverlayKind, HWND> = HashMap::new();
    for &kind in OverlayKind::ALL {
        let title = wide_z(kind.namespace());
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOACTIVATE
                    | WS_EX_TOOLWINDOW,
                PCWSTR(ov_class.as_ptr()),
                PCWSTR(title.as_ptr()),
                WS_POPUP,
                0,
                0,
                16,
                16,
                HWND::default(),
                None,
                hinstance,
                None,
            )
            .map_err(|e| format!("CreateWindowExW overlay failed: {e}"))?
        };
        overlay_hwnds.insert(kind, hwnd);
    }

    // 2. Create frameless 0 px Obsidian Settings window (also owns Raw Input & System Tray)
    let mon = runtime.active_monitor();
    let sx = mon.x + (mon.width - WINDOW_WIDTH as i32) / 2;
    let sy = mon.y + (mon.height - WINDOW_HEIGHT as i32) / 2;
    let title = wide_z("Entity Tracker HUD");
    let set_hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST,
            PCWSTR(set_class.as_ptr()),
            PCWSTR(title.as_ptr()),
            WS_POPUP,
            sx,
            sy,
            WINDOW_WIDTH as i32,
            WINDOW_HEIGHT as i32,
            HWND::default(),
            None,
            hinstance,
            None,
        )
        .map_err(|e| format!("CreateWindowExW settings failed: {e}"))?
    };

    let _ = register_passive_raw_input(set_hwnd);
    let tray_nid = add_tray_icon(set_hwnd, custom_hicon);
    let mut settings_shown = false;

    unsafe {
        let _ = SetTimer(set_hwnd, TICK_TIMER_ID, 16, None);
    }

    // 3. Native Win32 message & 60 Hz frame loop
    let mut msg = MSG::default();
    while !runtime.quit_requested {
        unsafe {
            while PeekMessageW(&mut msg, HWND::default(), 0, 0, PM_REMOVE).as_bool() {
                if msg.message == windows::Win32::UI::WindowsAndMessaging::WM_QUIT {
                    runtime.quit_requested = true;
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                if msg.message == WM_TIMER {
                    break;
                }
            }
        }

        // Drain channel events (WASAPI, XInput, OCR) + WinProc queued events (Raw Input, UI, Tray)
        while let Ok(ev) = rx.try_recv() {
            runtime.handle_event(ev);
        }
        let queued: Vec<PlatformEvent> = PENDING_EVENTS.with(|q| q.borrow_mut().drain(..).collect());
        for ev in queued {
            runtime.handle_event(ev);
        }

        if runtime.start_window_drag_requested {
            runtime.start_window_drag_requested = false;
            unsafe {
                let _ = ReleaseCapture();
                let _ = SendMessageW(set_hwnd, WM_NCLBUTTONDOWN, WPARAM(HTCAPTION as usize), LPARAM(0));
            }
        }

        let frames = runtime.tick();
        for frame in &frames {
            if let Some(&hwnd) = overlay_hwnds.get(&frame.kind) {
                update_layered_overlay(hwnd, frame);
            }
        }

        if runtime.force_reopen_settings {
            runtime.force_reopen_settings = false;
            unsafe {
                let _ = SetWindowPos(
                    set_hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                let _ = BringWindowToTop(set_hwnd);
                let _ = SetForegroundWindow(set_hwnd);
            }
            settings_shown = true;
        }
        if runtime.settings_visible != settings_shown {
            settings_shown = runtime.settings_visible;
            unsafe {
                if settings_shown {
                    let _ = SetWindowPos(
                        set_hwnd,
                        HWND_TOPMOST,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                    );
                    let _ = BringWindowToTop(set_hwnd);
                    let _ = SetForegroundWindow(set_hwnd);
                } else {
                    let _ = ShowWindow(set_hwnd, SW_HIDE);
                }
            }
        }
        if settings_shown {
            if let Some((w, h, bgra)) = runtime.render_settings_if_dirty() {
                SETTINGS_BUF.with(|b| {
                    let mut buf = b.borrow_mut();
                    buf.w = w;
                    buf.h = h;
                    buf.bgra = bgra;
                });
                unsafe {
                    let _ = InvalidateRect(set_hwnd, None, false);
                }
            }
        }

        std::thread::sleep(std::time::Duration::from_millis(8));
    }

    unsafe {
        let _ = KillTimer(set_hwnd, TICK_TIMER_ID);
        let _ = Shell_NotifyIconW(NIM_DELETE, &tray_nid);
        if let Some(hicon) = custom_hicon {
            let _ = DestroyIcon(hicon);
        }
        for (_, hwnd) in overlay_hwnds {
            let _ = DestroyWindow(hwnd);
        }
        let _ = DestroyWindow(set_hwnd);
    }
    Ok(())
}
