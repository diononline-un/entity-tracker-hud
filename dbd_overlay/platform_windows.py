from __future__ import annotations

import asyncio
import base64
import ctypes
import math
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from collections.abc import Callable
from dataclasses import dataclass
from datetime import datetime
from pathlib import Path

from .recorder import (
    AUTO_START_MODES,
    AutoRecordEngine,
    SteamOverlayTracker,
    default_state_dir,
)

# Win32 Raw Input constants (platform-neutral integers so decoding is unit-testable anywhere)
RI_KEY_MAKE = 0x00
RI_KEY_BREAK = 0x01
RI_KEY_E0 = 0x02

RI_MOUSE_LEFT_BUTTON_DOWN = 0x0001
RI_MOUSE_LEFT_BUTTON_UP = 0x0002
RI_MOUSE_RIGHT_BUTTON_DOWN = 0x0004
RI_MOUSE_RIGHT_BUTTON_UP = 0x0008
RI_MOUSE_MIDDLE_BUTTON_DOWN = 0x0010
RI_MOUSE_MIDDLE_BUTTON_UP = 0x0020
RI_MOUSE_BUTTON_4_DOWN = 0x0040
RI_MOUSE_BUTTON_4_UP = 0x0080
RI_MOUSE_BUTTON_5_DOWN = 0x0100
RI_MOUSE_BUTTON_5_UP = 0x0200
RI_MOUSE_WHEEL = 0x0400
MOUSE_MOVE_ABSOLUTE = 0x01

# Physical PS/2 Set 1 scan codes for the Numpad block (immune to NumLock state!)
_SCANCODE_NUMPAD: dict[int, str] = {
    0x52: "KP0",
    0x4F: "KP1",
    0x50: "KP2",
    0x51: "KP3",
    0x4B: "KP4",
    0x4C: "KP5",
    0x4D: "KP6",
    0x47: "KP7",
    0x48: "KP8",
    0x49: "KP9",
    0x53: "KPDOT",
    0x4E: "KPPLUS",
    0x4A: "KPMINUS",
}

_VK_NUMPAD: dict[int, str] = {
    0x60: "KP0",
    0x61: "KP1",
    0x62: "KP2",
    0x63: "KP3",
    0x64: "KP4",
    0x65: "KP5",
    0x66: "KP6",
    0x67: "KP7",
    0x68: "KP8",
    0x69: "KP9",
    0x6E: "KPDOT",
    0x6B: "KPPLUS",
    0x6D: "KPMINUS",
}

_VK_KEY_ACTIONS: dict[int, str] = {
    ord("Q"): "Q",
    ord("W"): "W",
    ord("E"): "E",
    ord("R"): "R",
    ord("A"): "A",
    ord("S"): "S",
    ord("D"): "D",
    ord("F"): "F",
    0x20: "SPACE",    # VK_SPACE
    0xA0: "SHIFT_L",  # VK_LSHIFT
    0xA1: "SHIFT_R",  # VK_RSHIFT
    ord("1"): "1",
    ord("2"): "2",
    ord("3"): "3",
    ord("4"): "4",
    ord("5"): "5",
}

_VK_HOTKEYS: dict[int, str] = {0x70 + idx: f"F{idx + 1}" for idx in range(12)}

_VK_MODIFIERS: dict[int, str] = {
    0xA2: "CTRL_L",
    0xA3: "CTRL_R",
    0x11: "CTRL_L",
    0xA4: "ALT_L",
    0xA5: "ALT_R",
    0x12: "ALT_L",
    0x5B: "META_L",
    0x5C: "META_R",
}

_VK_PICKER_KEYS: dict[int, str] = {
    **{ord(ch): ch for ch in "BCGHIJKLMNOPTVXYZU"},
    0x08: "BACKSPACE",  # VK_BACK
    0x0D: "ENTER",      # VK_RETURN (non-E0)
    0x1B: "ESC",        # VK_ESCAPE
}

_VK_EXTRA_KEY_ACTIONS: dict[int, str] = {
    **{ord(ch): ch for ch in "BCGHIJKLMNOPTVXYZU"},
    **{ord(d): d for d in "06789"},
    0x09: "TAB",        # VK_TAB
    0x14: "CAPS",       # VK_CAPITAL
}


@dataclass(frozen=True)
class WinMonitor:
    name: str
    x: int
    y: int
    width: int
    height: int
    primary: bool = False


def peak_to_dbfs(peak: float) -> float:
    if peak <= 1e-5:
        return -96.0
    return max(-96.0, 20.0 * math.log10(min(1.0, float(peak))))


def decode_win_raw_key(
    vkey: int,
    makecode: int,
    flags: int,
    extra_keys: frozenset[str] | None = None,
) -> tuple | None:
    """Decode Win32 RAWKEYBOARD fields into the same event tuples as Linux evdev."""
    pressed = not bool(flags & RI_KEY_BREAK)
    is_e0 = bool(flags & RI_KEY_E0)

    # Numpad Enter is scancode 0x1C with RI_KEY_E0 flag
    if makecode == 0x1C and is_e0:
        return ("numpad", "KPENTER") if pressed else None

    # Physical Numpad keys (non-extended scancodes 0x47..0x53 work regardless of NumLock)
    if not is_e0 and makecode in _SCANCODE_NUMPAD:
        return ("numpad", _SCANCODE_NUMPAD[makecode]) if pressed else None

    if vkey in _VK_NUMPAD:
        return ("numpad", _VK_NUMPAD[vkey]) if pressed else None

    # Distinguish Left vs Right Shift when generic VK_SHIFT (0x10) arrives
    if vkey == 0x10:
        shift_name = "SHIFT_R" if makecode == 0x36 else "SHIFT_L"
        return ("key", shift_name, pressed)

    if vkey in _VK_KEY_ACTIONS:
        return ("key", _VK_KEY_ACTIONS[vkey], pressed)

    if extra_keys:
        extra_name = _VK_EXTRA_KEY_ACTIONS.get(vkey)
        if extra_name is not None and extra_name in extra_keys:
            return ("key", extra_name, pressed)

    if vkey in _VK_HOTKEYS:
        return ("hotkey", _VK_HOTKEYS[vkey], pressed)

    if vkey in _VK_MODIFIERS:
        if vkey == 0x11 and is_e0:
            return ("mod", "CTRL_R", pressed)
        if vkey == 0x12 and is_e0:
            return ("mod", "ALT_R", pressed)
        return ("mod", _VK_MODIFIERS[vkey], pressed)

    if vkey in _VK_PICKER_KEYS:
        return ("picker_key", _VK_PICKER_KEYS[vkey]) if pressed else None

    return None


def decode_win_raw_mouse(
    button_flags: int,
    button_data: int,
    last_x: int,
    last_y: int,
    mouse_flags: int = 0,
) -> list[tuple]:
    """Decode Win32 RAWMOUSE fields into button/motion/scroll event tuples."""
    out: list[tuple] = []
    pairs = (
        (RI_MOUSE_LEFT_BUTTON_DOWN, ("button", "M1", True)),
        (RI_MOUSE_LEFT_BUTTON_UP, ("button", "M1", False)),
        (RI_MOUSE_RIGHT_BUTTON_DOWN, ("button", "M2", True)),
        (RI_MOUSE_RIGHT_BUTTON_UP, ("button", "M2", False)),
        (RI_MOUSE_MIDDLE_BUTTON_DOWN, ("button", "M3", True)),
        (RI_MOUSE_MIDDLE_BUTTON_UP, ("button", "M3", False)),
        (RI_MOUSE_BUTTON_4_DOWN, ("button", "M4", True)),
        (RI_MOUSE_BUTTON_4_UP, ("button", "M4", False)),
        (RI_MOUSE_BUTTON_5_DOWN, ("button", "M5", True)),
        (RI_MOUSE_BUTTON_5_UP, ("button", "M5", False)),
    )
    for mask, action in pairs:
        if button_flags & mask:
            out.append(action)

    if button_flags & RI_MOUSE_WHEEL:
        delta = ctypes.c_short(button_data & 0xFFFF).value
        if delta > 0:
            out.append(("scroll", 1))
        elif delta < 0:
            out.append(("scroll", -1))

    if not (mouse_flags & MOUSE_MOVE_ABSOLUTE):
        if last_x or last_y:
            out.append(("motion", int(last_x), int(last_y)))

    return out


