from __future__ import annotations

import argparse
import ctypes
import math
import queue
import sys
import threading
import time
from collections.abc import Callable
from pathlib import Path

import cairo

from . import __version__
from .chase import ChaseState
from .colors import parse_hex_color
from .config import (
    Config,
    INPUT_MODES,
    load_config,
    resolve_default_config_path,
    save_config,
)
from .demo import DemoSource
from .history import (
    HistoryPoller,
    HistorySnapshot,
    PALETTES,
    clear_api_token,
    has_keyring,
    load_api_token,
    store_api_token,
)
from .layout import (
    SHADOW,
    build_chase_layout,
    build_history_layout,
    build_input_layout,
    build_map_layout,
    build_record_layout,
    build_stats_layout,
)
from .map_callout import (
    MapCalloutSnapshot,
    MapCalloutState,
    OcrMatch,
    SPAWN_OCR_DELAYS_MS,
    compute_banner_crop_rect,
    load_map_catalog,
)
from .obs_recorder import ObsRecorder
from .platform_windows import (
    WinAudioAutoMonitor,
    WinGamepadPoller,
    WinMonitor,
    WinTrayIcon,
    capture_and_match_banner,
    configure_win32_prototypes,
    decode_win_raw_key,
    decode_win_raw_mouse,
    enable_dpi_awareness,
    get_cursor_state,
    get_last_ocr_diagnostic,
    list_monitors,
)
from .position import ANCHORS, resolve_origin
from .recorder import (
    RecordSnapshot,
    RecordState,
    count_queued_uploads,
    format_min_threshold_badge,
)
from .render import (
    ChaseRenderer,
    HistoryRenderer,
    MapCalloutRenderer,
    OverlayRenderer,
    RecordRenderer,
    StatsRenderer,
)
from .state import OverlayState
from .win_settings import WinSettingsWindow

CLOSE_PADDING = 5.0


def default_win_config_path() -> Path:
    return resolve_default_config_path(win32=True)


def _resolve_icon_path() -> Path | None:
    candidates = [Path(__file__).resolve().parent / "data" / "icon.ico"]
    meipass = getattr(sys, "_MEIPASS", None)
    if meipass:
        candidates.append(Path(meipass) / "dbd_overlay" / "data" / "icon.ico")
    for path in candidates:
        if path.is_file():
            return path
    return None


def build_win_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        prog="entity-tracker-hud",
        description="Entity Tracker HUD — click-through desktop overlays for Dead by Daylight on Windows 10/11.",
    )
    parser.add_argument("--config", type=Path, default=default_win_config_path())
    parser.add_argument("--output", help="Display name, for example DISPLAY1 or DISPLAY2")
    parser.add_argument("--anchor", choices=ANCHORS, help="Screen anchor, default top-right")
    parser.add_argument("--scale", type=float, help="Overlay scale, default 1.0")
    parser.add_argument("--margin", type=int, help="Distance from the screen edge in pixels")
    parser.add_argument("--panel-alpha", type=float, help="Panel opacity from 0.0 to 1.0")
    parser.add_argument("--accent", help="Pressed-key accent color, for example #ff334b")
    parser.add_argument("--input-mode", choices=INPUT_MODES, help="Input layout: kbm, xbox, or playstation")
    parser.add_argument("--no-input", action="store_true", help="Hide the input overlay")
    parser.add_argument("--no-numbers", action="store_true", help="Hide the 1-5 row")
    parser.add_argument("--no-mouse", action="store_true", help="Hide the mouse cluster")
    parser.add_argument("--no-m4", action="store_true", help="Hide the M4 button")
    parser.add_argument("--no-m5", action="store_true", help="Hide the M5 button")
    parser.add_argument("--history", action="store_true", help="Show Entity Tracker recent form overlay")
    parser.add_argument("--stats", action="store_true", help="Show Entity Tracker Home Stats Board overlay")
    parser.add_argument("--history-palette", choices=PALETTES, help="Match history color mode")
    parser.add_argument("--chase", action="store_true", help="Show Chase Timer overlay")
    parser.add_argument("--recording", action="store_true", help="Show Match Recording overlay (OBS WebSocket v5)")
    parser.add_argument("--map", action="store_true", help="Show Comp Clock Callout Map overlay")
    parser.add_argument("--no-settings", action="store_true", help="Start without opening the settings window")
    parser.add_argument("--demo", action="store_true", help="Show scripted demo inputs and sample data")
    parser.add_argument("--quit-after", type=float, help="Quit after N seconds")
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    return parser


