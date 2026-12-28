from __future__ import annotations

from evdev import ecodes

KEY_ACTIONS = {
    ecodes.KEY_Q: "Q",
    ecodes.KEY_W: "W",
    ecodes.KEY_E: "E",
    ecodes.KEY_R: "R",
    ecodes.KEY_A: "A",
    ecodes.KEY_S: "S",
    ecodes.KEY_D: "D",
    ecodes.KEY_F: "F",
    ecodes.KEY_SPACE: "SPACE",
    ecodes.KEY_LEFTSHIFT: "SHIFT_L",
    ecodes.KEY_RIGHTSHIFT: "SHIFT_R",
    ecodes.KEY_1: "1",
    ecodes.KEY_2: "2",
    ecodes.KEY_3: "3",
    ecodes.KEY_4: "4",
    ecodes.KEY_5: "5",
}

HOTKEY_ACTIONS = {
    ecodes.KEY_F1: "F1",
    ecodes.KEY_F2: "F2",
    ecodes.KEY_F3: "F3",
    ecodes.KEY_F4: "F4",
    ecodes.KEY_F5: "F5",
    ecodes.KEY_F6: "F6",
    ecodes.KEY_F7: "F7",
    ecodes.KEY_F8: "F8",
    ecodes.KEY_F9: "F9",
    ecodes.KEY_F10: "F10",
    ecodes.KEY_F11: "F11",
    ecodes.KEY_F12: "F12",
}

MODIFIER_ACTIONS = {
    ecodes.KEY_LEFTCTRL: "CTRL_L",
    ecodes.KEY_RIGHTCTRL: "CTRL_R",
    ecodes.KEY_LEFTALT: "ALT_L",
    ecodes.KEY_RIGHTALT: "ALT_R",
    ecodes.KEY_LEFTMETA: "META_L",
    ecodes.KEY_RIGHTMETA: "META_R",
}

BUTTON_ACTIONS = {
    ecodes.BTN_LEFT: "M1",
    ecodes.BTN_RIGHT: "M2",
    ecodes.BTN_MIDDLE: "M3",
    ecodes.BTN_SIDE: "M4",
    ecodes.BTN_BACK: "M4",
    ecodes.BTN_EXTRA: "M5",
    ecodes.BTN_FORWARD: "M5",
    ecodes.BTN_TASK: "M6",
}

NUMPAD_ACTIONS = {
    ecodes.KEY_KP0: "KP0",
    ecodes.KEY_KP1: "KP1",
    ecodes.KEY_KP2: "KP2",
    ecodes.KEY_KP3: "KP3",
    ecodes.KEY_KP4: "KP4",
    ecodes.KEY_KP5: "KP5",
    ecodes.KEY_KP6: "KP6",
    ecodes.KEY_KP7: "KP7",
    ecodes.KEY_KP8: "KP8",
    ecodes.KEY_KP9: "KP9",
    ecodes.KEY_KPDOT: "KPDOT",
    ecodes.KEY_KPENTER: "KPENTER",
    ecodes.KEY_KPPLUS: "KPPLUS",
    ecodes.KEY_KPMINUS: "KPMINUS",
}

PICKER_KEY_ACTIONS = {
    ecodes.KEY_B: "B",
    ecodes.KEY_C: "C",
    ecodes.KEY_G: "G",
    ecodes.KEY_H: "H",
    ecodes.KEY_I: "I",
    ecodes.KEY_J: "J",
    ecodes.KEY_K: "K",
    ecodes.KEY_L: "L",
    ecodes.KEY_M: "M",
    ecodes.KEY_N: "N",
    ecodes.KEY_O: "O",
    ecodes.KEY_P: "P",
    ecodes.KEY_T: "T",
    ecodes.KEY_U: "U",
    ecodes.KEY_V: "V",
    ecodes.KEY_X: "X",
    ecodes.KEY_Y: "Y",
    ecodes.KEY_Z: "Z",
    ecodes.KEY_BACKSPACE: "BACKSPACE",
    ecodes.KEY_ENTER: "ENTER",
    ecodes.KEY_ESC: "ESC",
}