XINPUT_BUTTON_MASKS: tuple[tuple[int, str], ...] = (
    (0x0001, "DPAD_UP"),
    (0x0002, "DPAD_DOWN"),
    (0x0004, "DPAD_LEFT"),
    (0x0008, "DPAD_RIGHT"),
    (0x0010, "START"),
    (0x0020, "BACK"),
    (0x0040, "L3"),
    (0x0080, "R3"),
    (0x0100, "LB"),
    (0x0200, "RB"),
    (0x1000, "SOUTH"),
    (0x2000, "EAST"),
    (0x4000, "WEST"),
    (0x8000, "NORTH"),
)


def decode_xinput_state(
    w_buttons: int,
    b_left_trigger: int,
    b_right_trigger: int,
    s_thumb_lx: int,
    s_thumb_ly: int,
    s_thumb_rx: int,
    s_thumb_ry: int,
) -> tuple[frozenset[str], dict[str, float]]:
    """Decode Win32 XINPUT_GAMEPAD fields into normalized button set and axis dict.

    XInput reports +Y as up on thumbsticks; negate Y so screen/HUD coordinates use +Y down.
    """
    buttons = frozenset(name for mask, name in XINPUT_BUTTON_MASKS if w_buttons & mask)

    def _stick(val: int) -> float:
        return max(-1.0, min(1.0, float(val) / 32767.0))

    axes = {
        "LX": _stick(s_thumb_lx),
        "LY": _stick(-s_thumb_ly),
        "RX": _stick(s_thumb_rx),
        "RY": _stick(-s_thumb_ry),
        "LT": max(0.0, min(1.0, float(b_left_trigger) / 255.0)),
        "RT": max(0.0, min(1.0, float(b_right_trigger) / 255.0)),
    }
    return buttons, axes


def decode_winmm_joy_state(
    dw_buttons: int,
    dw_pov: int,
    x_pos: int,
    y_pos: int,
    z_pos: int,
    r_pos: int,
    u_pos: int = 0,
    v_pos: int = 0,
    *,
    is_sony: bool = True,
) -> tuple[frozenset[str], dict[str, float]]:
    """Decode passive Win32 winmm joyGetPosEx state (DirectInput DualSense/DS4 fallback)."""
    btn_map = (
        (
            (0x0001, "WEST"),
            (0x0002, "SOUTH"),
            (0x0004, "EAST"),
            (0x0008, "NORTH"),
            (0x0010, "LB"),
            (0x0020, "RB"),
            (0x0040, "LT"),
            (0x0080, "RT"),
            (0x0100, "BACK"),
            (0x0200, "START"),
            (0x0400, "L3"),
            (0x0800, "R3"),
        )
        if is_sony
        else (
            (0x0001, "SOUTH"),
            (0x0002, "EAST"),
            (0x0004, "WEST"),
            (0x0008, "NORTH"),
            (0x0010, "LB"),
            (0x0020, "RB"),
            (0x0040, "BACK"),
            (0x0080, "START"),
            (0x0100, "L3"),
            (0x0200, "R3"),
        )
    )
    pressed = {name for mask, name in btn_map if dw_buttons & mask}

    if 0 <= dw_pov < 36000:
        if dw_pov in (31500, 0, 4500) or dw_pov <= 4500 or dw_pov >= 31500:
            pressed.add("DPAD_UP")
        if 4500 <= dw_pov <= 13500:
            pressed.add("DPAD_RIGHT")
        if 13500 <= dw_pov <= 22500:
            pressed.add("DPAD_DOWN")
        if 22500 <= dw_pov <= 31500:
            pressed.add("DPAD_LEFT")

    def _norm(val: int) -> float:
        return max(-1.0, min(1.0, (float(val) - 32767.5) / 32767.5))

    lt_val = max(0.0, min(1.0, float(u_pos) / 65535.0)) if is_sony else 0.0
    rt_val = max(0.0, min(1.0, float(v_pos) / 65535.0)) if is_sony else 0.0
    if "LT" in pressed and lt_val < 0.1:
        lt_val = 1.0
    if "RT" in pressed and rt_val < 0.1:
        rt_val = 1.0

    axes = {
        "LX": _norm(x_pos),
        "LY": _norm(y_pos),
        "RX": _norm(z_pos),
        "RY": _norm(r_pos),
        "LT": lt_val,
        "RT": rt_val,
    }
    return frozenset(pressed), axes


_DPI_ENABLED = False
_WIN32_PROTOTYPES_READY = False