if sys.platform == "win32":
    from ctypes import wintypes

    configure_win32_prototypes()
    user32 = ctypes.windll.user32
    gdi32 = ctypes.windll.gdi32
    kernel32 = ctypes.windll.kernel32

    WS_POPUP = 0x80000000
    WS_VISIBLE = 0x10000000
    WS_EX_LAYERED = 0x00080000
    WS_EX_TRANSPARENT = 0x00000020
    WS_EX_TOPMOST = 0x00000008
    WS_EX_TOOLWINDOW = 0x00000080
    WS_EX_NOACTIVATE = 0x08000000

    GWL_EXSTYLE = -20
    HWND_TOPMOST = wintypes.HWND(-1)
    SWP_NOSIZE = 0x0001
    SWP_NOMOVE = 0x0002
    SWP_NOACTIVATE = 0x0010

    ULW_ALPHA = 0x00000002
    AC_SRC_OVER = 0x00
    AC_SRC_ALPHA = 0x01
    SW_HIDE = 0
    SW_SHOWNOACTIVATE = 4

    WM_INPUT = 0x00FF
    WM_DESTROY = 0x0002
    WM_LBUTTONUP = 0x0202
    WM_LBUTTONDOWN = 0x0201
    WM_MOUSEACTIVATE = 0x0021
    MA_NOACTIVATE = 3
    RIDEV_INPUTSINK = 0x00000100
    RID_INPUT = 0x10000003
    RIM_TYPEMOUSE = 0
    RIM_TYPEKEYBOARD = 1

    class POINT(ctypes.Structure):
        _fields_ = [("x", wintypes.LONG), ("y", wintypes.LONG)]

    class SIZE(ctypes.Structure):
        _fields_ = [("cx", wintypes.LONG), ("cy", wintypes.LONG)]

    class BLENDFUNCTION(ctypes.Structure):
        _fields_ = [
            ("BlendOp", ctypes.c_ubyte),
            ("BlendFlags", ctypes.c_ubyte),
            ("SourceConstantAlpha", ctypes.c_ubyte),
            ("AlphaFormat", ctypes.c_ubyte),
        ]

    class BITMAPINFOHEADER(ctypes.Structure):
        _fields_ = [
            ("biSize", wintypes.DWORD),
            ("biWidth", wintypes.LONG),
            ("biHeight", wintypes.LONG),
            ("biPlanes", wintypes.WORD),
            ("biBitCount", wintypes.WORD),
            ("biCompression", wintypes.DWORD),
            ("biSizeImage", wintypes.DWORD),
            ("biXPelsPerMeter", wintypes.LONG),
            ("biYPelsPerMeter", wintypes.LONG),
            ("biClrUsed", wintypes.DWORD),
            ("biClrImportant", wintypes.DWORD),
        ]

    class BITMAPINFO(ctypes.Structure):
        _fields_ = [("bmiHeader", BITMAPINFOHEADER), ("bmiColors", wintypes.DWORD * 3)]

    class RAWINPUTDEVICE(ctypes.Structure):
        _fields_ = [
            ("usUsagePage", wintypes.USHORT),
            ("usUsage", wintypes.USHORT),
            ("dwFlags", wintypes.DWORD),
            ("hwndTarget", wintypes.HWND),
        ]

    class RAWINPUTHEADER(ctypes.Structure):
        _fields_ = [
            ("dwType", wintypes.DWORD),
            ("dwSize", wintypes.DWORD),
            ("hDevice", wintypes.HANDLE),
            ("wParam", wintypes.WPARAM),
        ]

    class RAWMOUSE_BUTTONS(ctypes.Structure):
        _fields_ = [("usButtonFlags", wintypes.USHORT), ("usButtonData", wintypes.USHORT)]

    class RAWMOUSE_UNION(ctypes.Union):
        _fields_ = [("ulButtons", wintypes.ULONG), ("buttons", RAWMOUSE_BUTTONS)]

    class RAWMOUSE(ctypes.Structure):
        _fields_ = [
            ("usFlags", wintypes.USHORT),
            ("u", RAWMOUSE_UNION),
            ("ulRawButtons", wintypes.ULONG),
            ("lLastX", wintypes.LONG),
            ("lLastY", wintypes.LONG),
            ("ulExtraInformation", wintypes.ULONG),
        ]

    class RAWKEYBOARD(ctypes.Structure):
        _fields_ = [
            ("MakeCode", wintypes.USHORT),
            ("Flags", wintypes.USHORT),
            ("Reserved", wintypes.USHORT),
            ("VKey", wintypes.USHORT),
            ("Message", wintypes.UINT),
            ("ExtraInformation", wintypes.ULONG),
        ]

    class RAWINPUT_UNION(ctypes.Union):
        _fields_ = [("mouse", RAWMOUSE), ("keyboard", RAWKEYBOARD)]

    class RAWINPUT(ctypes.Structure):
        _fields_ = [("header", RAWINPUTHEADER), ("data", RAWINPUT_UNION)]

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


class LayeredOverlaySurface:
    """Click-through topmost Win32 layered window backed by a Cairo ARGB32 ImageSurface + cached DIB."""

    _class_registered = False
    _wndproc_ref = None
    _click_handlers: dict[int, Callable[[int, int], None]] = {}

    def __init__(
        self,
        title: str,
        *,
        on_click: Callable[[int, int], None] | None = None,
    ) -> None:
        self.title = title
        self.hwnd = 0
        self.visible = False
        self._click_through = True
        self._width = 0
        self._height = 0
        self._surface: cairo.ImageSurface | None = None
        self._hdc_mem = 0
        self._hbmp = 0
        self._old_bmp = 0
        self._bits = ctypes.c_void_p()
        self._last_topmost = 0.0
        if sys.platform == "win32":
            self._ensure_class()
            ex_style = (
                WS_EX_LAYERED
                | WS_EX_TRANSPARENT
                | WS_EX_TOPMOST
                | WS_EX_TOOLWINDOW
                | WS_EX_NOACTIVATE
            )
            self.hwnd = user32.CreateWindowExW(
                ex_style,
                "DbdOverlayLayeredCls",
                title,
                WS_POPUP,
                0,
                0,
                16,
                16,
                None,
                None,
                kernel32.GetModuleHandleW(None),
                None,
            )
            if self.hwnd and on_click is not None:
                self._click_handlers[int(self.hwnd)] = on_click

    @classmethod
    def _ensure_class(cls) -> None:
        if cls._class_registered or sys.platform != "win32":
            return

        def _def_proc(hwnd, msg, wparam, lparam):
            if msg == WM_MOUSEACTIVATE:
                return MA_NOACTIVATE
            if msg == WM_LBUTTONUP:
                cb = cls._click_handlers.get(int(hwnd))
                if cb is not None:
                    lx = ctypes.c_short(lparam & 0xFFFF).value
                    ly = ctypes.c_short((lparam >> 16) & 0xFFFF).value
                    cb(int(lx), int(ly))
                return 0
            return user32.DefWindowProcW(hwnd, msg, wparam, lparam)

        cls._wndproc_ref = WNDPROC(_def_proc)
        wc = WNDCLASSEXW()
        wc.cbSize = ctypes.sizeof(WNDCLASSEXW)
        wc.lpfnWndProc = cls._wndproc_ref
        wc.hInstance = kernel32.GetModuleHandleW(None)
        wc.lpszClassName = "DbdOverlayLayeredCls"
        user32.RegisterClassExW(ctypes.byref(wc))
        cls._class_registered = True

    def set_click_through(self, enabled: bool) -> None:
        """Toggle WS_EX_TRANSPARENT cleanly (used only while cursor hovers the close button)."""
        flag = bool(enabled)
        if flag == self._click_through:
            return
        self._click_through = flag
        if sys.platform == "win32" and self.hwnd:
            style = user32.GetWindowLongW(self.hwnd, GWL_EXSTYLE)
            if flag:
                style |= WS_EX_TRANSPARENT
            else:
                style &= ~WS_EX_TRANSPARENT
            user32.SetWindowLongW(self.hwnd, GWL_EXSTYLE, style)

    def _release_dib(self) -> None:
        if sys.platform != "win32":
            return
        if self._hdc_mem:
            if self._old_bmp:
                gdi32.SelectObject(self._hdc_mem, self._old_bmp)
                self._old_bmp = 0
            if self._hbmp:
                gdi32.DeleteObject(self._hbmp)
                self._hbmp = 0
            gdi32.DeleteDC(self._hdc_mem)
            self._hdc_mem = 0
            self._bits = ctypes.c_void_p()

    def _ensure_dib(self, w: int, h: int) -> bool:
        if sys.platform != "win32":
            return False
        if self._hdc_mem and self._hbmp and self._width == w and self._height == h:
            return True
        self._release_dib()
        hdc_screen = user32.GetDC(None)
        try:
            self._hdc_mem = gdi32.CreateCompatibleDC(hdc_screen)
            bmi = BITMAPINFO()
            bmi.bmiHeader.biSize = ctypes.sizeof(BITMAPINFOHEADER)
            bmi.bmiHeader.biWidth = w
            bmi.bmiHeader.biHeight = -h  # Top-down DIB matches Cairo's top-to-bottom stride
            bmi.bmiHeader.biPlanes = 1
            bmi.bmiHeader.biBitCount = 32
            bmi.bmiHeader.biCompression = 0  # BI_RGB
            self._bits = ctypes.c_void_p()
            self._hbmp = gdi32.CreateDIBSection(
                self._hdc_mem, ctypes.byref(bmi), 0, ctypes.byref(self._bits), None, 0
            )
            if not self._hbmp or not self._bits.value:
                self._release_dib()
                return False
            self._old_bmp = gdi32.SelectObject(self._hdc_mem, self._hbmp)
            return True
        finally:
            user32.ReleaseDC(None, hdc_screen)

    def hide(self) -> None:
        self.set_click_through(True)
        if sys.platform == "win32" and self.hwnd and self.visible:
            user32.ShowWindow(self.hwnd, SW_HIDE)
            self.visible = False

    def destroy(self) -> None:
        self._release_dib()
        if sys.platform == "win32" and self.hwnd:
            self._click_handlers.pop(int(self.hwnd), None)
            user32.DestroyWindow(self.hwnd)
            self.hwnd = 0
            self.visible = False

    def render_and_blit(self, renderer, x: int, y: int, width: int, height: int) -> None:
        w = max(2, int(width))
        h = max(2, int(height))
        size_changed = self._surface is None or self._width != w or self._height != h
        if size_changed:
            self._surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
            if sys.platform == "win32":
                self._release_dib()
            self._width = w
            self._height = h

        cr = cairo.Context(self._surface)
        renderer.draw(None, cr, w, h)
        self._surface.flush()

        if sys.platform != "win32" or not self.hwnd:
            return

        just_shown = False
        if not self.visible:
            user32.ShowWindow(self.hwnd, SW_SHOWNOACTIVATE)
            self.visible = True
            just_shown = True

        if not self._ensure_dib(w, h):
            return

        hdc_screen = user32.GetDC(None)
        try:
            buf = self._surface.get_data()
            stride = self._surface.get_stride()
            row_bytes = w * 4
            if stride == row_bytes:
                ctypes.memmove(self._bits.value, ctypes.addressof(ctypes.c_char.from_buffer(buf)), row_bytes * h)
            else:
                src_base = ctypes.addressof(ctypes.c_char.from_buffer(buf))
                for row in range(h):
                    ctypes.memmove(self._bits.value + row * row_bytes, src_base + row * stride, row_bytes)

            pt_dst = POINT(int(x), int(y))
            sz = SIZE(w, h)
            pt_src = POINT(0, 0)
            blend = BLENDFUNCTION(AC_SRC_OVER, 0, 255, AC_SRC_ALPHA)
            user32.UpdateLayeredWindow(
                self.hwnd,
                hdc_screen,
                ctypes.byref(pt_dst),
                ctypes.byref(sz),
                self._hdc_mem,
                ctypes.byref(pt_src),
                0,
                ctypes.byref(blend),
                ULW_ALPHA,
            )
            now = time.monotonic()
            if just_shown or (now - self._last_topmost) >= 2.5:
                self._last_topmost = now
                user32.SetWindowPos(
                    self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE
                )
        finally:
            user32.ReleaseDC(None, hdc_screen)


