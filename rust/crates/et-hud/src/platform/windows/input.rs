//! Strictly passive Windows Raw Input (`WM_INPUT`, `RIDEV_INPUTSINK`, ZERO `WH_KEYBOARD_LL`)
//! and passive XInput gamepad poller (Easy Anti-Cheat safe).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use windows::Win32::Devices::HumanInterfaceDevice::{
    HID_USAGE_GENERIC_KEYBOARD, HID_USAGE_GENERIC_MOUSE, HID_USAGE_PAGE_GENERIC,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::{
    GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER,
    RAWKEYBOARD, RAWMOUSE, RIDEV_INPUTSINK, RID_INPUT, RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    VK_ADD, VK_BACK, VK_CAPITAL, VK_CONTROL, VK_DELETE, VK_DIVIDE, VK_DOWN, VK_END, VK_ESCAPE,
    VK_F1, VK_F10, VK_F11, VK_F12, VK_F2, VK_F3, VK_F4, VK_F5, VK_F6, VK_F7, VK_F8, VK_F9,
    VK_HOME, VK_INSERT, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU, VK_MULTIPLY,
    VK_NEXT, VK_OEM_1, VK_OEM_2, VK_OEM_3, VK_OEM_4, VK_OEM_5, VK_OEM_6, VK_OEM_7, VK_OEM_COMMA,
    VK_OEM_MINUS, VK_OEM_PERIOD, VK_OEM_PLUS, VK_PAUSE, VK_PRIOR, VK_RCONTROL, VK_RETURN, VK_RIGHT,
    VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SCROLL, VK_SHIFT, VK_SNAPSHOT, VK_SPACE, VK_SUBTRACT, VK_TAB,
    VK_UP,
};
use windows::Win32::UI::Input::XboxController::{
    XInputGetState, XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_BACK,
    XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT, XINPUT_GAMEPAD_DPAD_RIGHT,
    XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER, XINPUT_GAMEPAD_LEFT_THUMB,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_RIGHT_THUMB, XINPUT_GAMEPAD_START,
    XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y, XINPUT_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    RI_KEY_BREAK, RI_KEY_E0, RI_MOUSE_BUTTON_4_DOWN, RI_MOUSE_BUTTON_4_UP, RI_MOUSE_BUTTON_5_DOWN,
    RI_MOUSE_BUTTON_5_UP, RI_MOUSE_LEFT_BUTTON_DOWN, RI_MOUSE_LEFT_BUTTON_UP,
    RI_MOUSE_MIDDLE_BUTTON_DOWN, RI_MOUSE_MIDDLE_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN,
    RI_MOUSE_RIGHT_BUTTON_UP, RI_MOUSE_WHEEL,
};

use crate::platform::PlatformEvent;

pub fn register_passive_raw_input(hwnd: HWND) -> Result<(), String> {
    let devices = [
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_KEYBOARD,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
        RAWINPUTDEVICE {
            usUsagePage: HID_USAGE_PAGE_GENERIC,
            usUsage: HID_USAGE_GENERIC_MOUSE,
            dwFlags: RIDEV_INPUTSINK,
            hwndTarget: hwnd,
        },
    ];
    unsafe {
        RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32)
            .map_err(|e| format!("RegisterRawInputDevices failed: {e}"))
    }
}

pub fn decode_wm_input(lparam: isize, out: &mut Vec<PlatformEvent>) {
    let hraw = HRAWINPUT(lparam as *mut std::ffi::c_void);
    let header_size = std::mem::size_of::<RAWINPUTHEADER>() as u32;
    let mut size: u32 = 0;
    unsafe {
        if GetRawInputData(hraw, RID_INPUT, None, &mut size, header_size) == u32::MAX || size == 0 {
            return;
        }
        let mut buf = vec![0u8; size as usize];
        let got = GetRawInputData(
            hraw,
            RID_INPUT,
            Some(buf.as_mut_ptr() as *mut _),
            &mut size,
            header_size,
        );
        if got == u32::MAX || (got as usize) < std::mem::size_of::<RAWINPUTHEADER>() {
            return;
        }
        let raw = &*(buf.as_ptr() as *const RAWINPUT);
        let source = format!("win-raw-{:x}", raw.header.hDevice.0 as usize);
        if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
            decode_raw_keyboard(&raw.data.keyboard, &source, out);
        } else if raw.header.dwType == RIM_TYPEMOUSE.0 {
            decode_raw_mouse(&raw.data.mouse, &source, out);
        }
    }
}