def configure_win32_prototypes() -> None:
    """Declare explicit 64-bit safe argtypes/restype on shared Win32 DLL functions.

    Without explicit prototypes, ctypes defaults arguments and return values to 32-bit
    c_int, which truncates 64-bit HWND/HANDLE/HINSTANCE values and raises OverflowError
    when 64-bit HRAWINPUT/LPARAM handles arrive inside WNDPROC on Windows x64.
    """
    global _WIN32_PROTOTYPES_READY
    if _WIN32_PROTOTYPES_READY or sys.platform != "win32":
        return
    from ctypes import wintypes

    LRESULT = ctypes.c_ssize_t
    user32 = ctypes.windll.user32
    gdi32 = ctypes.windll.gdi32
    kernel32 = ctypes.windll.kernel32
    shell32 = ctypes.windll.shell32

    user32.DefWindowProcW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user32.DefWindowProcW.restype = LRESULT

    user32.GetRawInputData.argtypes = [
        wintypes.LPARAM,
        wintypes.UINT,
        ctypes.c_void_p,
        ctypes.POINTER(wintypes.UINT),
        wintypes.UINT,
    ]
    user32.GetRawInputData.restype = wintypes.UINT

    user32.RegisterRawInputDevices.argtypes = [ctypes.c_void_p, wintypes.UINT, wintypes.UINT]
    user32.RegisterRawInputDevices.restype = wintypes.BOOL

    user32.RegisterClassExW.argtypes = [ctypes.c_void_p]
    user32.RegisterClassExW.restype = wintypes.ATOM

    user32.CreateWindowExW.argtypes = [
        wintypes.DWORD,
        wintypes.LPCWSTR,
        wintypes.LPCWSTR,
        wintypes.DWORD,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        wintypes.HWND,
        wintypes.HMENU,
        wintypes.HINSTANCE,
        wintypes.LPVOID,
    ]
    user32.CreateWindowExW.restype = wintypes.HWND

    user32.DestroyWindow.argtypes = [wintypes.HWND]
    user32.DestroyWindow.restype = wintypes.BOOL

    user32.ShowWindow.argtypes = [wintypes.HWND, ctypes.c_int]
    user32.ShowWindow.restype = wintypes.BOOL

    user32.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
    user32.GetWindowLongW.restype = wintypes.LONG

    user32.SetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int, wintypes.LONG]
    user32.SetWindowLongW.restype = wintypes.LONG

    user32.SetWindowPos.argtypes = [
        wintypes.HWND,
        wintypes.HWND,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        wintypes.UINT,
    ]
    user32.SetWindowPos.restype = wintypes.BOOL

    user32.UpdateLayeredWindow.argtypes = [
        wintypes.HWND,
        wintypes.HDC,
        ctypes.c_void_p,
        ctypes.c_void_p,
        wintypes.HDC,
        ctypes.c_void_p,
        wintypes.COLORREF,
        ctypes.c_void_p,
        wintypes.DWORD,
    ]
    user32.UpdateLayeredWindow.restype = wintypes.BOOL

    user32.GetDC.argtypes = [wintypes.HWND]
    user32.GetDC.restype = wintypes.HDC

    user32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
    user32.ReleaseDC.restype = ctypes.c_int

    user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user32.PostMessageW.restype = wintypes.BOOL

    user32.PostQuitMessage.argtypes = [ctypes.c_int]
    user32.PostQuitMessage.restype = None

    user32.GetMessageW.argtypes = [ctypes.c_void_p, wintypes.HWND, wintypes.UINT, wintypes.UINT]
    user32.GetMessageW.restype = wintypes.BOOL

    user32.TranslateMessage.argtypes = [ctypes.c_void_p]
    user32.TranslateMessage.restype = wintypes.BOOL

    user32.DispatchMessageW.argtypes = [ctypes.c_void_p]
    user32.DispatchMessageW.restype = LRESULT

    user32.GetForegroundWindow.argtypes = []
    user32.GetForegroundWindow.restype = wintypes.HWND

    user32.SetForegroundWindow.argtypes = [wintypes.HWND]
    user32.SetForegroundWindow.restype = wintypes.BOOL

    user32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
    user32.GetWindowTextW.restype = ctypes.c_int

    user32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
    user32.GetWindowThreadProcessId.restype = wintypes.DWORD

    user32.GetCursorInfo.argtypes = [ctypes.c_void_p]
    user32.GetCursorInfo.restype = wintypes.BOOL

    user32.GetCursorPos.argtypes = [ctypes.c_void_p]
    user32.GetCursorPos.restype = wintypes.BOOL

    user32.GetMonitorInfoW.argtypes = [wintypes.HMONITOR, ctypes.c_void_p]
    user32.GetMonitorInfoW.restype = wintypes.BOOL

    user32.GetSystemMetrics.argtypes = [ctypes.c_int]
    user32.GetSystemMetrics.restype = ctypes.c_int

    user32.CreatePopupMenu.argtypes = []
    user32.CreatePopupMenu.restype = wintypes.HMENU

    user32.AppendMenuW.argtypes = [wintypes.HMENU, wintypes.UINT, ctypes.c_size_t, wintypes.LPCWSTR]
    user32.AppendMenuW.restype = wintypes.BOOL

    user32.SetMenuDefaultItem.argtypes = [wintypes.HMENU, wintypes.UINT, wintypes.UINT]
    user32.SetMenuDefaultItem.restype = wintypes.BOOL

    user32.TrackPopupMenu.argtypes = [
        wintypes.HMENU,
        wintypes.UINT,
        ctypes.c_int,
        ctypes.c_int,
        ctypes.c_int,
        wintypes.HWND,
        ctypes.c_void_p,
    ]
    user32.TrackPopupMenu.restype = wintypes.BOOL

    user32.DestroyMenu.argtypes = [wintypes.HMENU]
    user32.DestroyMenu.restype = wintypes.BOOL

    user32.LoadImageW.argtypes = [
        wintypes.HINSTANCE,
        wintypes.LPCWSTR,
        wintypes.UINT,
        ctypes.c_int,
        ctypes.c_int,
        wintypes.UINT,
    ]
    user32.LoadImageW.restype = wintypes.HANDLE

    user32.LoadIconW.argtypes = [wintypes.HINSTANCE, ctypes.c_void_p]
    user32.LoadIconW.restype = wintypes.HICON

    user32.DestroyIcon.argtypes = [wintypes.HICON]
    user32.DestroyIcon.restype = wintypes.BOOL

    gdi32.CreateCompatibleDC.argtypes = [wintypes.HDC]
    gdi32.CreateCompatibleDC.restype = wintypes.HDC

    gdi32.DeleteDC.argtypes = [wintypes.HDC]
    gdi32.DeleteDC.restype = wintypes.BOOL

    gdi32.CreateDIBSection.argtypes = [
        wintypes.HDC,
        ctypes.c_void_p,
        wintypes.UINT,
        ctypes.POINTER(ctypes.c_void_p),
        wintypes.HANDLE,
        wintypes.DWORD,
    ]
    gdi32.CreateDIBSection.restype = wintypes.HBITMAP

    gdi32.SelectObject.argtypes = [wintypes.HDC, wintypes.HGDIOBJ]
    gdi32.SelectObject.restype = wintypes.HGDIOBJ

    gdi32.DeleteObject.argtypes = [wintypes.HGDIOBJ]
    gdi32.DeleteObject.restype = wintypes.BOOL

    kernel32.GetModuleHandleW.argtypes = [wintypes.LPCWSTR]
    kernel32.GetModuleHandleW.restype = wintypes.HMODULE

    kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
    kernel32.OpenProcess.restype = wintypes.HANDLE

    kernel32.QueryFullProcessImageNameW.argtypes = [
        wintypes.HANDLE,
        wintypes.DWORD,
        wintypes.LPWSTR,
        ctypes.POINTER(wintypes.DWORD),
    ]
    kernel32.QueryFullProcessImageNameW.restype = wintypes.BOOL

    kernel32.CloseHandle.argtypes = [wintypes.HANDLE]
    kernel32.CloseHandle.restype = wintypes.BOOL

    shell32.Shell_NotifyIconW.argtypes = [wintypes.DWORD, ctypes.c_void_p]
    shell32.Shell_NotifyIconW.restype = wintypes.BOOL

    _WIN32_PROTOTYPES_READY = True


def enable_dpi_awareness() -> bool:
    """Opt into Per-Monitor DPI Awareness v2 so overlays, monitors, and OCR match physical pixels."""
    global _DPI_ENABLED
    if _DPI_ENABLED or sys.platform != "win32":
        return _DPI_ENABLED
    configure_win32_prototypes()
    try:
        user32 = ctypes.windll.user32
        # DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2 = -4
        user32.SetProcessDpiAwarenessContext.argtypes = [ctypes.c_void_p]
        user32.SetProcessDpiAwarenessContext.restype = ctypes.c_bool
        if user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4)):
            _DPI_ENABLED = True
            return True
    except Exception:
        pass
    try:
        shcore = ctypes.windll.shcore
        if shcore.SetProcessDpiAwareness(2) == 0:  # PROCESS_PER_MONITOR_DPI_AWARE
            _DPI_ENABLED = True
            return True
    except Exception:
        pass
    try:
        ctypes.windll.user32.SetProcessDPIAware()
        _DPI_ENABLED = True
        return True
    except Exception:
        return False


def get_cursor_state() -> tuple[bool, int, int]:
    """Return (cursor_visible, x, y) in physical screen coordinates on Windows."""
    if sys.platform != "win32":
        return (False, 0, 0)
    try:
        configure_win32_prototypes()
        from ctypes import wintypes

        class POINT(ctypes.Structure):
            _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG)]

        class CURSORINFO(ctypes.Structure):
            _fields_ = [
                ("cbSize", wintypes.DWORD),
                ("flags", wintypes.DWORD),
                ("hCursor", wintypes.HANDLE),
                ("ptScreenPos", POINT),
            ]

        ci = CURSORINFO()
        ci.cbSize = ctypes.sizeof(CURSORINFO)
        if ctypes.windll.user32.GetCursorInfo(ctypes.byref(ci)):
            visible = bool(ci.flags & 0x00000001)  # CURSOR_SHOWING
            return (visible, int(ci.ptScreenPos.x), int(ci.ptScreenPos.y))
    except Exception:
        pass
    return (False, 0, 0)