class WinRawInputThread(threading.Thread):
    """Dedicated Win32 message-only window receiving global WM_INPUT keyboard & mouse."""

    def __init__(self, out_queue: queue.Queue, extra_keys_getter=None) -> None:
        super().__init__(name="win-raw-input", daemon=True)
        self.events = out_queue
        self._extra_keys_getter = extra_keys_getter
        self._hwnd = 0
        self._wndproc_ref = None

    def stop(self) -> None:
        if sys.platform == "win32" and self._hwnd:
            user32.PostMessageW(self._hwnd, 0x0010, 0, 0)  # WM_CLOSE

    def run(self) -> None:
        if sys.platform != "win32":
            return

        def _proc(hwnd, msg, wparam, lparam):
            if msg == WM_INPUT:
                self._handle_wm_input(lparam)
                return 0
            if msg == WM_DESTROY:
                user32.PostQuitMessage(0)
                return 0
            return user32.DefWindowProcW(hwnd, msg, wparam, lparam)

        self._wndproc_ref = WNDPROC(_proc)
        hinst = kernel32.GetModuleHandleW(None)
        wc = WNDCLASSEXW()
        wc.cbSize = ctypes.sizeof(WNDCLASSEXW)
        wc.lpfnWndProc = self._wndproc_ref
        wc.hInstance = hinst
        wc.lpszClassName = "DbdRawInputSinkCls"
        user32.RegisterClassExW(ctypes.byref(wc))

        HWND_MESSAGE = wintypes.HWND(-3)
        self._hwnd = user32.CreateWindowExW(
            0, "DbdRawInputSinkCls", "dbd-raw-sink", 0, 0, 0, 0, 0, HWND_MESSAGE, None, hinst, None
        )
        if not self._hwnd:
            return

        devices = (RAWINPUTDEVICE * 2)(
            RAWINPUTDEVICE(0x01, 0x02, RIDEV_INPUTSINK, self._hwnd),  # Mouse
            RAWINPUTDEVICE(0x01, 0x06, RIDEV_INPUTSINK, self._hwnd),  # Keyboard
        )
        user32.RegisterRawInputDevices(ctypes.byref(devices), 2, ctypes.sizeof(RAWINPUTDEVICE))

        msg = wintypes.MSG()
        while user32.GetMessageW(ctypes.byref(msg), None, 0, 0) > 0:
            user32.TranslateMessage(ctypes.byref(msg))
            user32.DispatchMessageW(ctypes.byref(msg))

    def _handle_wm_input(self, lparam) -> None:
        try:
            sz = wintypes.UINT(0)
            hdr_sz = ctypes.sizeof(RAWINPUTHEADER)
            user32.GetRawInputData(lparam, RID_INPUT, None, ctypes.byref(sz), hdr_sz)
            if sz.value == 0 or sz.value > 4096:
                return
            buf = ctypes.create_string_buffer(sz.value)
            if user32.GetRawInputData(lparam, RID_INPUT, buf, ctypes.byref(sz), hdr_sz) == 0xFFFFFFFF:
                return
            raw = RAWINPUT.from_buffer_copy(buf)
            src = f"win:{raw.header.hDevice or 0}"
            if raw.header.dwType == RIM_TYPEKEYBOARD:
                kb = raw.data.keyboard
                extra_keys = self._extra_keys_getter() if self._extra_keys_getter is not None else None
                action = decode_win_raw_key(kb.VKey, kb.MakeCode, kb.Flags, extra_keys=extra_keys)
                if action is not None:
                    self.events.put((src, action))
            elif raw.header.dwType == RIM_TYPEMOUSE:
                ms = raw.data.mouse
                for act in decode_win_raw_mouse(
                    ms.u.buttons.usButtonFlags,
                    ms.u.buttons.usButtonData,
                    ms.lLastX,
                    ms.lLastY,
                    ms.usFlags,
                ):
                    self.events.put((src, act))
        except Exception:
            pass