fn decode_raw_keyboard(kb: &RAWKEYBOARD, source: &str, out: &mut Vec<PlatformEvent>) {
    let flags = kb.Flags as u32;
    let pressed = (flags & RI_KEY_BREAK) == 0;
    let is_e0 = (flags & RI_KEY_E0) != 0;
    let make = kb.MakeCode;
    let vkey = kb.VKey;

    // 1. NumLock-independent Numpad via PS/2 hardware scancodes (matches win_app.py 1:1!)
    if !is_e0 {
        let numpad = match make {
            0x52 => Some("KP0"),
            0x4F => Some("KP1"),
            0x50 => Some("KP2"),
            0x51 => Some("KP3"),
            0x4B => Some("KP4"),
            0x4C => Some("KP5"),
            0x4D => Some("KP6"),
            0x47 => Some("KP7"),
            0x48 => Some("KP8"),
            0x49 => Some("KP9"),
            0x53 => Some("KPDOT"),
            _ => None,
        };
        if let Some(kp) = numpad {
            if pressed {
                out.push(PlatformEvent::Numpad {
                    key: kp.to_string(),
                });
            }
            return;
        }
    } else if make == 0x1C {
        if pressed {
            out.push(PlatformEvent::Numpad {
                key: "KPENTER".to_string(),
            });
        }
        return;
    }

    // 2. Function hotkeys F1..F12
    let fkey = match vkey {
        v if v == VK_F1.0 => Some("F1"),
        v if v == VK_F2.0 => Some("F2"),
        v if v == VK_F3.0 => Some("F3"),
        v if v == VK_F4.0 => Some("F4"),
        v if v == VK_F5.0 => Some("F5"),
        v if v == VK_F6.0 => Some("F6"),
        v if v == VK_F7.0 => Some("F7"),
        v if v == VK_F8.0 => Some("F8"),
        v if v == VK_F9.0 => Some("F9"),
        v if v == VK_F10.0 => Some("F10"),
        v if v == VK_F11.0 => Some("F11"),
        v if v == VK_F12.0 => Some("F12"),
        _ => None,
    };
    if let Some(fk) = fkey {
        out.push(PlatformEvent::Hotkey {
            key: fk.to_string(),
            pressed,
            source: source.to_string(),
        });
        return;
    }

    // 3. Modifiers
    if vkey == VK_CONTROL.0 || vkey == VK_LCONTROL.0 || vkey == VK_RCONTROL.0 {
        let name = if is_e0 || vkey == VK_RCONTROL.0 {
            "CTRL_R"
        } else {
            "CTRL_L"
        };
        out.push(PlatformEvent::Modifier {
            name: name.to_string(),
            pressed,
            source: source.to_string(),
        });
        return;
    }
    if vkey == VK_MENU.0 || vkey == VK_LMENU.0 || vkey == VK_RMENU.0 {
        let name = if is_e0 || vkey == VK_RMENU.0 {
            "ALT_R"
        } else {
            "ALT_L"
        };
        out.push(PlatformEvent::Modifier {
            name: name.to_string(),
            pressed,
            source: source.to_string(),
        });
        return;
    }
    if vkey == VK_LWIN.0 || vkey == VK_RWIN.0 {
        out.push(PlatformEvent::Modifier {
            name: if vkey == VK_RWIN.0 { "META_R" } else { "META_L" }.to_string(),
            pressed,
            source: source.to_string(),
        });
        return;
    }
    if vkey == VK_SHIFT.0 || vkey == VK_LSHIFT.0 || vkey == VK_RSHIFT.0 {
        let name = if make == 0x36 || vkey == VK_RSHIFT.0 {
            "SHIFT_R"
        } else {
            "SHIFT_L"
        };
        out.push(PlatformEvent::Key {
            name: name.to_string(),
            pressed,
            source: source.to_string(),
        });
        return;
    }

    // 4. Picker control keys
    if vkey == VK_ESCAPE.0 {
        if pressed {
            out.push(PlatformEvent::PickerKey {
                key: "ESC".to_string(),
            });
        }
        return;
    }
    if vkey == VK_BACK.0 {
        if pressed {
            out.push(PlatformEvent::PickerKey {
                key: "BACKSPACE".to_string(),
            });
        }
        return;
    }
    if vkey == VK_RETURN.0 {
        if pressed {
            out.push(PlatformEvent::PickerKey {
                key: "ENTER".to_string(),
            });
        }
        return;
    }

    // 5. Standard KBM + alphanumeric keys
    let key_name = match vkey {
        v if v == VK_SPACE.0 => Some("SPACE".to_string()),
        v if v == VK_TAB.0 => Some("TAB".to_string()),
        v if v == VK_CAPITAL.0 => Some("CAPS".to_string()),
        0x30..=0x39 => Some(((vkey as u8) as char).to_string()),
        0x41..=0x5A => Some(((vkey as u8) as char).to_string()),
        _ => None,
    };
    if let Some(name) = key_name {
        out.push(PlatformEvent::Key {
            name,
            pressed,
            source: source.to_string(),
        });
        return;
    }

    // 6. Extra bindable navigation / keypad-op / punctuation hotkeys
    let extra_hk = match vkey {
        v if v == VK_INSERT.0 => Some("INSERT"),
        v if v == VK_DELETE.0 => Some("DELETE"),
        v if v == VK_HOME.0 => Some("HOME"),
        v if v == VK_END.0 => Some("END"),
        v if v == VK_PRIOR.0 => Some("PGUP"),
        v if v == VK_NEXT.0 => Some("PGDN"),
        v if v == VK_UP.0 => Some("UP"),
        v if v == VK_DOWN.0 => Some("DOWN"),
        v if v == VK_LEFT.0 => Some("LEFT"),
        v if v == VK_RIGHT.0 => Some("RIGHT"),
        v if v == VK_ADD.0 => Some("KPPLUS"),
        v if v == VK_SUBTRACT.0 => Some("KPMINUS"),
        v if v == VK_MULTIPLY.0 => Some("KPMULT"),
        v if v == VK_DIVIDE.0 => Some("KPDIV"),
        v if v == VK_PAUSE.0 => Some("PAUSE"),
        v if v == VK_SCROLL.0 => Some("SCROLLLOCK"),
        v if v == VK_SNAPSHOT.0 => Some("PRINT"),
        v if v == VK_OEM_MINUS.0 => Some("-"),
        v if v == VK_OEM_PLUS.0 => Some("="),
        v if v == VK_OEM_4.0 => Some("["),
        v if v == VK_OEM_6.0 => Some("]"),
        v if v == VK_OEM_1.0 => Some(";"),
        v if v == VK_OEM_7.0 => Some("'"),
        v if v == VK_OEM_COMMA.0 => Some(","),
        v if v == VK_OEM_PERIOD.0 => Some("."),
        v if v == VK_OEM_2.0 => Some("/"),
        v if v == VK_OEM_5.0 => Some("\\"),
        v if v == VK_OEM_3.0 => Some("`"),
        _ => None,
    };
    if let Some(hk) = extra_hk {
        out.push(PlatformEvent::Hotkey {
            key: hk.to_string(),
            pressed,
            source: source.to_string(),
        });
    }
}