def list_monitors() -> list[WinMonitor]:
    if sys.platform != "win32":
        return [WinMonitor("DISPLAY1", 0, 0, 1920, 1080, True)]

    enable_dpi_awareness()
    configure_win32_prototypes()
    from ctypes import wintypes

    user32 = ctypes.windll.user32

    class MONITORINFOEXW(ctypes.Structure):
        _fields_ = [
            ("cbSize", wintypes.DWORD),
            ("rcMonitor", wintypes.RECT),
            ("rcWork", wintypes.RECT),
            ("dwFlags", wintypes.DWORD),
            ("szDevice", wintypes.WCHAR * 32),
        ]

    monitors: list[WinMonitor] = []
    MONITORENUMPROC = ctypes.WINFUNCTYPE(
        wintypes.BOOL,
        wintypes.HMONITOR,
        wintypes.HDC,
        ctypes.POINTER(wintypes.RECT),
        wintypes.LPARAM,
    )

    def _cb(hmon, _hdc, _lprc, _lparam):
        info = MONITORINFOEXW()
        info.cbSize = ctypes.sizeof(MONITORINFOEXW)
        if user32.GetMonitorInfoW(hmon, ctypes.byref(info)):
            r = info.rcMonitor
            raw_name = info.szDevice.replace("\\\\.\\", "").strip() or f"DISPLAY{len(monitors) + 1}"
            monitors.append(
                WinMonitor(
                    name=raw_name,
                    x=int(r.left),
                    y=int(r.top),
                    width=max(1, int(r.right - r.left)),
                    height=max(1, int(r.bottom - r.top)),
                    primary=bool(info.dwFlags & 1),
                )
            )
        return True

    user32.EnumDisplayMonitors(None, None, MONITORENUMPROC(_cb), 0)
    if not monitors:
        sw = int(user32.GetSystemMetrics(0)) or 1920
        sh = int(user32.GetSystemMetrics(1)) or 1080
        monitors.append(WinMonitor("DISPLAY1", 0, 0, sw, sh, True))
    return monitors


def is_dbd_focused() -> bool:
    if sys.platform != "win32":
        return True
    try:
        configure_win32_prototypes()
        from ctypes import wintypes

        user32 = ctypes.windll.user32
        kernel32 = ctypes.windll.kernel32
        hwnd = user32.GetForegroundWindow()
        if not hwnd:
            return False
        buf = ctypes.create_unicode_buffer(256)
        user32.GetWindowTextW(hwnd, buf, 256)
        title = buf.value.lower()
        if "dead by daylight" in title or "deadbydaylight" in title:
            return True

        pid = wintypes.DWORD(0)
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(pid))
        if pid.value:
            PROCESS_QUERY_LIMITED_INFORMATION = 0x1000
            hproc = kernel32.OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, False, pid.value)
            if hproc:
                try:
                    exe_buf = ctypes.create_unicode_buffer(512)
                    sz = wintypes.DWORD(512)
                    if kernel32.QueryFullProcessImageNameW(hproc, 0, exe_buf, ctypes.byref(sz)):
                        exe_low = exe_buf.value.lower()
                        return "deadbydaylight" in exe_low
                finally:
                    kernel32.CloseHandle(hproc)
        return False
    except Exception:
        return True


_LAST_OCR_DIAGNOSTIC = ""


def get_last_ocr_diagnostic() -> str:
    return _LAST_OCR_DIAGNOSTIC


def _powershell5_exe() -> str:
    """Prefer Windows PowerShell 5.1 (native WinRT Windows.Media.Ocr support) over pwsh 7."""
    sys_root = Path(os.environ.get("SystemRoot", r"C:\Windows"))
    ps5 = sys_root / "System32" / "WindowsPowerShell" / "v1.0" / "powershell.exe"
    if ps5.is_file():
        return str(ps5)
    return shutil.which("powershell") or ""


def _capture_banner_png_win(x: int, y: int, w: int, h: int) -> bytes:
    global _LAST_OCR_DIAGNOSTIC
    try:
        import mss  # type: ignore[import-not-found]
        import mss.tools  # type: ignore[import-not-found]

        with mss.mss() as sct:
            shot = sct.grab({"left": int(x), "top": int(y), "width": max(16, int(w)), "height": max(16, int(h))})
            png = mss.tools.to_png(shot.rgb, shot.size)
            if png:
                return png
    except Exception as exc:
        _LAST_OCR_DIAGNOSTIC = f"Screen capture error: {exc}"
    return b""


def _winocr_text_from_result(res) -> str:
    lines = getattr(res, "lines", None)
    if lines:
        parts = [str(getattr(ln, "text", "") or "").strip() for ln in lines]
        joined = "\n".join(p for p in parts if p)
        if joined:
            return joined
    return str(getattr(res, "text", "") or "").strip()


def _winocr_recognize_pil_any_lang(img) -> str:
    """Recognize a PIL image using winsdk/winocr across user profile and available languages."""
    import locale
    import winocr  # type: ignore[import-not-found]

    rgb_img = img.convert("RGBA")
    # Prefer direct OcrEngine user-profile / available recognizer language tags (en-US, de-DE, etc.)
    candidate_tags: list[str] = []
    try:
        from winsdk.windows.media.ocr import OcrEngine  # type: ignore[import-not-found]

        for lang_obj in OcrEngine.available_recognizer_languages:
            tag = str(getattr(lang_obj, "language_tag", "") or "").strip()
            if tag and tag not in candidate_tags:
                candidate_tags.append(tag)
    except Exception:
        pass

    loc = (locale.getlocale()[0] or "").lower()
    fallback_tags = ["de-DE", "de", "en-US", "en-GB", "en"] if loc.startswith("de") else ["en-US", "en-GB", "en", "de-DE", "de"]
    for tag in fallback_tags:
        if tag not in candidate_tags:
            candidate_tags.append(tag)

    for lang in candidate_tags[:6]:
        try:
            res = asyncio.run(winocr.recognize_pil(rgb_img, lang))
            text = _winocr_text_from_result(res)
            if text:
                return text
        except Exception:
            continue
    return ""


