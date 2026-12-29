//! Strictly passive Linux `/dev/input/event*` monitor (ZERO `EVIOCGRAB`, Easy Anti-Cheat safe).
//!
//! Matches `dbd_overlay/events.py` 1:1 for KBM, mouse buttons/motion/scroll, Numpad blind-grid,
//! F5 picker keys, and Xbox / PlayStation DualSense / DualShock controllers.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use evdev::{AbsoluteAxisType, Device, InputEventKind, Key, RelativeAxisType};

use crate::platform::PlatformEvent;

const UDEV_RULE_PATH: &str = "/etc/udev/rules.d/71-entity-tracker-hud-input.rules";
const UDEV_RULE_CONTENT: &str = "# Entity Tracker HUD — passive read-only evdev access for active seat user\n\
SUBSYSTEM==\"input\", KERNEL==\"event*\", TAG+=\"uaccess\"\n";

fn is_sony_gamepad(name: &str, vendor_id: u16) -> bool {
    if vendor_id == 0x054C {
        return true;
    }
    let low = name.to_lowercase();
    ["sony", "dualsense", "dualshock", "playstation", "wireless controller"]
        .iter()
        .any(|tok| low.contains(tok))
}

fn normalize_abs_axis(value: i32, min_val: i32, max_val: i32, trigger: bool) -> f64 {
    let span = (max_val - min_val) as f64;
    if span <= 0.0 {
        return 0.0;
    }
    if trigger {
        return ((value as f64 - min_val as f64) / span).clamp(0.0, 1.0);
    }
    let mid = (min_val as f64 + max_val as f64) * 0.5;
    let half = span * 0.5;
    if half <= 0.0 {
        return 0.0;
    }
    ((value as f64 - mid) / half).clamp(-1.0, 1.0)
}

pub fn check_input_access() -> (bool, String) {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return (true, "No /dev/input directory (headless/container)".to_string());
    };
    let mut total = 0usize;
    let mut readable = 0usize;
    for entry in entries.flatten() {
        let name = entry.file_name();
        if !name.to_string_lossy().starts_with("event") {
            continue;
        }
        total += 1;
        if OpenOptions::new().read(true).open(entry.path()).is_ok() {
            readable += 1;
        }
    }
    if total == 0 || readable > 0 {
        (true, format!("Passive evdev ready ({readable}/{total} devices readable)"))
    } else {
        (
            false,
            "Input access not granted — enable Linux read access for keyboard, mouse, controller & hotkeys"
                .to_string(),
        )
    }
}

pub fn grant_input_access_udev() -> (bool, String) {
    let script = format!(
        "printf '%s' '{}' > '{}' && udevadm control --reload-rules && udevadm trigger --subsystem-match=input",
        UDEV_RULE_CONTENT.replace('\'', "'\\''"),
        UDEV_RULE_PATH
    );
    match Command::new("pkexec").args(["sh", "-c", &script]).status() {
        Ok(st) if st.success() => {
            thread::sleep(Duration::from_millis(300));
            let (ok, _) = check_input_access();
            if ok {
                (true, "Input access enabled via udev (uaccess) — live immediately!".to_string())
            } else {
                (true, "udev rule installed — reconnect devices or re-login if inputs stay idle.".to_string())
            }
        }
        Ok(_) => (
            false,
            "Authorization cancelled — run `entity-tracker-hud --setup-input` or add user to `input` group."
                .to_string(),
        ),
        Err(e) => (false, format!("pkexec unavailable ({e}) — run with sudo or join `input` group.")),
    }
}

pub fn print_evdev_devices() {
    let Ok(entries) = fs::read_dir("/dev/input") else {
        println!("No /dev/input directory found.");
        return;
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .map(|n| n.to_string_lossy().starts_with("event"))
                .unwrap_or(false)
        })
        .collect();
    paths.sort();

    let mut found = 0usize;
    for path in paths {
        if let Ok(dev) = Device::open(&path) {
            found += 1;
            let name = dev.name().unwrap_or("Unknown");
            let id = dev.input_id();
            println!(
                "{} | {} (vendor=0x{:04x} product=0x{:04x})",
                path.display(),
                name,
                id.vendor(),
                id.product()
            );
        }
    }
    if found == 0 {
        println!("No readable /dev/input/event* devices. Run `entity-tracker-hud --setup-input` to grant passive read access.");
    }
}