fn decode_raw_mouse(m: &RAWMOUSE, source: &str, out: &mut Vec<PlatformEvent>) {
    let flags = unsafe { m.Anonymous.Anonymous.usButtonFlags } as u32;
    let pairs: &[(u32, &str, bool)] = &[
        (RI_MOUSE_LEFT_BUTTON_DOWN, "M1", true),
        (RI_MOUSE_LEFT_BUTTON_UP, "M1", false),
        (RI_MOUSE_RIGHT_BUTTON_DOWN, "M2", true),
        (RI_MOUSE_RIGHT_BUTTON_UP, "M2", false),
        (RI_MOUSE_MIDDLE_BUTTON_DOWN, "M3", true),
        (RI_MOUSE_MIDDLE_BUTTON_UP, "M3", false),
        (RI_MOUSE_BUTTON_4_DOWN, "M4", true),
        (RI_MOUSE_BUTTON_4_UP, "M4", false),
        (RI_MOUSE_BUTTON_5_DOWN, "M5", true),
        (RI_MOUSE_BUTTON_5_UP, "M5", false),
    ];
    for &(mask, name, pressed) in pairs {
        if (flags & mask) != 0 {
            out.push(PlatformEvent::MouseButton {
                name: name.to_string(),
                pressed,
                source: source.to_string(),
            });
        }
    }
    if (flags & RI_MOUSE_WHEEL) != 0 {
        let delta = unsafe { m.Anonymous.Anonymous.usButtonData } as i16;
        if delta > 0 {
            out.push(PlatformEvent::MouseScroll { direction: 1 });
        } else if delta < 0 {
            out.push(PlatformEvent::MouseScroll { direction: -1 });
        }
    }
    if m.lLastX != 0 || m.lLastY != 0 {
        out.push(PlatformEvent::MouseMotion {
            dx: m.lLastX as f64,
            dy: m.lLastY as f64,
        });
    }
}