def _build_ps_winrt_ocr_script(paths: list[str]) -> str:
    """Build a Windows PowerShell 5.1 WinRT Windows.Media.Ocr script that loads all WinRT types and converts bitmaps to Bgra8."""
    arr_items = ", ".join("'" + p.replace("'", "''") + "'" for p in paths)
    return (
        "$ErrorActionPreference = 'Stop'\n"
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8\n"
        "Add-Type -AssemblyName System.Runtime.WindowsRuntime\n"
        "$null = [Windows.Storage.StorageFile, Windows.Storage, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Storage.Streams.RandomAccessStream, Windows.Storage.Streams, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Foundation.IAsyncOperation`1, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Graphics.Imaging.BitmapDecoder, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Graphics.Imaging.SoftwareBitmap, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Graphics.Imaging.BitmapPixelFormat, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Graphics.Imaging.BitmapAlphaMode, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$null = [Windows.Media.Ocr.OcrResult, Windows.Foundation, ContentType = WindowsRuntime]\n"
        "$awaiter = ([System.WindowsRuntimeSystemExtensions].GetMember('GetAwaiter', 'Method', 'Public,Static') | "
        "Where-Object { $_.GetParameters()[0].ParameterType.Name -eq 'IAsyncOperation`1' } | "
        "Select-Object -First 1)\n"
        "Function Invoke-WinRt($AsyncTask, [Type]$As) {\n"
        "  return $awaiter.MakeGenericMethod($As).Invoke($null, @($AsyncTask)).GetResult()\n"
        "}\n"
        "$engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromUserProfileLanguages()\n"
        "if ($null -eq $engine) {\n"
        "  $avail = [Windows.Media.Ocr.OcrEngine]::AvailableRecognizerLanguages\n"
        "  if ($avail.Count -gt 0) { $engine = [Windows.Media.Ocr.OcrEngine]::TryCreateFromLanguage($avail[0]) }\n"
        "}\n"
        "if ($null -eq $engine) {\n"
        "  @{ error = 'no_ocr_langpack'; texts = @() } | ConvertTo-Json -Compress\n"
        "  exit 0\n"
        "}\n"
        "$out = New-Object System.Collections.ArrayList\n"
        f"foreach ($p in @({arr_items})) {{\n"
        "  $file = Invoke-WinRt ([Windows.Storage.StorageFile]::GetFileFromPathAsync($p)) ([Windows.Storage.StorageFile])\n"
        "  $stream = Invoke-WinRt ($file.OpenAsync([Windows.Storage.FileAccessMode]::Read)) ([Windows.Storage.Streams.IRandomAccessStream])\n"
        "  try {\n"
        "    $decoder = Invoke-WinRt ([Windows.Graphics.Imaging.BitmapDecoder]::CreateAsync($stream)) ([Windows.Graphics.Imaging.BitmapDecoder])\n"
        "    $bmp = Invoke-WinRt ($decoder.GetSoftwareBitmapAsync()) ([Windows.Graphics.Imaging.SoftwareBitmap])\n"
        "    if ($bmp.BitmapPixelFormat -ne [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8) {\n"
        "      $bmp = [Windows.Graphics.Imaging.SoftwareBitmap]::Convert($bmp, [Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8, [Windows.Graphics.Imaging.BitmapAlphaMode]::Premultiplied)\n"
        "    }\n"
        "    $ocr = Invoke-WinRt ($engine.RecognizeAsync($bmp)) ([Windows.Media.Ocr.OcrResult])\n"
        "    $lines = @($ocr.Lines | ForEach-Object { $_.Text })\n"
        "    if ($lines.Count -gt 0) { [void]$out.Add(($lines -join \"`n\")) } else { [void]$out.Add([string]$ocr.Text) }\n"
        "  } finally {\n"
        "    $stream.Dispose()\n"
        "  }\n"
        "}\n"
        "@{ error = ''; texts = @($out) } | ConvertTo-Json -Compress\n"
    )


def _run_ps_winrt_ocr_batch(png_list: list[bytes]) -> list[str] | None:
    """Invoke Windows PowerShell 5.1 WinRT Windows.Media.Ocr via UTF-16LE -EncodedCommand."""
    global _LAST_OCR_DIAGNOSTIC
    ps_exe = _powershell5_exe() if sys.platform == "win32" else ""
    if not ps_exe or not png_list:
        return None
    with tempfile.TemporaryDirectory(prefix="dbd-ocr-") as tmp:
        paths: list[str] = []
        for idx, blob in enumerate(png_list):
            p = Path(tmp) / f"banner_{idx}.png"
            p.write_bytes(blob)
            paths.append(str(p))
        ps_script = _build_ps_winrt_ocr_script(paths)
        encoded = base64.b64encode(ps_script.encode("utf-16-le")).decode("ascii")
        try:
            proc = subprocess.run(
                [ps_exe, "-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", encoded],
                capture_output=True,
                timeout=12.0,
                creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
            )
            if proc.returncode == 0 and proc.stdout:
                import json

                raw_out = proc.stdout.decode("utf-8", errors="replace").strip()
                data = json.loads(raw_out)
                err_code = str(data.get("error") or "")
                if err_code == "no_ocr_langpack":
                    _LAST_OCR_DIAGNOSTIC = "Windows OCR language pack missing (Windows Settings → Time & Language)"
                texts = data.get("texts")
                if isinstance(texts, list):
                    return [str(t or "").strip() for t in texts]
                if isinstance(texts, str):
                    return [texts.strip()]
                return [""] * len(png_list)
            if proc.stderr:
                err_txt = proc.stderr.decode("utf-8", errors="replace").strip().splitlines()
                if err_txt:
                    _LAST_OCR_DIAGNOSTIC = f"WinRT OCR error: {err_txt[0][:90]}"
        except Exception as exc:
            _LAST_OCR_DIAGNOSTIC = f"WinRT OCR failed: {exc}"
    return None


def _ocr_pngs_win_batch(png_list: list[bytes], *, psms: tuple[str, ...] = ("11", "6", "6")) -> list[str]:
    """Run Windows OCR across multiple candidate PNG passes cleanly and fast."""
    global _LAST_OCR_DIAGNOSTIC
    _LAST_OCR_DIAGNOSTIC = ""
    if not png_list:
        return []

    # 1. Fast native WinRT OCR via winocr/winsdk when bundled
    try:
        import io
        from PIL import Image  # type: ignore[import-not-found]
        import winocr  # noqa: F401  # type: ignore[import-not-found]

        results: list[str] = []
        any_text = False
        for blob in png_list:
            if not blob:
                results.append("")
                continue
            txt = _winocr_recognize_pil_any_lang(Image.open(io.BytesIO(blob)))
            if txt:
                any_text = True
            results.append(txt)
        if any_text:
            return results
    except Exception:
        pass

    # 2. Zero-dependency built-in Windows 10/11 WinRT Windows.Media.Ocr via PowerShell 5.1 (1 process for all passes)
    ps_results = _run_ps_winrt_ocr_batch(png_list)
    if ps_results is not None:
        return ps_results

    # 3. Fallback to tesseract CLI if installed
    if shutil.which("tesseract"):
        out: list[str] = []
        for idx, blob in enumerate(png_list):
            psm = psms[idx] if idx < len(psms) else "6"
            try:
                proc = subprocess.run(
                    ["tesseract", "stdin", "stdout", "--psm", psm, "-l", "eng"],
                    input=blob,
                    capture_output=True,
                    timeout=4.5,
                    creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
                )
                out.append(proc.stdout.decode("utf-8", errors="replace").strip() if proc.returncode == 0 else "")
            except (OSError, subprocess.TimeoutExpired):
                out.append("")
        return out

    return [""] * len(png_list)


def _ocr_png_win(png_bytes: bytes, *, psm: str = "11") -> str:
    if not png_bytes:
        return ""
    res = _ocr_pngs_win_batch([png_bytes], psms=(psm,))
    return res[0] if res else ""


def capture_and_ocr_banner(
    x: int,
    y: int,
    w: int,
    h: int,
    output_name: str = "",
    *,
    exclude_rects: tuple[tuple[int, int, int, int], ...] = (),
) -> str:
    from .map_callout import prepare_raw_banner_png_for_ocr, preprocess_banner_png_for_ocr

    png = _capture_banner_png_win(x, y, w, h)
    if not png:
        return ""
    pass1_png, pass2_png = preprocess_banner_png_for_ocr(png, exclude_rects=exclude_rects)
    raw_png = prepare_raw_banner_png_for_ocr(png, exclude_rects=exclude_rects)
    texts = _ocr_pngs_win_batch([pass1_png, raw_png, pass2_png], psms=("11", "6", "6"))
    for txt in texts:
        if txt:
            return txt
    return ""


def capture_and_match_banner(
    x: int,
    y: int,
    w: int,
    h: int,
    catalog,
    *,
    output_name: str = "",
    exclude_rects: tuple[tuple[int, int, int, int], ...] = (),
):
    """Capture lower-third region on Windows, run batched WinRT OCR across 3 RGB passes, and match map."""
    from .map_callout import (
        match_ocr_banner,
        prepare_raw_banner_png_for_ocr,
        preprocess_banner_png_for_ocr,
    )

    png = _capture_banner_png_win(x, y, w, h)
    if not png:
        return "", None
    pass1_png, pass2_png = preprocess_banner_png_for_ocr(png, exclude_rects=exclude_rects)
    raw_png = prepare_raw_banner_png_for_ocr(png, exclude_rects=exclude_rects)

    candidates = [b for b in (pass1_png, raw_png, pass2_png) if b]
    texts = _ocr_pngs_win_batch(candidates, psms=("11", "6", "6"))

    best_raw = ""
    best_match = None
    for raw in texts:
        if not raw:
            continue
        if not best_raw:
            best_raw = raw
        match = match_ocr_banner(raw, catalog)
        if match is not None:
            if not match.realm_only:
                return raw, match
            if best_match is None:
                best_raw = raw
                best_match = match
    return best_raw, best_match