struct OpenedDevice {
    path: String,
    device: Device,
    sony_gamepad: bool,
    abs_caps: HashMap<u16, (i32, i32)>,
    bt_xbox_triggers: bool,
}

fn scan_devices() -> Vec<OpenedDevice> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir("/dev/input") else {
        return out;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if !p
            .file_name()
            .map(|n| n.to_string_lossy().starts_with("event"))
            .unwrap_or(false)
        {
            continue;
        }
        // Strictly open read-only without EVIOCGRAB (passive EAC boundary).
        let Ok(dev) = Device::open(&p) else {
            continue;
        };
        let has_keys = dev.supported_keys().is_some();
        let has_rel = dev.supported_relative_axes().is_some();
        let has_abs = dev.supported_absolute_axes().is_some();
        if !has_keys && !has_rel && !has_abs {
            continue;
        }
        // Set O_NONBLOCK so one thread polls all devices cleanly with zero lockups
        let fd = dev.as_raw_fd();
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            if flags >= 0 {
                libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
        }
        let name = dev.name().unwrap_or("").to_string();
        let vendor = dev.input_id().vendor();
        let sony_gamepad = is_sony_gamepad(&name, vendor);

        let mut abs_caps = HashMap::new();
        if let Ok(state) = dev.get_abs_state() {
            for (idx, info) in state.iter().enumerate() {
                if info.minimum != 0 || info.maximum != 0 {
                    abs_caps.insert(idx as u16, (info.minimum, info.maximum));
                }
            }
        }
        let bt_xbox_triggers = (abs_caps.contains_key(&AbsoluteAxisType::ABS_BRAKE.0)
            || abs_caps.contains_key(&AbsoluteAxisType::ABS_GAS.0))
            && !abs_caps.contains_key(&AbsoluteAxisType::ABS_RX.0)
            && !abs_caps.contains_key(&AbsoluteAxisType::ABS_RY.0);

        out.push(OpenedDevice {
            path: p.to_string_lossy().to_string(),
            device: dev,
            sony_gamepad,
            abs_caps,
            bt_xbox_triggers,
        });
    }
    out
}