class WinDbdOverlayApp:
    """Windows 10/11 runtime driving all 6 Cairo overlays, Obsidian Settings UI & System Tray."""

    def __init__(
        self,
        config: Config,
        config_path: Path,
        *,
        demo: bool = False,
        quit_after: float | None = None,
        no_settings: bool = False,
    ) -> None:
        self.config = config
        self.config_path = config_path
        self.demo = demo
        self.quit_after = quit_after
        self.no_settings = no_settings

        self.state = OverlayState()
        self.chase_state = ChaseState()
        self.record_state = RecordState()
        self.map_catalog = load_map_catalog()
        self.map_state = MapCalloutState(
            self.map_catalog, include_custom_variants=config.map_custom_variants
        )
        self.obs_recorder = ObsRecorder()
        self.events: queue.Queue = queue.Queue()
        self.ui_calls: queue.Queue = queue.Queue()
        self.demo_source = DemoSource() if demo else None
        self.raw_reader: WinRawInputThread | None = None
        self.gamepad_poller: WinGamepadPoller | None = None
        self.tray_icon: WinTrayIcon | None = None

        self.audio_monitor = WinAudioAutoMonitor(
            is_recording=lambda: self.record_state.running,
            on_trigger=lambda act: self.ui_calls.put(lambda: self._on_auto_record_trigger(act)),
            on_phase=lambda ph: self.ui_calls.put(lambda: self._on_audio_phase(ph)),
            record_enabled=lambda: self.config.show_recording and self.config.record_auto_audio,
            start_mode=config.record_auto_start,
        )
        self.history_poller = HistoryPoller(
            token=load_api_token(),
            limit=self.config.history_limit,
            api_url=self.config.history_api_url,
            on_update=lambda: self.ui_calls.put(self._on_history_update),
            demo=demo,
            role_filter=self.config.history_role,
            stats_period=self.config.stats_period,
            want_stats=self.config.show_stats,
        )

        self._surfaces: dict[str, LayeredOverlaySurface] = {}
        self._dirty = True
        self._input_layout_sig: tuple | None = None
        self._in_renderer: OverlayRenderer | None = None
        self._in_base_layout = None
        self._in_screen_origin: tuple[int, int] = (0, 0)
        self._map_screen_rect: tuple[int, int, int, int] | None = None
        self._hover_close = False
        self._settings_hk_sources: set[str] = set()
        self._global_mod_sources: dict[str, set[str]] = {}
        self._last_tick = time.monotonic()
        self._last_rec_poll = 0.0
        self._last_rec_second = -1
        self._ocr_gen = 0
        self._ocr_matched_gen = -1
        self._root = None
        self._settings_win: WinSettingsWindow | None = None
        self._quitting = False

    def _mark_dirty(self) -> None:
        self._dirty = True

    def _resolve_monitor(self) -> WinMonitor:
        mons = list_monitors()
        if self.config.output:
            for m in mons:
                if m.name.lower() == self.config.output.lower():
                    return m
        for m in mons:
            if m.primary:
                return m
        return mons[0]

    def _monitor_size(self) -> tuple[int, int]:
        mon = self._resolve_monitor()
        return mon.width, mon.height

    def _wants_audio(self) -> bool:
        return (self.config.show_recording and self.config.record_auto_audio) or (
            self.config.show_map and self.config.map_auto_detect
        )

    def _stats_layout(self, scale: float):
        return build_stats_layout(
            show_overall=self.config.stats_show_overall,
            show_survivor=self.config.stats_show_survivor,
            show_killer=self.config.stats_show_killer,
            show_session=self.config.stats_show_session,
            show_recent_roles=self.config.stats_show_recent_roles,
            scale=scale,
        )

    def _close_hit_rect_local(self) -> tuple[float, float, float, float] | None:
        if self._in_base_layout is None:
            return None
        rect = self._in_base_layout.close_button
        scale = self.config.effective_scale(self.config.scale)
        return (
            (SHADOW + rect.x - CLOSE_PADDING) * scale,
            (SHADOW + rect.y - CLOSE_PADDING) * scale,
            (rect.w + CLOSE_PADDING * 2.0) * scale,
            (rect.h + CLOSE_PADDING * 2.0) * scale,
        )

    def _on_input_surface_click(self, lx: int, ly: int) -> None:
        hit = self._close_hit_rect_local()
        if hit is None:
            return
        hx, hy, hw, hh = hit
        if hx <= lx <= hx + hw and hy <= ly <= hy + hh:
            self.ui_calls.put(self.quit)

    def overlay_dimensions(self) -> dict[str, tuple[int, int]]:
        in_layout = build_input_layout(
            self.config,
            self.config.effective_scale(self.config.scale),
        )
        hist_cells = self.history_poller.snapshot().cells
        hist_layout = build_history_layout(
            hist_cells,
            self.config.effective_scale(self.config.history_scale),
            self.config.history_header,
        )
        stats_layout = self._stats_layout(
            self.config.effective_scale(self.config.stats_scale),
        )
        chase_snap = self.chase_state.snapshot()
        chase_layout = build_chase_layout(
            min(chase_snap.count, self.config.chase_limit),
            self.config.effective_scale(self.config.chase_scale),
            self.config.chase_stats or chase_snap.count == 0,
        )
        r_snap = self.record_state.snapshot(
            warn_minutes=self.config.record_warn_minutes,
            idle_remind_seconds=self.config.record_idle_remind_sec,
            auto_mode=self.config.record_auto_audio,
        )
        rec_badge = bool(r_snap.status or r_snap.audio_hint or r_snap.queued_uploads > 0)
        rec_layout = build_record_layout(
            self.config.effective_scale(self.config.record_scale),
            rec_badge,
        )
        map_snap = self.map_state.snapshot()
        if map_snap.mode == "hidden":
            map_layout = build_map_layout(
                "active",
                1,
                False,
                self.config.effective_scale(self.config.map_scale),
                display_mode=self.config.map_display_mode,
            )
        else:
            floors = max(1, len(map_snap.floors)) if map_snap.mode == "active" else 1
            p_rows = max(1, len(map_snap.picker_items)) if map_snap.picker_open else 4
            map_layout = build_map_layout(
                map_snap.mode,
                floors,
                map_snap.picker_open,
                self.config.effective_scale(self.config.map_scale),
                p_rows,
                display_mode=self.config.map_display_mode,
            )
        return {
            "input": (int(round(in_layout.window_width)), int(round(in_layout.window_height))),
            "history": (int(round(hist_layout.window_width)), int(round(hist_layout.window_height))),
            "stats": (int(round(stats_layout.window_width)), int(round(stats_layout.window_height))),
            "chase": (int(round(chase_layout.window_width)), int(round(chase_layout.window_height))),
            "record": (int(round(rec_layout.window_width)), int(round(rec_layout.window_height))),
            "map": (int(round(map_layout.window_width)), int(round(map_layout.window_height))),
        }

    def run(self) -> int:
        enable_dpi_awareness()
        import tkinter as tk

        self._root = tk.Tk()
        self._root.withdraw()
        self._root.title("Entity Tracker HUD")
        ico_path = _resolve_icon_path()
        if ico_path is not None:
            try:
                self._root.iconbitmap(default=str(ico_path))
            except Exception:
                pass

        self._surfaces["input"] = LayeredOverlaySurface(
            "entity-tracker-hud-input", on_click=self._on_input_surface_click
        )
        for key in ("history", "stats", "chase", "record", "map"):
            self._surfaces[key] = LayeredOverlaySurface(f"entity-tracker-hud-{key}")

        if sys.platform == "win32":
            self.tray_icon = WinTrayIcon(
                icon_path=ico_path,
                tooltip=f"Entity Tracker HUD v{__version__}",
                on_open_settings=lambda: self.ui_calls.put(self._open_settings),
                on_toggle_overlay=lambda field: self.ui_calls.put(lambda f=field: self._toggle_from_tray(f)),
                on_quit=lambda: self.ui_calls.put(self.quit),
                get_toggles=lambda: {
                    "show_input": self.config.show_input,
                    "show_map": self.config.show_map,
                    "show_chase": self.config.show_chase,
                    "show_history": self.config.show_history,
                    "show_stats": self.config.show_stats,
                    "show_recording": self.config.show_recording,
                },
                get_settings_hotkey=lambda: self.config.settings_hotkey,
            )
            self.tray_icon.start()

        if self.demo:
            self.chase_state.seed_demo()
            self.record_state.seed_demo()
            self.map_state.seed_demo()
        else:
            self.raw_reader = WinRawInputThread(
                self.events, extra_keys_getter=self.config.custom_extra_key_names
            )
            self.raw_reader.start()
            self.gamepad_poller = WinGamepadPoller(self.events)
            self.gamepad_poller.start()
            if self._wants_audio():
                self.audio_monitor.start()

        if self.config.show_history or self.config.show_stats:
            self.history_poller.start()

        if not self.no_settings:
            self._open_settings()

        if self.quit_after:
            self._root.after(int(self.quit_after * 1000), self.quit)

        self._last_tick = time.monotonic()
        self._schedule_tick()
        self._root.mainloop()
        return 0

    def _toggle_from_tray(self, field: str) -> None:
        cur = bool(getattr(self.config, field, False))
        setattr(self.config, field, not cur)
        self._on_settings_change(field)
        if self._settings_win is not None:
            self._settings_win.sync_toggles_from_config()

    def _on_history_update(self) -> None:
        snap = self.history_poller.snapshot()
        if self._settings_win is not None:
            self._settings_win.set_history_status(snap.status, snap.has_token)
        self._dirty = True

    def _schedule_tick(self) -> None:
        if self._root is not None and not self._quitting:
            self._root.after(16, self._tick)

    def _tick(self) -> None:
        if self._quitting:
            return
        now = time.monotonic()
        dt = min(0.1, now - self._last_tick)
        self._last_tick = now

        while True:
            try:
                fn = self.ui_calls.get_nowait()
            except queue.Empty:
                break
            fn()
            if self._quitting:
                return

        self._drain_events(now)
        if self.demo_source is not None:
            self.demo_source.tick(dt, self.state)
        self.state.update(dt)

        if self.config.show_map and self.map_state.picker_open:
            self.map_state.tick(now)
            self._dirty = True

        if not self.demo and self.config.show_recording and now - self._last_rec_poll >= 1.5:
            self._last_rec_poll = now
            self.record_state.queued_uploads = count_queued_uploads(self.obs_recorder.queue_dir)
            self.record_state.audio_hint = (
                self.audio_monitor.current_hint(now) if self.config.record_auto_audio else ""
            )
            self.record_state.auto_armed = (
                self.audio_monitor.is_connected() if self.config.record_auto_audio else False
            )
            self._dirty = True

        # Update hover state & click-through for the Input HUD × close button
        if self.config.show_input and self._in_base_layout is not None and sys.platform == "win32":
            cur_vis, cx, cy = get_cursor_state()
            hit = self._close_hit_rect_local()
            hovering = False
            if cur_vis and hit is not None:
                ox, oy = self._in_screen_origin
                lx = cx - ox
                ly = cy - oy
                hx, hy, hw, hh = hit
                hovering = hx <= lx <= hx + hw and hy <= ly <= hy + hh
            if hovering != self._hover_close:
                self._hover_close = hovering
                self._surfaces["input"].set_click_through(not hovering)
                if self._in_renderer is not None:
                    self._in_renderer.hover_close = hovering
                self._dirty = True
        elif self._hover_close:
            self._hover_close = False
            self._surfaces["input"].set_click_through(True)

        self._render_all(dt, now)
        self._dirty = False
        self._schedule_tick()

    def _render_all(self, dt: float, now: float) -> None:
        mon = self._resolve_monitor()

        # 1. Input overlay (KBM, Xbox, or PlayStation — fully toggleable via show_input)
        if self.config.show_input:
            eff_in = self.config.effective_scale(self.config.scale)
            sig = (
                eff_in,
                self.config.input_mode,
                self.config.show_numbers,
                self.config.show_mouse,
                self.config.show_m4,
                self.config.show_m5,
                self.config.show_extra_keys,
            )
            if self._in_renderer is None or self._input_layout_sig != sig:
                base_in = build_input_layout(self.config, 1.0)
                self._in_base_layout = base_in
                self._in_renderer = OverlayRenderer(self.state, self.config, base_in, eff_in)
                self._input_layout_sig = sig
            else:
                self._in_renderer.config = self.config
                self._in_renderer.accent = parse_hex_color(self.config.accent)
            self._in_renderer.hover_close = self._hover_close
            self._in_renderer.tick(dt)
            scaled_in = build_input_layout(self.config, eff_in)
            iw, ih = int(round(scaled_in.window_width)), int(round(scaled_in.window_height))
            ix, iy = resolve_origin(
                self.config.anchor, mon.width, mon.height, iw, ih,
                self.config.margin, self.config.pos_x, self.config.pos_y,
            )
            self._in_screen_origin = (mon.x + ix, mon.y + iy)
            self._surfaces["input"].render_and_blit(self._in_renderer, mon.x + ix, mon.y + iy, iw, ih)
        else:
            self._surfaces["input"].hide()

        # 2. Recent form history (only re-blit when dirty or first shown)
        if self.config.show_history:
            if self._dirty or not self._surfaces["history"].visible:
                h_snap = self.history_poller.snapshot()
                eff_h = self.config.effective_scale(self.config.history_scale)
                base_h = build_history_layout(h_snap.cells, 1.0, self.config.history_header)
                scaled_h = build_history_layout(h_snap.cells, eff_h, self.config.history_header)
                hr = HistoryRenderer(h_snap, self.config, base_h, eff_h)
                hw, hh = int(round(scaled_h.window_width)), int(round(scaled_h.window_height))
                hx, hy = resolve_origin(
                    self.config.history_anchor, mon.width, mon.height, hw, hh,
                    self.config.history_margin, self.config.history_pos_x, self.config.history_pos_y,
                )
                self._surfaces["history"].render_and_blit(hr, mon.x + hx, mon.y + hy, hw, hh)
        else:
            self._surfaces["history"].hide()

        # 2b. Entity Tracker Home Stats Board
        if self.config.show_stats:
            if self._dirty or not self._surfaces["stats"].visible:
                s_snap = self.history_poller.stats_snapshot()
                eff_s = self.config.effective_scale(self.config.stats_scale)
                base_s = self._stats_layout(1.0)
                scaled_s = self._stats_layout(eff_s)
                sr = StatsRenderer(s_snap, self.config, base_s, eff_s)
                sw, sh = int(round(scaled_s.window_width)), int(round(scaled_s.window_height))
                sx, sy = resolve_origin(
                    self.config.stats_anchor, mon.width, mon.height, sw, sh,
                    self.config.stats_margin, self.config.stats_pos_x, self.config.stats_pos_y,
                )
                self._surfaces["stats"].render_and_blit(sr, mon.x + sx, mon.y + sy, sw, sh)
        else:
            self._surfaces["stats"].hide()

        # 3. Chase stopwatch
        if self.config.show_chase:
            c_snap = self.chase_state.snapshot(now)
            if self._dirty or c_snap.running or not self._surfaces["chase"].visible:
                chips = min(c_snap.count, self.config.chase_limit)
                show_info = self.config.chase_stats or c_snap.count == 0
                eff_c = self.config.effective_scale(self.config.chase_scale)
                base_c = build_chase_layout(chips, 1.0, show_info)
                scaled_c = build_chase_layout(chips, eff_c, show_info)
                cr_rend = ChaseRenderer(c_snap, self.config, base_c, eff_c)
                cw, ch = int(round(scaled_c.window_width)), int(round(scaled_c.window_height))
                cx, cy = resolve_origin(
                    self.config.chase_anchor, mon.width, mon.height, cw, ch,
                    self.config.chase_margin, self.config.chase_pos_x, self.config.chase_pos_y,
                )
                self._surfaces["chase"].render_and_blit(cr_rend, mon.x + cx, mon.y + cy, cw, ch)
        else:
            self._surfaces["chase"].hide()

        # 4. Match recording (OBS WebSocket v5)
        if self.config.show_recording:
            r_snap: RecordSnapshot = self.record_state.snapshot(
                now,
                warn_minutes=self.config.record_warn_minutes,
                idle_remind_seconds=self.config.record_idle_remind_sec,
                auto_mode=self.config.record_auto_audio,
            )
            sec = int(r_snap.elapsed) if r_snap.running else -1
            needs_rec_draw = (
                self._dirty
                or not self._surfaces["record"].visible
                or r_snap.idle_pulsing
                or (r_snap.running and sec != self._last_rec_second)
            )
            if needs_rec_draw:
                self._last_rec_second = sec
                badge = bool(r_snap.status or r_snap.audio_hint or r_snap.queued_uploads > 0)
                eff_r = self.config.effective_scale(self.config.record_scale)
                base_r = build_record_layout(1.0, badge)
                scaled_r = build_record_layout(eff_r, badge)
                rr = RecordRenderer(r_snap, self.config, base_r, eff_r)
                rw, rh = int(round(scaled_r.window_width)), int(round(scaled_r.window_height))
                rx, ry = resolve_origin(
                    self.config.record_anchor, mon.width, mon.height, rw, rh,
                    self.config.record_margin, self.config.record_pos_x, self.config.record_pos_y,
                )
                self._surfaces["record"].render_and_blit(rr, mon.x + rx, mon.y + ry, rw, rh)
        else:
            self._surfaces["record"].hide()

        # 5. Comp Clock Callout Map
        if self.config.show_map:
            m_snap: MapCalloutSnapshot = self.map_state.snapshot(now)
            if m_snap.mode == "hidden" and not m_snap.picker_open:
                self._surfaces["map"].hide()
                self._map_screen_rect = None
            elif self._dirty or m_snap.picker_open or not self._surfaces["map"].visible:
                floors = max(1, len(m_snap.floors)) if m_snap.mode == "active" else 1
                p_rows = max(1, len(m_snap.picker_items)) if m_snap.picker_open else 4
                eff_m = self.config.effective_scale(self.config.map_scale)
                base_m = build_map_layout(
                    m_snap.mode, floors, m_snap.picker_open, 1.0, p_rows,
                    display_mode=self.config.map_display_mode,
                )
                scaled_m = build_map_layout(
                    m_snap.mode, floors, m_snap.picker_open, eff_m, p_rows,
                    display_mode=self.config.map_display_mode,
                )
                mr = MapCalloutRenderer(m_snap, self.config, base_m, eff_m)
                mw, mh = int(round(scaled_m.window_width)), int(round(scaled_m.window_height))
                mx, my = resolve_origin(
                    self.config.map_anchor, mon.width, mon.height, mw, mh,
                    self.config.map_margin, self.config.map_pos_x, self.config.map_pos_y,
                )
                self._map_screen_rect = (mon.x + mx, mon.y + my, mw, mh)
                self._surfaces["map"].render_and_blit(mr, mon.x + mx, mon.y + my, mw, mh)
        else:
            self._surfaces["map"].hide()
            self._map_screen_rect = None

    def _drain_events(self, now: float) -> None:
        text_focused = bool(
            self._settings_win is not None and self._settings_win.is_text_entry_focused()
        )
        while True:
            try:
                source, action = self.events.get_nowait()
            except queue.Empty:
                return
            kind = action[0]
            if kind == "key":
                name, pressed = action[1], action[2]
                if pressed:
                    was_active = self.state.is_active(name)
                    self.state.press_key(name, source)
                    if (
                        not was_active
                        and self.config.show_map
                        and not text_focused
                        and self.map_state.picker_open
                        and (name == "SPACE" or (len(name) == 1 and name.isalnum()))
                    ):
                        if self.map_state.handle_picker_input(name, now):
                            self._dirty = True
                            if self._settings_win is not None:
                                self._settings_win.refresh_map_preview()
                else:
                    self.state.release_key(name, source)
            elif kind == "button":
                if action[2]:
                    self.state.press_button(action[1], source)
                else:
                    self.state.release_button(action[1], source)
            elif kind == "motion":
                self.state.add_motion(action[1], action[2])
            elif kind == "scroll":
                self.state.add_scroll(action[1])
            elif kind == "gp_btn":
                if action[2]:
                    self.state.press_gamepad_button(action[1], source)
                else:
                    self.state.release_gamepad_button(action[1], source)
            elif kind == "gp_axis":
                self.state.set_gamepad_axis(action[1], action[2])
            elif kind == "gp_hat":
                axis_dir, val = action[1], action[2]
                if axis_dir == "X":
                    if val < 0:
                        self.state.press_gamepad_button("DPAD_LEFT", source)
                        self.state.release_gamepad_button("DPAD_RIGHT", source)
                    elif val > 0:
                        self.state.press_gamepad_button("DPAD_RIGHT", source)
                        self.state.release_gamepad_button("DPAD_LEFT", source)
                    else:
                        self.state.release_gamepad_button("DPAD_LEFT", source)
                        self.state.release_gamepad_button("DPAD_RIGHT", source)
                elif axis_dir == "Y":
                    if val < 0:
                        self.state.press_gamepad_button("DPAD_UP", source)
                        self.state.release_gamepad_button("DPAD_DOWN", source)
                    elif val > 0:
                        self.state.press_gamepad_button("DPAD_DOWN", source)
                        self.state.release_gamepad_button("DPAD_UP", source)
                    else:
                        self.state.release_gamepad_button("DPAD_UP", source)
                        self.state.release_gamepad_button("DPAD_DOWN", source)
            elif kind == "mod":
                if action[2]:
                    self.state.press_key(action[1], source)
                    self._global_mod_sources.setdefault(action[1], set()).add(source)
                else:
                    self.state.release_key(action[1], source)
                    ms = self._global_mod_sources.get(action[1])
                    if ms is not None:
                        ms.discard(source)
                        if not ms:
                            self._global_mod_sources.pop(action[1], None)
                self.chase_state.handle_modifier(action[1], action[2], source)
                self.record_state.handle_modifier(action[1], action[2], source)
                self.map_state.handle_modifier(action[1], action[2], source)
            elif kind == "hotkey":
                if action[1] == self.config.settings_hotkey:
                    if action[2]:
                        was_down = bool(self._settings_hk_sources)
                        self._settings_hk_sources.add(source)
                        if not was_down and not self._global_mod_sources:
                            self._toggle_settings()
                    else:
                        self._settings_hk_sources.discard(source)
                if not action[2] or self.config.show_chase:
                    out_c = self.chase_state.handle_hotkey(
                        action[1],
                        action[2],
                        source,
                        toggle_key=self.config.chase_toggle_key,
                        cancel_key=self.config.chase_cancel_key,
                        reset_key=self.config.chase_reset_key,
                        now=now,
                    )
                    if out_c is not None:
                        self._dirty = True
                if not action[2] or self.config.show_recording:
                    rec_act = self.record_state.handle_hotkey(
                        action[1], action[2], source, toggle_key=self.config.record_toggle_key
                    )
                    if rec_act is not None:
                        self._toggle_recording(rec_act)
                        self._dirty = True
                if not action[2] or self.config.show_map:
                    if action[2] and action[1] == self.config.map_mode_cycle_key and not self._global_mod_sources:
                        modes = ("box", "clock", "minimal")
                        cur = modes.index(self.config.map_display_mode) if self.config.map_display_mode in modes else 0
                        self.config.map_display_mode = modes[(cur + 1) % len(modes)]
                        self._on_settings_change("map_display_mode")
                    else:
                        out_m = self.map_state.handle_hotkey(
                            action[1], action[2], source, picker_key=self.config.map_picker_key, now=now
                        )
                        if out_m is not None:
                            self._dirty = True
            elif kind == "numpad":
                if self.config.show_map and not text_focused:
                    out = self.map_state.handle_numpad(action[1], now)
                    if out == "rescan":
                        self._trigger_single_ocr()
                    elif out is not None:
                        self._dirty = True
                        if self._settings_win is not None:
                            self._settings_win.refresh_map_preview()
            elif kind == "picker_key":
                if self.config.show_map and not text_focused and self.map_state.picker_open:
                    if self.map_state.handle_picker_input(action[1], now):
                        self._dirty = True
                        if self._settings_win is not None:
                            self._settings_win.refresh_map_preview()

    def _on_auto_record_trigger(self, action: str) -> None:
        if not self.config.show_recording or not self.config.record_auto_audio:
            return
        if action == "start" and not self.record_state.running:
            self._toggle_recording("start", manual=False)
        elif action == "stop" and self.record_state.running:
            self._toggle_recording("stop", manual=False)
        self._dirty = True

    def _toggle_recording(self, action: str, *, manual: bool = True) -> None:
        if self.demo:
            if action == "start":
                self.record_state.mark_started()
            else:
                self.record_state.mark_stopped()
            self._dirty = True
            return
        if action == "start":
            ok, err = self.obs_recorder.start(min_seconds=self.config.record_min_seconds)
            if ok:
                self.record_state.mark_started()
                if manual:
                    self.audio_monitor.notify_manual_toggle(True)
            else:
                self.record_state.mark_stopped(status=err)
        else:
            min_sec = self.config.record_min_seconds
            short_clip = min_sec > 0 and self.record_state.current_elapsed() < min_sec
            discarded = self.obs_recorder.stop(
                wait=False,
                discard=short_clip,
                min_seconds=min_sec,
            )
            self.record_state.mark_stopped()
            if discarded or short_clip:
                badge = format_min_threshold_badge(min_sec)
                self.audio_monitor.set_hint(badge, 8.0)
                self.record_state.audio_hint = badge
            if manual:
                self.audio_monitor.notify_manual_toggle(False)
        self._dirty = True

    def _on_audio_phase(self, phase: str) -> None:
        if not self.config.show_map or not self.config.map_auto_detect:
            return
        if phase == "trial_spawn":
            self._ocr_gen += 1
            gen = self._ocr_gen
            if self._root is not None:
                for delay_ms in SPAWN_OCR_DELAYS_MS:
                    self._root.after(delay_ms, lambda g=gen: self._fire_ocr_shot(g, False))
        elif phase == "lobby_return":
            self._ocr_gen += 1
            if self.map_state.on_lobby_return():
                self._dirty = True
                if self._settings_win is not None:
                    self._settings_win.refresh_map_preview()

    def _trigger_single_ocr(self) -> None:
        self._ocr_gen += 1
        self._fire_ocr_shot(self._ocr_gen, True)

    def _fire_ocr_shot(self, gen: int, manual: bool) -> None:
        if gen != self._ocr_gen or (not manual and self._ocr_matched_gen == gen):
            return
        mon = self._resolve_monitor()
        x, y, w, h, exclude = compute_banner_crop_rect(
            mon.x,
            mon.y,
            mon.width,
            mon.height,
            overlay_rect=self._map_screen_rect,
        )

        def _worker() -> None:
            raw, match = capture_and_match_banner(
                x, y, w, h, self.map_catalog, output_name=mon.name, exclude_rects=exclude
            )
            self.ui_calls.put(lambda: self._apply_ocr(gen, raw, match, manual))

        threading.Thread(target=_worker, name="win-map-ocr", daemon=True).start()

    def _apply_ocr(self, gen: int, raw: str, match: OcrMatch | None, manual: bool) -> None:
        if gen != self._ocr_gen:
            return
        if match is not None:
            if not match.realm_only:
                self._ocr_matched_gen = gen
                self.map_state.apply_ocr_match(match)
                self._dirty = True
                if self._settings_win is not None:
                    self._settings_win.refresh_map_preview()
            elif self._ocr_matched_gen != gen:
                self.map_state.apply_ocr_match(match)
                self._dirty = True
                if self._settings_win is not None:
                    self._settings_win.refresh_map_preview()
        elif manual and self._settings_win is not None:
            diag = get_last_ocr_diagnostic()
            clean_raw = " ".join((raw or "").split())
            if diag:
                msg = diag
            elif clean_raw:
                msg = f"No map matched (OCR read: '{clean_raw[:54]}')"
            else:
                msg = "No trial map banner detected in lower-third scan region"
            self._settings_win.refresh_map_preview(msg)

    def _on_save_token(self, raw_token: str) -> tuple[bool, str]:
        if not store_api_token(raw_token):
            return False, "Windows Credential Manager unavailable (fallback: ENTITY_TRACKER_TOKEN)."
        clean = load_api_token()
        if clean and not self.config.show_history and not self.config.show_stats:
            self.config.show_history = True
        if self.config.show_history or self.config.show_stats:
            self.history_poller.start()
        self.history_poller.configure(
            token=clean,
            limit=self.config.history_limit,
            role_filter=self.config.history_role,
            stats_period=self.config.stats_period,
            want_stats=self.config.show_stats,
        )
        self._save_now()
        if clean:
            return True, "Saved to Windows Credential Manager · Loading matches…"
        return True, "Token removed from Windows Credential Manager."

    def _on_clear_token(self) -> tuple[bool, str]:
        clear_api_token()
        self.history_poller.configure(token=load_api_token())
        self._save_now()
        return True, "Token removed from Windows Credential Manager."

    def _on_reset_chases(self) -> None:
        self.chase_state.reset()
        self._dirty = True

    def _on_map_action(self, action: str) -> None:
        if action == "rescan":
            self._trigger_single_ocr()
            return
        self._dirty = True

    def _on_settings_change(self, field: str) -> None:
        if field == "settings_hotkey":
            self._settings_hk_sources.clear()
        elif field == "record_auto_start":
            self.audio_monitor.set_start_mode(self.config.record_auto_start)
        elif field in ("history_limit", "history_role", "stats_period", "show_stats", "show_history", "reset"):
            self.history_poller.configure(
                limit=self.config.history_limit,
                role_filter=self.config.history_role,
                stats_period=self.config.stats_period,
                want_stats=self.config.show_stats,
            )
        self._save_now()

    def _save_now(self) -> None:
        try:
            save_config(self.config_path, self.config)
        except OSError:
            pass
        if self._wants_audio() and not self.demo:
            self.audio_monitor.start()
        else:
            self.audio_monitor.stop()
        if self.config.show_history or self.config.show_stats:
            self.history_poller.start()
            self.history_poller.configure(
                limit=self.config.history_limit,
                role_filter=self.config.history_role,
                stats_period=self.config.stats_period,
                want_stats=self.config.show_stats,
            )
        self.map_state.set_include_custom_variants(self.config.map_custom_variants)
        self._dirty = True

    def _toggle_settings(self) -> None:
        if (
            self._settings_win is not None
            and self._settings_win.is_visible()
            and self._settings_win.is_focused()
        ):
            self._settings_win.hide()
            return
        self._open_settings()

    def _open_settings(self) -> None:
        if self._root is None:
            return
        if self._settings_win is not None and self._settings_win.window.winfo_exists():
            self._settings_win.present()
            return

        snap: HistorySnapshot = self.history_poller.snapshot()
        mon_names = [m.name for m in list_monitors()]
        self._settings_win = WinSettingsWindow(
            self._root,
            self.config,
            monitor_size=self._monitor_size,
            monitor_names=mon_names,
            overlay_dimensions=self.overlay_dimensions,
            on_change=self._on_settings_change,
            on_quit=self.quit,
            on_save_token=self._on_save_token,
            on_clear_token=self._on_clear_token,
            on_reset_chases=self._on_reset_chases,
            keyring_available=has_keyring(),
            initial_history_status=snap.status,
            has_saved_token=snap.has_token,
            map_catalog=self.map_catalog,
            map_state=self.map_state,
            on_map_action=self._on_map_action,
            ui_dispatch=lambda fn: self.ui_calls.put(fn),
        )
        self._settings_win.present()

    def quit(self) -> None:
        if self._quitting:
            return
        self._quitting = True
        self._save_now()
        if self.tray_icon is not None:
            self.tray_icon.stop()
            self.tray_icon.join(timeout=0.6)
        if self.raw_reader is not None:
            self.raw_reader.stop()
        if self.gamepad_poller is not None:
            self.gamepad_poller.stop()
        self.audio_monitor.stop()
        self.history_poller.stop()
        self.obs_recorder.stop(wait=False)
        for surf in self._surfaces.values():
            surf.destroy()
        if self._settings_win is not None:
            self._settings_win.destroy()
            self._settings_win = None
        if self._root is not None:
            try:
                self._root.quit()
                self._root.destroy()
            except Exception:
                pass