class WinTrayIcon(threading.Thread):
    """Native zero-dependency Win32 System Tray icon (Shell_NotifyIconW) with context menu."""

    _WM_TRAY = 0x8000 + 20  # WM_APP + 20
    _WM_CLOSE = 0x0010
    _WM_DESTROY = 0x0002
    _WM_LBUTTONUP = 0x0202
    _WM_LBUTTONDBLCLK = 0x0203
    _WM_RBUTTONUP = 0x0205
    _WM_CONTEXTMENU = 0x007B

    _NIM_ADD = 0x00000000
    _NIM_MODIFY = 0x00000001
    _NIM_DELETE = 0x00000002
    _NIF_MESSAGE = 0x00000001
    _NIF_ICON = 0x00000002
    _NIF_TIP = 0x00000004

    _MF_STRING = 0x0000
    _MF_SEPARATOR = 0x0800
    _MF_CHECKED = 0x0008
    _MF_UNCHECKED = 0x0000
    _TPM_RIGHTBUTTON = 0x0002
    _TPM_RETURNCMD = 0x0100
    _TPM_NONOTIFY = 0x0080

    _CMD_SETTINGS = 1001
    _CMD_TOGGLE_INPUT = 1002
    _CMD_TOGGLE_MAP = 1003
    _CMD_TOGGLE_CHASE = 1004
    _CMD_TOGGLE_HISTORY = 1005
    _CMD_TOGGLE_RECORD = 1006
    _CMD_TOGGLE_STATS = 1007
    _CMD_QUIT = 1099

    def __init__(
        self,
        *,
        icon_path: Path | None,
        tooltip: str = "Entity Tracker HUD",
        on_open_settings: Callable[[], None],
        on_toggle_overlay: Callable[[str], None],
        on_quit: Callable[[], None],
        get_toggles: Callable[[], dict[str, bool]],
        get_settings_hotkey: Callable[[], str] | None = None,
    ) -> None:
        super().__init__(name="win-tray-icon", daemon=True)
        self._icon_path = icon_path
        self._tooltip = tooltip[:120]
        self._on_open_settings = on_open_settings
        self._on_toggle_overlay = on_toggle_overlay
        self._on_quit = on_quit
        self._get_toggles = get_toggles
        self._get_settings_hotkey = get_settings_hotkey
        self._hwnd = 0
        self._wndproc_ref = None
        self._hicon = 0
        self._nid = None

    def stop(self) -> None:
        if sys.platform != "win32":
            return
        try:
            configure_win32_prototypes()
            if self._hwnd:
                ctypes.windll.user32.PostMessageW(self._hwnd, self._WM_CLOSE, 0, 0)
        except Exception:
            pass

    def run(self) -> None:
        if sys.platform != "win32":
            return
        configure_win32_prototypes()
        from ctypes import wintypes

        user32 = ctypes.windll.user32
        shell32 = ctypes.windll.shell32
        kernel32 = ctypes.windll.kernel32

        WNDPROC = ctypes.WINFUNCTYPE(
            ctypes.c_ssize_t, wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM
        )

        class WNDCLASSEXW(ctypes.Structure):
            _fields_ = [
                ("cbSize", wintypes.UINT),
                ("style", wintypes.UINT),
                ("lpfnWndProc", WNDPROC),
                ("cbClsExtra", ctypes.c_int),
                ("cbWndExtra", ctypes.c_int),
                ("hInstance", wintypes.HINSTANCE),
                ("hIcon", wintypes.HICON),
                ("hCursor", wintypes.HANDLE),
                ("hbrBackground", wintypes.HBRUSH),
                ("lpszMenuName", wintypes.LPCWSTR),
                ("lpszClassName", wintypes.LPCWSTR),
                ("hIconSm", wintypes.HICON),
            ]

        class NOTIFYICONDATAW(ctypes.Structure):
            _fields_ = [
                ("cbSize", wintypes.DWORD),
                ("hWnd", wintypes.HWND),
                ("uID", wintypes.UINT),
                ("uFlags", wintypes.UINT),
                ("uCallbackMessage", wintypes.UINT),
                ("hIcon", wintypes.HICON),
                ("szTip", wintypes.WCHAR * 128),
            ]

        class POINT(ctypes.Structure):
            _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG)]

        def _show_menu(hwnd) -> None:
            hmenu = user32.CreatePopupMenu()
            if not hmenu:
                return
            try:
                toggles = self._get_toggles()
                hk = (self._get_settings_hotkey() if self._get_settings_hotkey is not None else "F8") or "F8"
                user32.AppendMenuW(hmenu, self._MF_STRING, self._CMD_SETTINGS, f"Open Settings ({hk})")
                user32.SetMenuDefaultItem(hmenu, self._CMD_SETTINGS, 0)
                user32.AppendMenuW(hmenu, self._MF_SEPARATOR, 0, None)
                items = (
                    (self._CMD_TOGGLE_INPUT, "Input & Mouse HUD", bool(toggles.get("show_input", True))),
                    (self._CMD_TOGGLE_MAP, "Callout Map Overlay", bool(toggles.get("show_map", False))),
                    (self._CMD_TOGGLE_CHASE, "Chase Timer", bool(toggles.get("show_chase", False))),
                    (self._CMD_TOGGLE_HISTORY, "Recent Form Strip", bool(toggles.get("show_history", False))),
                    (self._CMD_TOGGLE_STATS, "Home Stats Board", bool(toggles.get("show_stats", False))),
                    (self._CMD_TOGGLE_RECORD, "Recording Badge", bool(toggles.get("show_recording", False))),
                )
                for cmd_id, label, checked in items:
                    flags = self._MF_STRING | (self._MF_CHECKED if checked else self._MF_UNCHECKED)
                    user32.AppendMenuW(hmenu, flags, cmd_id, label)
                user32.AppendMenuW(hmenu, self._MF_SEPARATOR, 0, None)
                user32.AppendMenuW(hmenu, self._MF_STRING, self._CMD_QUIT, "Quit Entity Tracker HUD")

                pt = POINT()
                user32.GetCursorPos(ctypes.byref(pt))
                user32.SetForegroundWindow(hwnd)
                cmd = user32.TrackPopupMenu(
                    hmenu,
                    self._TPM_RIGHTBUTTON | self._TPM_RETURNCMD | self._TPM_NONOTIFY,
                    pt.x,
                    pt.y,
                    0,
                    hwnd,
                    None,
                )
                user32.PostMessageW(hwnd, 0, 0, 0)
                if cmd == self._CMD_SETTINGS:
                    self._on_open_settings()
                elif cmd == self._CMD_TOGGLE_INPUT:
                    self._on_toggle_overlay("show_input")
                elif cmd == self._CMD_TOGGLE_MAP:
                    self._on_toggle_overlay("show_map")
                elif cmd == self._CMD_TOGGLE_CHASE:
                    self._on_toggle_overlay("show_chase")
                elif cmd == self._CMD_TOGGLE_HISTORY:
                    self._on_toggle_overlay("show_history")
                elif cmd == self._CMD_TOGGLE_STATS:
                    self._on_toggle_overlay("show_stats")
                elif cmd == self._CMD_TOGGLE_RECORD:
                    self._on_toggle_overlay("show_recording")
                elif cmd == self._CMD_QUIT:
                    self._on_quit()
            finally:
                user32.DestroyMenu(hmenu)

        def _proc(hwnd, msg, wparam, lparam):
            if msg == self._WM_TRAY:
                ev = lparam & 0xFFFF
                if ev in (self._WM_LBUTTONUP, self._WM_LBUTTONDBLCLK):
                    self._on_open_settings()
                    return 0
                if ev in (self._WM_RBUTTONUP, self._WM_CONTEXTMENU):
                    _show_menu(hwnd)
                    return 0
            elif msg == self._WM_CLOSE:
                user32.DestroyWindow(hwnd)
                return 0
            elif msg == self._WM_DESTROY:
                if self._nid is not None:
                    shell32.Shell_NotifyIconW(self._NIM_DELETE, ctypes.byref(self._nid))
                    self._nid = None
                user32.PostQuitMessage(0)
                return 0
            return user32.DefWindowProcW(hwnd, msg, wparam, lparam)

        self._wndproc_ref = WNDPROC(_proc)
        hinst = kernel32.GetModuleHandleW(None)
        cls_name = "EntityTrackerHudTrayCls"
        wc = WNDCLASSEXW()
        wc.cbSize = ctypes.sizeof(WNDCLASSEXW)
        wc.lpfnWndProc = self._wndproc_ref
        wc.hInstance = hinst
        wc.lpszClassName = cls_name
        user32.RegisterClassExW(ctypes.byref(wc))

        self._hwnd = user32.CreateWindowExW(
            0, cls_name, "EntityTrackerHudTray", 0, 0, 0, 0, 0, None, None, hinst, None
        )
        if not self._hwnd:
            return

        # Load custom .ico if available, otherwise fall back to standard application icon
        hicon = 0
        if self._icon_path and self._icon_path.is_file():
            IMAGE_ICON = 1
            LR_LOADFROMFILE = 0x0010
            LR_DEFAULTSIZE = 0x0040
            hicon = user32.LoadImageW(
                None, str(self._icon_path), IMAGE_ICON, 32, 32, LR_LOADFROMFILE | LR_DEFAULTSIZE
            )
        if not hicon:
            hicon = user32.LoadIconW(None, ctypes.c_void_p(32512))  # IDI_APPLICATION
        self._hicon = hicon

        nid = NOTIFYICONDATAW()
        nid.cbSize = ctypes.sizeof(NOTIFYICONDATAW)
        nid.hWnd = self._hwnd
        nid.uID = 1
        nid.uFlags = self._NIF_MESSAGE | self._NIF_ICON | self._NIF_TIP
        nid.uCallbackMessage = self._WM_TRAY
        nid.hIcon = hicon
        nid.szTip = self._tooltip
        self._nid = nid
        shell32.Shell_NotifyIconW(self._NIM_ADD, ctypes.byref(nid))

        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))

        if self._nid is not None:
            shell32.Shell_NotifyIconW(self._NIM_DELETE, ctypes.byref(self._nid))
            self._nid = None
        if self._hicon and self._icon_path and self._icon_path.is_file():
            user32.DestroyIcon(self._hicon)
            self._hicon = 0