pub fn spawn_evdev_reader(tx: Sender<PlatformEvent>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("et-evdev-passive".to_string())
        .spawn(move || {
            let mut devices = scan_devices();
            let mut rescan_ticks = 0u32;

            while !stop.load(Ordering::Relaxed) {
                rescan_ticks = rescan_ticks.wrapping_add(1);
                if rescan_ticks % 200 == 0 {
                    // Periodically pick up newly plugged keyboards/mice/controllers
                    let known: std::collections::HashSet<String> =
                        devices.iter().map(|d| d.path.clone()).collect();
                    for nd in scan_devices() {
                        if !known.contains(&nd.path) {
                            devices.push(nd);
                        }
                    }
                }

                let mut disconnected = Vec::new();
                for (idx, od) in devices.iter_mut().enumerate() {
                    match od.device.fetch_events() {
                        Ok(events) => {
                            for ev in events {
                                if let Some(pe) = decode_evdev_event(
                                    ev.kind(),
                                    ev.value(),
                                    &od.path,
                                    od.sony_gamepad,
                                    &od.abs_caps,
                                    od.bt_xbox_triggers,
                                ) {
                                    let _ = tx.send(pe);
                                }
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(_) => {
                            disconnected.push(idx);
                        }
                    }
                }
                for idx in disconnected.into_iter().rev() {
                    devices.remove(idx);
                }

                thread::sleep(Duration::from_millis(8));
            }
        })
        .ok();
}

fn decode_evdev_event(
    kind: InputEventKind,
    value: i32,
    source: &str,
    sony_gamepad: bool,
    abs_caps: &HashMap<u16, (i32, i32)>,
    bt_xbox_triggers: bool,
) -> Option<PlatformEvent> {
    match kind {
        InputEventKind::Key(key) => {
            let pressed = value != 0;
            // Function hotkeys (ignore auto-repeat value == 2)
            if let Some(hk) = match key {
                Key::KEY_F1 => Some("F1"),
                Key::KEY_F2 => Some("F2"),
                Key::KEY_F3 => Some("F3"),
                Key::KEY_F4 => Some("F4"),
                Key::KEY_F5 => Some("F5"),
                Key::KEY_F6 => Some("F6"),
                Key::KEY_F7 => Some("F7"),
                Key::KEY_F8 => Some("F8"),
                Key::KEY_F9 => Some("F9"),
                Key::KEY_F10 => Some("F10"),
                Key::KEY_F11 => Some("F11"),
                Key::KEY_F12 => Some("F12"),
                _ => None,
            } {
                if value == 2 {
                    return None;
                }
                return Some(PlatformEvent::Hotkey {
                    key: hk.to_string(),
                    pressed: value == 1,
                    source: source.to_string(),
                });
            }

            // Modifiers
            if let Some(m) = match key {
                Key::KEY_LEFTCTRL => Some("CTRL_L"),
                Key::KEY_RIGHTCTRL => Some("CTRL_R"),
                Key::KEY_LEFTALT => Some("ALT_L"),
                Key::KEY_RIGHTALT => Some("ALT_R"),
                Key::KEY_LEFTMETA => Some("META_L"),
                Key::KEY_RIGHTMETA => Some("META_R"),
                _ => None,
            } {
                return Some(PlatformEvent::Modifier {
                    name: m.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }

            // Mouse buttons
            if let Some(btn) = match key {
                Key::BTN_LEFT => Some("M1"),
                Key::BTN_RIGHT => Some("M2"),
                Key::BTN_MIDDLE => Some("M3"),
                Key::BTN_SIDE | Key::BTN_BACK => Some("M4"),
                Key::BTN_EXTRA | Key::BTN_FORWARD => Some("M5"),
                _ => None,
            } {
                return Some(PlatformEvent::MouseButton {
                    name: btn.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }

            // Numpad blind grid (keydown only)
            if let Some(kp) = match key {
                Key::KEY_KP0 => Some("KP0"),
                Key::KEY_KP1 => Some("KP1"),
                Key::KEY_KP2 => Some("KP2"),
                Key::KEY_KP3 => Some("KP3"),
                Key::KEY_KP4 => Some("KP4"),
                Key::KEY_KP5 => Some("KP5"),
                Key::KEY_KP6 => Some("KP6"),
                Key::KEY_KP7 => Some("KP7"),
                Key::KEY_KP8 => Some("KP8"),
                Key::KEY_KP9 => Some("KP9"),
                Key::KEY_KPDOT => Some("KPDOT"),
                Key::KEY_KPENTER => Some("KPENTER"),
                _ => None,
            } {
                return (value == 1).then(|| PlatformEvent::Numpad {
                    key: kp.to_string(),
                });
            }

            // Gamepad buttons (Sony positional vs xpad)
            if key == Key::BTN_NORTH {
                return Some(PlatformEvent::GamepadButton {
                    name: if sony_gamepad { "NORTH" } else { "WEST" }.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }
            if key == Key::BTN_WEST {
                return Some(PlatformEvent::GamepadButton {
                    name: if sony_gamepad { "WEST" } else { "NORTH" }.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }
            if let Some(gp) = match key {
                Key::BTN_SOUTH => Some("SOUTH"),
                Key::BTN_EAST => Some("EAST"),
                Key::BTN_TL => Some("LB"),
                Key::BTN_TR => Some("RB"),
                Key::BTN_TL2 => Some("LT"),
                Key::BTN_TR2 => Some("RT"),
                Key::BTN_SELECT | Key::KEY_BACK => Some("BACK"),
                Key::BTN_START => Some("START"),
                Key::BTN_THUMBL => Some("L3"),
                Key::BTN_THUMBR => Some("R3"),
                Key::BTN_DPAD_UP => Some("DPAD_UP"),
                Key::BTN_DPAD_DOWN => Some("DPAD_DOWN"),
                Key::BTN_DPAD_LEFT => Some("DPAD_LEFT"),
                Key::BTN_DPAD_RIGHT => Some("DPAD_RIGHT"),
                _ => None,
            } {
                return Some(PlatformEvent::GamepadButton {
                    name: gp.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }

            // Standard KBM + extra bindable & picker keys
            if let Some(k) = match key {
                Key::KEY_Q => Some("Q"),
                Key::KEY_W => Some("W"),
                Key::KEY_E => Some("E"),
                Key::KEY_R => Some("R"),
                Key::KEY_T => Some("T"),
                Key::KEY_Y => Some("Y"),
                Key::KEY_U => Some("U"),
                Key::KEY_I => Some("I"),
                Key::KEY_O => Some("O"),
                Key::KEY_P => Some("P"),
                Key::KEY_A => Some("A"),
                Key::KEY_S => Some("S"),
                Key::KEY_D => Some("D"),
                Key::KEY_F => Some("F"),
                Key::KEY_G => Some("G"),
                Key::KEY_H => Some("H"),
                Key::KEY_J => Some("J"),
                Key::KEY_K => Some("K"),
                Key::KEY_L => Some("L"),
                Key::KEY_Z => Some("Z"),
                Key::KEY_X => Some("X"),
                Key::KEY_C => Some("C"),
                Key::KEY_V => Some("V"),
                Key::KEY_B => Some("B"),
                Key::KEY_N => Some("N"),
                Key::KEY_M => Some("M"),
                Key::KEY_SPACE => Some("SPACE"),
                Key::KEY_LEFTSHIFT => Some("SHIFT_L"),
                Key::KEY_RIGHTSHIFT => Some("SHIFT_R"),
                Key::KEY_TAB => Some("TAB"),
                Key::KEY_CAPSLOCK => Some("CAPS"),
                Key::KEY_0 => Some("0"),
                Key::KEY_1 => Some("1"),
                Key::KEY_2 => Some("2"),
                Key::KEY_3 => Some("3"),
                Key::KEY_4 => Some("4"),
                Key::KEY_5 => Some("5"),
                Key::KEY_6 => Some("6"),
                Key::KEY_7 => Some("7"),
                Key::KEY_8 => Some("8"),
                Key::KEY_9 => Some("9"),
                _ => None,
            } {
                return Some(PlatformEvent::Key {
                    name: k.to_string(),
                    pressed,
                    source: source.to_string(),
                });
            }

            // Picker control keys + extra bindable navigation/numpad-op/punctuation hotkeys
            if let Some(pk) = match key {
                Key::KEY_BACKSPACE => Some("BACKSPACE"),
                Key::KEY_ENTER => Some("ENTER"),
                Key::KEY_ESC => Some("ESC"),
                _ => None,
            } {
                return (value == 1).then(|| PlatformEvent::PickerKey {
                    key: pk.to_string(),
                });
            }

            if let Some(extra) = match key {
                Key::KEY_INSERT => Some("INSERT"),
                Key::KEY_DELETE => Some("DELETE"),
                Key::KEY_HOME => Some("HOME"),
                Key::KEY_END => Some("END"),
                Key::KEY_PAGEUP => Some("PGUP"),
                Key::KEY_PAGEDOWN => Some("PGDN"),
                Key::KEY_UP => Some("UP"),
                Key::KEY_DOWN => Some("DOWN"),
                Key::KEY_LEFT => Some("LEFT"),
                Key::KEY_RIGHT => Some("RIGHT"),
                Key::KEY_KPPLUS => Some("KPPLUS"),
                Key::KEY_KPMINUS => Some("KPMINUS"),
                Key::KEY_KPASTERISK => Some("KPMULT"),
                Key::KEY_KPSLASH => Some("KPDIV"),
                Key::KEY_PAUSE => Some("PAUSE"),
                Key::KEY_SCROLLLOCK => Some("SCROLLLOCK"),
                Key::KEY_SYSRQ => Some("PRINT"),
                Key::KEY_MINUS => Some("-"),
                Key::KEY_EQUAL => Some("="),
                Key::KEY_LEFTBRACE => Some("["),
                Key::KEY_RIGHTBRACE => Some("]"),
                Key::KEY_SEMICOLON => Some(";"),
                Key::KEY_APOSTROPHE => Some("'"),
                Key::KEY_COMMA => Some(","),
                Key::KEY_DOT => Some("."),
                Key::KEY_SLASH => Some("/"),
                Key::KEY_BACKSLASH => Some("\\"),
                Key::KEY_GRAVE => Some("`"),
                _ => None,
            } {
                if value == 2 {
                    return None;
                }
                return Some(PlatformEvent::Hotkey {
                    key: extra.to_string(),
                    pressed: value == 1,
                    source: source.to_string(),
                });
            }

            None
        }
        InputEventKind::RelAxis(axis) => match axis {
            RelativeAxisType::REL_X => Some(PlatformEvent::MouseMotion {
                dx: value as f64,
                dy: 0.0,
            }),
            RelativeAxisType::REL_Y => Some(PlatformEvent::MouseMotion {
                dx: 0.0,
                dy: value as f64,
            }),
            RelativeAxisType::REL_WHEEL | RelativeAxisType::REL_HWHEEL => {
                if value > 0 {
                    Some(PlatformEvent::MouseScroll { direction: 1 })
                } else if value < 0 {
                    Some(PlatformEvent::MouseScroll { direction: -1 })
                } else {
                    None
                }
            }
            _ => None,
        },
        InputEventKind::AbsAxis(axis) => match axis {
            AbsoluteAxisType::ABS_HAT0X => Some(PlatformEvent::GamepadHat {
                axis: "X",
                value: value.signum(),
                source: source.to_string(),
            }),
            AbsoluteAxisType::ABS_HAT0Y => Some(PlatformEvent::GamepadHat {
                axis: "Y",
                value: value.signum(),
                source: source.to_string(),
            }),
            AbsoluteAxisType::ABS_X => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((-32768, 32767));
                Some(PlatformEvent::GamepadAxis {
                    axis: "LX",
                    value: normalize_abs_axis(value, lo, hi, false),
                })
            }
            AbsoluteAxisType::ABS_Y => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((-32768, 32767));
                Some(PlatformEvent::GamepadAxis {
                    axis: "LY",
                    value: normalize_abs_axis(value, lo, hi, false),
                })
            }
            AbsoluteAxisType::ABS_RX => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((-32768, 32767));
                Some(PlatformEvent::GamepadAxis {
                    axis: "RX",
                    value: normalize_abs_axis(value, lo, hi, false),
                })
            }
            AbsoluteAxisType::ABS_RY => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((-32768, 32767));
                Some(PlatformEvent::GamepadAxis {
                    axis: "RY",
                    value: normalize_abs_axis(value, lo, hi, false),
                })
            }
            AbsoluteAxisType::ABS_BRAKE => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 1023));
                Some(PlatformEvent::GamepadAxis {
                    axis: "LT",
                    value: normalize_abs_axis(value, lo, hi, true),
                })
            }
            AbsoluteAxisType::ABS_GAS => {
                let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 1023));
                Some(PlatformEvent::GamepadAxis {
                    axis: "RT",
                    value: normalize_abs_axis(value, lo, hi, true),
                })
            }
            AbsoluteAxisType::ABS_Z => {
                if bt_xbox_triggers {
                    let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 65535));
                    Some(PlatformEvent::GamepadAxis {
                        axis: "RX",
                        value: normalize_abs_axis(value, lo, hi, false),
                    })
                } else {
                    let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 255));
                    Some(PlatformEvent::GamepadAxis {
                        axis: "LT",
                        value: normalize_abs_axis(value, lo, hi, true),
                    })
                }
            }
            AbsoluteAxisType::ABS_RZ => {
                if bt_xbox_triggers {
                    let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 65535));
                    Some(PlatformEvent::GamepadAxis {
                        axis: "RY",
                        value: normalize_abs_axis(value, lo, hi, false),
                    })
                } else {
                    let (lo, hi) = abs_caps.get(&axis.0).copied().unwrap_or((0, 255));
                    Some(PlatformEvent::GamepadAxis {
                        axis: "RT",
                        value: normalize_abs_axis(value, lo, hi, true),
                    })
                }
            }
            _ => None,
        },
        _ => None,
    }
}