EXTRA_KEY_ACTIONS = {
    ecodes.KEY_B: "B",
    ecodes.KEY_C: "C",
    ecodes.KEY_G: "G",
    ecodes.KEY_H: "H",
    ecodes.KEY_I: "I",
    ecodes.KEY_J: "J",
    ecodes.KEY_K: "K",
    ecodes.KEY_L: "L",
    ecodes.KEY_M: "M",
    ecodes.KEY_N: "N",
    ecodes.KEY_O: "O",
    ecodes.KEY_P: "P",
    ecodes.KEY_T: "T",
    ecodes.KEY_U: "U",
    ecodes.KEY_V: "V",
    ecodes.KEY_X: "X",
    ecodes.KEY_Y: "Y",
    ecodes.KEY_Z: "Z",
    ecodes.KEY_0: "0",
    ecodes.KEY_6: "6",
    ecodes.KEY_7: "7",
    ecodes.KEY_8: "8",
    ecodes.KEY_9: "9",
    ecodes.KEY_TAB: "TAB",
    ecodes.KEY_CAPSLOCK: "CAPS",
}


GAMEPAD_KEY_ACTIONS = {
    ecodes.BTN_SOUTH: "SOUTH",
    ecodes.BTN_EAST: "EAST",
    ecodes.BTN_TL: "LB",
    ecodes.BTN_TR: "RB",
    ecodes.BTN_TL2: "LT",
    ecodes.BTN_TR2: "RT",
    ecodes.BTN_SELECT: "BACK",
    ecodes.KEY_BACK: "BACK",
    ecodes.BTN_START: "START",
    ecodes.BTN_THUMBL: "L3",
    ecodes.BTN_THUMBR: "R3",
    ecodes.BTN_DPAD_UP: "DPAD_UP",
    ecodes.BTN_DPAD_DOWN: "DPAD_DOWN",
    ecodes.BTN_DPAD_LEFT: "DPAD_LEFT",
    ecodes.BTN_DPAD_RIGHT: "DPAD_RIGHT",
}


def is_sony_gamepad(name: str = "", vendor_id: int = 0) -> bool:
    """Return True for Sony PlayStation controllers using Linux's positional BTN_NORTH/BTN_WEST mapping."""
    if int(vendor_id or 0) == 0x054C:
        return True
    low = (name or "").lower()
    return any(tok in low for tok in ("sony", "dualsense", "dualshock", "playstation", "wireless controller"))


def normalize_abs_axis(value: int, min_val: int, max_val: int, *, trigger: bool = False) -> float:
    span = float(max_val - min_val)
    if span <= 0.0:
        return 0.0
    if trigger:
        return max(0.0, min(1.0, (float(value) - float(min_val)) / span))
    mid = (float(min_val) + float(max_val)) / 2.0
    half = span / 2.0
    if half <= 0.0:
        return 0.0
    return max(-1.0, min(1.0, (float(value) - mid) / half))