class WinAudioAutoMonitor:
    """Monitors Dead by Daylight WASAPI per-process audio peak via pycaw on Windows 10/11."""

    def __init__(
        self,
        is_recording: Callable[[], bool] | None = None,
        on_trigger: Callable[[str], None] | None = None,
        on_phase: Callable[[str], None] | None = None,
        record_enabled: Callable[[], bool] | None = None,
        state_dir: Path | None = None,
        start_mode: str = "prelobby",
    ) -> None:
        self.state_dir = state_dir or default_state_dir()
        self._is_recording = is_recording or (lambda: False)
        self._on_trigger = on_trigger
        self._on_phase = on_phase
        self._record_enabled = record_enabled
        self._start_mode = start_mode if start_mode in AUTO_START_MODES else "prelobby"
        self.engine = AutoRecordEngine()
        self._stop = threading.Event()
        self._thread: threading.Thread | None = None
        self._hint = ""
        self._hint_until = 0.0
        self._connected = False
        self._unfocused_has_audio = False
        self._steam_overlay = SteamOverlayTracker()
        self._lock = threading.Lock()

    def start(self) -> None:
        if self._thread is not None and self._thread.is_alive():
            return
        self._stop.clear()
        self._thread = threading.Thread(target=self._run, name="dbd-wasapi-auto", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop.set()

    def notify_manual_toggle(self, started: bool) -> None:
        with self._lock:
            self.engine.on_manual_toggle(started)

    def set_start_mode(self, mode: str) -> None:
        with self._lock:
            if mode in AUTO_START_MODES:
                self._start_mode = mode

    def is_connected(self) -> bool:
        with self._lock:
            return self._connected

    def current_hint(self, now: float | None = None) -> str:
        ts = time.monotonic() if now is None else now
        with self._lock:
            if self._hint and ts < self._hint_until:
                return self._hint
            self._hint = ""
            return ""

    def set_hint(self, text: str, duration: float = 8.0) -> None:
        self._set_hint(text, duration)

    def _set_hint(self, text: str, duration: float = 8.0) -> None:
        with self._lock:
            self._hint = text
            self._hint_until = time.monotonic() + duration

    def _run(self) -> None:
        if sys.platform != "win32":
            return
        try:
            import comtypes  # type: ignore[import-not-found]
            from pycaw.pycaw import AudioUtilities, IAudioMeterInformation  # type: ignore[import-not-found]
        except ImportError:
            return

        comtypes.CoInitialize()
        try:
            while not self._stop.is_set():
                dbd_found = False
                max_peak = 0.0
                try:
                    for session in AudioUtilities.GetAllSessions():
                        proc = session.Process
                        if proc is None:
                            continue
                        pname = (proc.name() or "").lower()
                        if "deadbydaylight" in pname:
                            dbd_found = True
                            meter = session._ctl.QueryInterface(IAudioMeterInformation)
                            max_peak = max(max_peak, float(meter.GetPeakValue()))
                except Exception:
                    pass

                with self._lock:
                    self._connected = dbd_found

                rec_now = self._is_recording()
                if not dbd_found:
                    with self._lock:
                        action = self.engine.step(
                            -96.0,
                            0.25,
                            recording=rec_now,
                            dbd_running=False,
                            start_mode=self._start_mode,
                        )
                        phase = self.engine.pop_phase()
                    if phase is not None and self._on_phase is not None:
                        self._on_phase(phase)
                    rec_active = self._record_enabled() if self._record_enabled is not None else True
                    if action == "stop" and self._on_trigger is not None and rec_active:
                        self._set_hint("AUTO STOP", 8.0)
                        self._on_trigger("stop")
                    self._stop.wait(0.25)
                    continue

                dbfs = peak_to_dbfs(max_peak)
                t_now = time.monotonic()
                if dbfs > -55.0:
                    self._steam_overlay.notify_active_audio(t_now)
                    if not self._unfocused_has_audio and not is_dbd_focused():
                        self._unfocused_has_audio = True

                ignore_silence = self._steam_overlay.is_active(t_now) or (
                    dbfs < -62.0 and not self._unfocused_has_audio and not is_dbd_focused()
                )
                with self._lock:
                    mode_now = self._start_mode
                    action = self.engine.step(
                        dbfs,
                        0.25,
                        recording=rec_now,
                        dbd_running=True,
                        ignore_silence=ignore_silence,
                        start_mode=mode_now,
                    )
                    phase = self.engine.pop_phase()

                if phase is not None and self._on_phase is not None:
                    self._on_phase(phase)

                rec_active = self._record_enabled() if self._record_enabled is not None else True
                if action == "start" and self._on_trigger is not None and rec_active:
                    self._set_hint("AUTO REC", 8.0)
                    self._on_trigger("start")
                elif action == "stop" and self._on_trigger is not None and rec_active:
                    self._set_hint("AUTO SAVE", 8.0)
                    self._on_trigger("stop")

                self._stop.wait(0.25)
        finally:
            with self._lock:
                self._connected = False
            try:
                comtypes.CoUninitialize()
            except Exception:
                pass


class WinGamepadPoller(threading.Thread):
    """Passive Windows controller poller using XInputGetState with winmm joyGetPosEx fallback."""

    def __init__(self, events, *, poll_hz: float = 60.0) -> None:
        super().__init__(name="win-gamepad-poller", daemon=True)
        self.events = events
        self._interval = max(0.008, 1.0 / max(15.0, float(poll_hz)))
        self._stop = threading.Event()
        self._prev_buttons: frozenset[str] = frozenset()
        self._prev_axes: dict[str, float] = {
            "LX": 0.0,
            "LY": 0.0,
            "RX": 0.0,
            "RY": 0.0,
            "LT": 0.0,
            "RT": 0.0,
        }

    def stop(self) -> None:
        self._stop.set()

    def _emit_snapshot(self, source: str, buttons: frozenset[str], axes: dict[str, float]) -> None:
        for btn in buttons - self._prev_buttons:
            self.events.put((source, ("gp_btn", btn, True)))
        for btn in self._prev_buttons - buttons:
            self.events.put((source, ("gp_btn", btn, False)))
        self._prev_buttons = buttons

        for axis, val in axes.items():
            prev = self._prev_axes.get(axis, 0.0)
            if abs(val - prev) > 0.012 or (val == 0.0 and prev != 0.0):
                self._prev_axes[axis] = val
                self.events.put((source, ("gp_axis", axis, val)))

    def _clear_active(self, source: str) -> None:
        if self._prev_buttons or any(abs(v) > 1e-4 for v in self._prev_axes.values()):
            self._emit_snapshot(
                source,
                frozenset(),
                {"LX": 0.0, "LY": 0.0, "RX": 0.0, "RY": 0.0, "LT": 0.0, "RT": 0.0},
            )

    @staticmethod
    def _load_xinput():
        for dll in ("xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"):
            try:
                return ctypes.WinDLL(dll)
            except OSError:
                continue
        return None

    def run(self) -> None:
        if sys.platform != "win32":
            return

        class XINPUT_GAMEPAD(ctypes.Structure):
            _fields_ = [
                ("wButtons", ctypes.c_ushort),
                ("bLeftTrigger", ctypes.c_ubyte),
                ("bRightTrigger", ctypes.c_ubyte),
                ("sThumbLX", ctypes.c_short),
                ("sThumbLY", ctypes.c_short),
                ("sThumbRX", ctypes.c_short),
                ("sThumbRY", ctypes.c_short),
            ]

        class XINPUT_STATE(ctypes.Structure):
            _fields_ = [
                ("dwPacketNumber", ctypes.c_uint32),
                ("Gamepad", XINPUT_GAMEPAD),
            ]

        class JOYINFOEX(ctypes.Structure):
            _fields_ = [
                ("dwSize", ctypes.c_uint32),
                ("dwFlags", ctypes.c_uint32),
                ("dwXpos", ctypes.c_uint32),
                ("dwYpos", ctypes.c_uint32),
                ("dwZpos", ctypes.c_uint32),
                ("dwRpos", ctypes.c_uint32),
                ("dwUpos", ctypes.c_uint32),
                ("dwVpos", ctypes.c_uint32),
                ("dwButtons", ctypes.c_uint32),
                ("dwButtonNumber", ctypes.c_uint32),
                ("dwPOV", ctypes.c_uint32),
                ("dwReserved1", ctypes.c_uint32),
                ("dwReserved2", ctypes.c_uint32),
            ]

        class JOYCAPSW(ctypes.Structure):
            _fields_ = [
                ("wMid", ctypes.c_ushort),
                ("wPid", ctypes.c_ushort),
                ("szPname", ctypes.c_wchar * 32),
                ("wXmin", ctypes.c_uint32),
                ("wXmax", ctypes.c_uint32),
                ("wYmin", ctypes.c_uint32),
                ("wYmax", ctypes.c_uint32),
                ("wZmin", ctypes.c_uint32),
                ("wZmax", ctypes.c_uint32),
                ("wNumButtons", ctypes.c_uint32),
                ("wPeriodMin", ctypes.c_uint32),
                ("wPeriodMax", ctypes.c_uint32),
                ("wRmin", ctypes.c_uint32),
                ("wRmax", ctypes.c_uint32),
                ("wUmin", ctypes.c_uint32),
                ("wUmax", ctypes.c_uint32),
                ("wVmin", ctypes.c_uint32),
                ("wVmax", ctypes.c_uint32),
                ("wCaps", ctypes.c_uint32),
                ("wMaxAxes", ctypes.c_uint32),
                ("wNumAxes", ctypes.c_uint32),
                ("wMaxButtons", ctypes.c_uint32),
                ("szRegKey", ctypes.c_wchar * 32),
                ("szOEMVxD", ctypes.c_wchar * 260),
            ]

        xinput = self._load_xinput()
        try:
            winmm = ctypes.WinDLL("winmm.dll")
        except OSError:
            winmm = None

        source = "win-gamepad"
        active_xslot: int | None = None
        joy_sony_cache: dict[int, bool] = {}
        JOY_RETURNALL = 0x000000FF

        while not self._stop.is_set():
            found = False

            # 1. XInput (Xbox 360/One/Series, Steam Input, DS4Windows, 8BitDo XInput)
            if xinput is not None:
                slots = (
                    (active_xslot,) + tuple(i for i in range(4) if i != active_xslot)
                    if active_xslot is not None
                    else (0, 1, 2, 3)
                )
                xstate = XINPUT_STATE()
                for slot in slots:
                    try:
                        res = xinput.XInputGetState(slot, ctypes.byref(xstate))
                    except Exception:
                        res = 1
                    if res == 0:
                        active_xslot = slot
                        gp = xstate.Gamepad
                        btns, axes = decode_xinput_state(
                            gp.wButtons,
                            gp.bLeftTrigger,
                            gp.bRightTrigger,
                            gp.sThumbLX,
                            gp.sThumbLY,
                            gp.sThumbRX,
                            gp.sThumbRY,
                        )
                        self._emit_snapshot(source, btns, axes)
                        found = True
                        break
                if not found:
                    active_xslot = None

            # 2. Passive winmm joyGetPosEx fallback (native USB/BT DualSense & DualShock 4)
            if not found and winmm is not None:
                ji = JOYINFOEX()
                ji.dwSize = ctypes.sizeof(JOYINFOEX)
                ji.dwFlags = JOY_RETURNALL
                for jid in range(4):
                    try:
                        res = winmm.joyGetPosEx(jid, ctypes.byref(ji))
                    except Exception:
                        res = 1
                    if res == 0:
                        if jid not in joy_sony_cache:
                            caps = JOYCAPSW()
                            is_sony = True
                            try:
                                if winmm.joyGetDevCapsW(jid, ctypes.byref(caps), ctypes.sizeof(JOYCAPSW)) == 0:
                                    name_low = caps.szPname.lower()
                                    is_sony = (
                                        caps.wMid == 0x054C
                                        or "wireless controller" in name_low
                                        or "dualsense" in name_low
                                        or "dualshock" in name_low
                                        or "sony" in name_low
                                    )
                            except Exception:
                                pass
                            joy_sony_cache[jid] = is_sony
                        btns, axes = decode_winmm_joy_state(
                            ji.dwButtons,
                            ji.dwPOV,
                            ji.dwXpos,
                            ji.dwYpos,
                            ji.dwZpos,
                            ji.dwRpos,
                            ji.dwUpos,
                            ji.dwVpos,
                            is_sony=joy_sony_cache[jid],
                        )
                        self._emit_snapshot(source, btns, axes)
                        found = True
                        break

            if not found:
                self._clear_active(source)
                self._stop.wait(0.45)
            else:
                self._stop.wait(self._interval)