/// Passive XInput poller thread for Xbox / Steam Input virtual gamepads on Windows.
pub fn spawn_xinput_poller(tx: Sender<PlatformEvent>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("et-win-xinput".to_string())
        .spawn(move || {
            let mut prev_btns: [u16; 4] = [0; 4];
            let btn_map: &[(u16, &str)] = &[
                (XINPUT_GAMEPAD_A.0, "SOUTH"),
                (XINPUT_GAMEPAD_B.0, "EAST"),
                (XINPUT_GAMEPAD_X.0, "WEST"),
                (XINPUT_GAMEPAD_Y.0, "NORTH"),
                (XINPUT_GAMEPAD_LEFT_SHOULDER.0, "LB"),
                (XINPUT_GAMEPAD_RIGHT_SHOULDER.0, "RB"),
                (XINPUT_GAMEPAD_LEFT_THUMB.0, "L3"),
                (XINPUT_GAMEPAD_RIGHT_THUMB.0, "R3"),
                (XINPUT_GAMEPAD_BACK.0, "BACK"),
                (XINPUT_GAMEPAD_START.0, "START"),
                (XINPUT_GAMEPAD_DPAD_UP.0, "DPAD_UP"),
                (XINPUT_GAMEPAD_DPAD_DOWN.0, "DPAD_DOWN"),
                (XINPUT_GAMEPAD_DPAD_LEFT.0, "DPAD_LEFT"),
                (XINPUT_GAMEPAD_DPAD_RIGHT.0, "DPAD_RIGHT"),
            ];

            while !stop.load(Ordering::Relaxed) {
                let mut any_connected = false;
                for pad in 0..4u32 {
                    let mut st = XINPUT_STATE::default();
                    let ok = unsafe { XInputGetState(pad, &mut st) } == 0;
                    if !ok {
                        continue;
                    }
                    any_connected = true;
                    let src = format!("xinput-{pad}");
                    let gp = st.Gamepad;
                    let changed = gp.wButtons.0 ^ prev_btns[pad as usize];
                    if changed != 0 {
                        for &(bit, name) in btn_map {
                            if (changed & bit) != 0 {
                                let _ = tx.send(PlatformEvent::GamepadButton {
                                    name: name.to_string(),
                                    pressed: (gp.wButtons.0 & bit) != 0,
                                    source: src.clone(),
                                });
                            }
                        }
                        prev_btns[pad as usize] = gp.wButtons.0;
                    }
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "LX",
                        value: (gp.sThumbLX as f64 / 32767.0).clamp(-1.0, 1.0),
                    });
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "LY",
                        value: (-gp.sThumbLY as f64 / 32767.0).clamp(-1.0, 1.0),
                    });
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "RX",
                        value: (gp.sThumbRX as f64 / 32767.0).clamp(-1.0, 1.0),
                    });
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "RY",
                        value: (-gp.sThumbRY as f64 / 32767.0).clamp(-1.0, 1.0),
                    });
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "LT",
                        value: (gp.bLeftTrigger as f64 / 255.0).clamp(0.0, 1.0),
                    });
                    let _ = tx.send(PlatformEvent::GamepadAxis {
                        axis: "RT",
                        value: (gp.bRightTrigger as f64 / 255.0).clamp(0.0, 1.0),
                    });
                }
                thread::sleep(Duration::from_millis(if any_connected { 16 } else { 400 }));
            }
        })
        .ok();
}