def decode_event(
    event,
    extra_keys: frozenset[str] | None = None,
    *,
    abs_caps: dict[int, tuple[int, int]] | None = None,
    gamepad_sony: bool = False,
) -> tuple | None:
    """Translate one evdev event into a small renderer-independent action."""
    if event.type == ecodes.EV_KEY:
        name = KEY_ACTIONS.get(event.code)
        if name is not None:
            return ("key", name, event.value != 0)
        if extra_keys:
            extra_name = EXTRA_KEY_ACTIONS.get(event.code)
            if extra_name is not None and extra_name in extra_keys:
                return ("key", extra_name, event.value != 0)
        hotkey = HOTKEY_ACTIONS.get(event.code)
        if hotkey is not None:
            if event.value == 2:
                return None
            return ("hotkey", hotkey, event.value == 1)
        modifier = MODIFIER_ACTIONS.get(event.code)
        if modifier is not None:
            return ("mod", modifier, event.value != 0)
        name = BUTTON_ACTIONS.get(event.code)
        if name is not None:
            return ("button", name, event.value != 0)
        # Linux kernel xpad/Steam maps BTN_X(0x133)->WEST and BTN_Y(0x134)->NORTH,
        # whereas hid-playstation follows positional BTN_NORTH(0x133)->NORTH / BTN_WEST(0x134)->WEST.
        if event.code == ecodes.BTN_NORTH:
            return ("gp_btn", "NORTH" if gamepad_sony else "WEST", event.value != 0)
        if event.code == ecodes.BTN_WEST:
            return ("gp_btn", "WEST" if gamepad_sony else "NORTH", event.value != 0)
        gp_name = GAMEPAD_KEY_ACTIONS.get(event.code)
        if gp_name is not None:
            return ("gp_btn", gp_name, event.value != 0)
        numpad = NUMPAD_ACTIONS.get(event.code)
        if numpad is not None:
            return ("numpad", numpad) if event.value == 1 else None
        picker = PICKER_KEY_ACTIONS.get(event.code)
        if picker is not None:
            return ("picker_key", picker) if event.value == 1 else None
        return None

    if event.type == ecodes.EV_REL:
        if event.code == ecodes.REL_X:
            return ("motion", event.value, 0)
        if event.code == ecodes.REL_Y:
            return ("motion", 0, event.value)
        if event.code in (ecodes.REL_WHEEL, ecodes.REL_HWHEEL):
            if event.value > 0:
                return ("scroll", 1)
            if event.value < 0:
                return ("scroll", -1)
        return None

    if event.type == ecodes.EV_ABS:
        if event.code == ecodes.ABS_HAT0X:
            val = -1 if event.value < 0 else (1 if event.value > 0 else 0)
            return ("gp_hat", "X", val)
        if event.code == ecodes.ABS_HAT0Y:
            val = -1 if event.value < 0 else (1 if event.value > 0 else 0)
            return ("gp_hat", "Y", val)

        caps = abs_caps or {}
        # Bluetooth Xbox HID exposes triggers as ABS_BRAKE/ABS_GAS and right stick as ABS_Z/ABS_RZ.
        bt_xbox_triggers = (ecodes.ABS_BRAKE in caps or ecodes.ABS_GAS in caps) and (
            ecodes.ABS_RX not in caps and ecodes.ABS_RY not in caps
        )
        if event.code == ecodes.ABS_X:
            lo, hi = caps.get(ecodes.ABS_X, (-32768, 32767))
            return ("gp_axis", "LX", normalize_abs_axis(event.value, lo, hi))
        if event.code == ecodes.ABS_Y:
            lo, hi = caps.get(ecodes.ABS_Y, (-32768, 32767))
            return ("gp_axis", "LY", normalize_abs_axis(event.value, lo, hi))
        if event.code == ecodes.ABS_RX:
            lo, hi = caps.get(ecodes.ABS_RX, (-32768, 32767))
            return ("gp_axis", "RX", normalize_abs_axis(event.value, lo, hi))
        if event.code == ecodes.ABS_RY:
            lo, hi = caps.get(ecodes.ABS_RY, (-32768, 32767))
            return ("gp_axis", "RY", normalize_abs_axis(event.value, lo, hi))
        if event.code == ecodes.ABS_BRAKE:
            lo, hi = caps.get(ecodes.ABS_BRAKE, (0, 1023))
            return ("gp_axis", "LT", normalize_abs_axis(event.value, lo, hi, trigger=True))
        if event.code == ecodes.ABS_GAS:
            lo, hi = caps.get(ecodes.ABS_GAS, (0, 1023))
            return ("gp_axis", "RT", normalize_abs_axis(event.value, lo, hi, trigger=True))
        if event.code == ecodes.ABS_Z:
            if bt_xbox_triggers:
                lo, hi = caps.get(ecodes.ABS_Z, (0, 65535))
                return ("gp_axis", "RX", normalize_abs_axis(event.value, lo, hi))
            lo, hi = caps.get(ecodes.ABS_Z, (0, 255))
            return ("gp_axis", "LT", normalize_abs_axis(event.value, lo, hi, trigger=True))
        if event.code == ecodes.ABS_RZ:
            if bt_xbox_triggers:
                lo, hi = caps.get(ecodes.ABS_RZ, (0, 65535))
                return ("gp_axis", "RY", normalize_abs_axis(event.value, lo, hi))
            lo, hi = caps.get(ecodes.ABS_RZ, (0, 255))
            return ("gp_axis", "RT", normalize_abs_axis(event.value, lo, hi, trigger=True))
        return None

    return None