def main(argv: list[str] | None = None) -> int:
    enable_dpi_awareness()
    parser = build_win_parser()
    args = parser.parse_args(argv)
    try:
        config = load_config(args.config)
    except ValueError as exc:
        print(f"entity-tracker-hud: {exc}", file=sys.stderr)
        return 2

    if args.output is not None:
        config.output = args.output
    if args.anchor is not None:
        config.anchor = args.anchor
    if args.scale is not None:
        config.scale = max(0.6, min(2.0, args.scale))
    if args.margin is not None:
        config.margin = max(0, args.margin)
    if args.panel_alpha is not None:
        config.panel_alpha = max(0.0, min(1.0, args.panel_alpha))
    if args.accent is not None:
        config.accent = parse_hex_color(args.accent) and args.accent
    if args.input_mode is not None:
        config.input_mode = args.input_mode
    if args.no_input:
        config.show_input = False
    if args.no_numbers:
        config.show_numbers = False
    if args.no_mouse:
        config.show_mouse = False
    if args.no_m4:
        config.show_m4 = False
    if args.no_m5:
        config.show_m5 = False
    if args.history:
        config.show_history = True
    if args.stats:
        config.show_stats = True
    if args.history_palette is not None:
        config.history_palette = args.history_palette
    if args.chase:
        config.show_chase = True
    if args.recording:
        config.show_recording = True
    if args.map:
        config.show_map = True

    app = WinDbdOverlayApp(
        config,
        args.config,
        demo=args.demo,
        quit_after=args.quit_after,
        no_settings=args.no_settings,
    )
    return app.run()
