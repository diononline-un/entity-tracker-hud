"""Cross-platform Obsidian 0px Tiling Settings Window for Windows 10/11 (1:1 parity with Linux GTK4).

Renders every control with Entity Tracker DESIGN.md v1.21 tokens (#09090b ground, #111114 spaces,
#18181c tiles, #26262c 1px seams, #ff334b --blood active bars, 0px sharp edges), shares the exact
Cairo Clairvoyance sigil, HubMark.overlays, and 16:9 Live-Verschieber drag-and-drop monitor canvas
from `settings_canvas.py`, and uses zero native white Tk widgets.
"""

from __future__ import annotations

import sys
import threading
import tkinter as tk
from collections.abc import Callable

from . import __version__
from .chase import F_KEYS
from .config import (
    BINDABLE_KEYS,
    Config,
    INPUT_MODES,
    MAP_DISPLAY_MODES,
    REBINDABLE_SLOTS,
    normalize_key_bindings,
)
from .history import HISTORY_ROLES, PALETTES, STATS_PERIODS
from .map_callout import MapCalloutState, MapCatalog
from .position import anchor_origin, origin_to_ratios
from .recorder import AUTO_START_MODES
from .settings_canvas import (
    AUTO_START_LABELS,
    CANVAS_WIDTH,
    ET_BG,
    ET_BLOOD,
    ET_BLOOD_ACTIVE_BG,
    ET_BLOOD_DEEP,
    ET_BORDER,
    ET_BORDER_STRONG,
    ET_DANGER_HOVER_BG,
    ET_GOOD,
    ET_LOSS,
    ET_ON_SIGNAL,
    ET_PANEL,
    ET_PANEL_2,
    ET_PANEL_HI,
    ET_TEXT,
    ET_TEXT_BRIGHT,
    ET_TEXT_DIM,
    ET_TOPBAR,
    HEX_RE,
    HISTORY_ROLE_LABELS,
    INPUT_MODE_LABELS,
    MAP_DISPLAY_LABELS,
    NUMPAD_BINDINGS,
    OVERLAY_ITEMS,
    OVERLAY_TOGGLE_FIELDS,
    PALETTE_LABELS,
    SLOT_LABELS,
    SNAP_EDGE_MARGIN_PX,
    STATS_PERIOD_LABELS,
    SWATCHES,
    TAB_DEFS,
    WINDOW_HEIGHT,
    WINDOW_WIDTH,
    canvas_height_for_monitor,
    compute_canvas_drag_ratios,
    draw_monitor_canvas,
    get_item_scale,
    hit_test_canvas_item,
    hit_test_canvas_snap,
    item_origin,
    render_brand_sigil_png,
    render_cairo_to_png_bytes,
    render_overlays_mark_png,
    set_item_ratios,
    set_item_scale,
)
from .updater import (
    UpdateInfo,
    check_for_update,
    download_and_apply_update,
    relaunch_hud,
)

UI_FONT = "Segoe UI" if sys.platform == "win32" else "DejaVu Sans"
MONO_FONT = "Consolas" if sys.platform == "win32" else "DejaVu Sans Mono"


def _apply_win32_frameless_taskbar(win: tk.Toplevel) -> None:
    """Keep borderless Windows settings window in taskbar & enforce sharp 0px DWM corners."""
    if sys.platform != "win32":
        return
    try:
        import ctypes

        win.update_idletasks()
        user32 = ctypes.windll.user32
        hwnd = user32.GetParent(win.winfo_id()) or win.winfo_id()

        GWL_EXSTYLE = -20
        WS_EX_APPWINDOW = 0x00040000
        WS_EX_TOOLWINDOW = 0x00000080
        ex_style = user32.GetWindowLongW(hwnd, GWL_EXSTYLE)
        ex_style = (ex_style | WS_EX_APPWINDOW) & ~WS_EX_TOOLWINDOW
        user32.SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style)

        # Windows 11 DWM sharp corners (DWMWCP_DONOTROUND = 1) + dark mode attribute
        dwmapi = ctypes.windll.dwmapi
        corner_pref = ctypes.c_int(1)
        dwmapi.DwmSetWindowAttribute(hwnd, 33, ctypes.byref(corner_pref), ctypes.sizeof(corner_pref))
        dark = ctypes.c_int(1)
        dwmapi.DwmSetWindowAttribute(hwnd, 20, ctypes.byref(dark), ctypes.sizeof(dark))
    except Exception:
        pass


# ── Custom 0px Entity Tracker Tiling Widgets ─────────────────────────────────


class ETSwitch(tk.Canvas):
    """Sharp 0px rectangular toggle switch matching Linux GTK4 switch CSS."""

    def __init__(
        self,
        parent: tk.Widget,
        *,
        initial: bool = False,
        on_change: Callable[[bool], None] | None = None,
        bg_parent: str = ET_PANEL,
    ) -> None:
        super().__init__(
            parent,
            width=42,
            height=22,
            bg=bg_parent,
            highlightthickness=0,
            bd=0,
            cursor="hand2",
        )
        self._active = bool(initial)
        self._hover = False
        self._on_change = on_change
        self.bind("<Button-1>", self._toggle)
        self.bind("<Enter>", lambda _e: self._set_hover(True))
        self.bind("<Leave>", lambda _e: self._set_hover(False))
        self._redraw()

    def get(self) -> bool:
        return self._active

    def set(self, value: bool, *, notify: bool = False) -> None:
        val = bool(value)
        if val == self._active and not notify:
            self._redraw()
            return
        self._active = val
        self._redraw()
        if notify and self._on_change is not None:
            self._on_change(self._active)

    def _set_hover(self, h: bool) -> None:
        self._hover = h
        self._redraw()

    def _toggle(self, _evt=None) -> None:
        self.set(not self._active, notify=True)

    def _redraw(self) -> None:
        self.delete("all")
        if self._active:
            track_bg = ET_BLOOD_ACTIVE_BG
            border = ET_BLOOD
            knob_x = 22
        else:
            track_bg = ET_PANEL_HI if self._hover else ET_PANEL_2
            border = ET_TEXT_BRIGHT if self._hover else ET_BORDER_STRONG
            knob_x = 3
        self.create_rectangle(0, 0, 41, 21, fill=track_bg, outline=border, width=1)
        self.create_rectangle(knob_x, 3, knob_x + 16, 18, fill=ET_TEXT_BRIGHT, outline="")


class ETSlider(tk.Frame):
    """Sharp 0px Entity Tracker slider (--blood fill, #f7f7f9 thumb, right-aligned tabular readout)."""

    def __init__(
        self,
        parent: tk.Widget,
        *,
        low: float,
        high: float,
        step: float,
        digits: int = 0,
        initial: float = 0.0,
        on_change: Callable[[float], None] | None = None,
        bg: str = ET_PANEL,
    ) -> None:
        super().__init__(parent, bg=bg)
        self._low = float(low)
        self._high = float(high)
        self._step = max(1e-6, float(step))
        self._digits = max(0, int(digits))
        self._value = self._snap(initial)
        self._on_change = on_change
        self._dragging = False
        self._hover = False

        self._val_lbl = tk.Label(
            self,
            text=self._fmt(self._value),
            bg=bg,
            fg=ET_TEXT_BRIGHT,
            font=(MONO_FONT, 9, "bold"),
            width=5,
            anchor="e",
        )
        self._val_lbl.pack(side="right", padx=(8, 0))

        self._canvas = tk.Canvas(
            self,
            width=96,
            height=24,
            bg=bg,
            highlightthickness=0,
            bd=0,
            cursor="hand2",
        )
        self._canvas.pack(side="left", fill="x", expand=True)

        self._canvas.bind("<Configure>", lambda _e: self._redraw())
        self._canvas.bind("<Button-1>", self._on_press)
        self._canvas.bind("<B1-Motion>", self._on_drag)
        self._canvas.bind("<ButtonRelease-1>", self._on_release)
        self._canvas.bind("<Enter>", lambda _e: self._set_hover(True))
        self._canvas.bind("<Leave>", lambda _e: self._set_hover(False))

    def _snap(self, raw: float) -> float:
        clamped = max(self._low, min(self._high, float(raw)))
        steps = round((clamped - self._low) / self._step)
        snapped = self._low + steps * self._step
        return round(max(self._low, min(self._high, snapped)), max(self._digits, 3))

    def _fmt(self, val: float) -> str:
        if self._digits == 0:
            return str(int(round(val)))
        return f"{val:.{self._digits}f}"

    def get(self) -> float:
        return self._value

    def set(self, val: float, *, notify: bool = False) -> None:
        snapped = self._snap(val)
        changed = abs(snapped - self._value) > 1e-9
        self._value = snapped
        self._val_lbl.configure(text=self._fmt(self._value))
        self._redraw()
        if notify and changed and self._on_change is not None:
            self._on_change(self._value)

    def _set_hover(self, h: bool) -> None:
        self._hover = h
        self._redraw()

    def _value_for_x(self, x: float) -> float:
        w = max(24.0, float(self._canvas.winfo_width()))
        pad = 8.0
        span = max(1.0, w - pad * 2.0)
        frac = max(0.0, min(1.0, (x - pad) / span))
        return self._low + frac * (self._high - self._low)

    def _on_press(self, evt) -> None:
        self._dragging = True
        self.set(self._value_for_x(evt.x), notify=True)

    def _on_drag(self, evt) -> None:
        if self._dragging:
            self.set(self._value_for_x(evt.x), notify=True)

    def _on_release(self, _evt) -> None:
        self._dragging = False
        self._redraw()

    def _redraw(self) -> None:
        c = self._canvas
        c.delete("all")
        w = max(24, c.winfo_width())
        h = max(22, c.winfo_height())
        cy = h // 2
        pad = 8
        track_l = pad
        track_r = w - pad
        frac = (self._value - self._low) / max(1e-9, self._high - self._low)
        tx = int(round(track_l + frac * (track_r - track_l)))

        # 8px sharp trough + --blood fill
        c.create_rectangle(track_l, cy - 4, track_r, cy + 4, fill=ET_PANEL_HI, outline="")
        if tx > track_l:
            c.create_rectangle(track_l, cy - 4, tx, cy + 4, fill=ET_BLOOD, outline="")

        # Sharp 14x16 thumb matching Linux CSS
        thumb_outline = ET_BLOOD if (self._dragging or self._hover) else ET_BG
        c.create_rectangle(tx - 7, cy - 8, tx + 7, cy + 8, fill=ET_TEXT_BRIGHT, outline=thumb_outline, width=2)


class ETButton(tk.Label):
    """Sharp 0px Entity Tracker pill/action button with clean hover & danger variants."""

    def __init__(
        self,
        parent: tk.Widget,
        *,
        text: str,
        command: Callable[[], None] | None = None,
        variant: str = "pill",  # "pill", "danger", "signal", "ghost"
        padx: int = 12,
        pady: int = 5,
        font_size: int = 9,
        bold: bool = True,
    ) -> None:
        self._variant = variant
        self._command = command
        self._enabled = True
        self._hover = False
        weight = "bold" if bold else "normal"
        super().__init__(
            parent,
            text=text,
            font=(UI_FONT, font_size, weight),
            padx=padx,
            pady=pady,
            cursor="hand2",
            highlightthickness=1,
            bd=0,
        )
        self._apply_style()
        self.bind("<Enter>", lambda _e: self._set_hover(True))
        self.bind("<Leave>", lambda _e: self._set_hover(False))
        self.bind("<Button-1>", self._on_click)

    def set_text(self, text: str) -> None:
        self.configure(text=text)

    def set_enabled(self, enabled: bool) -> None:
        self._enabled = bool(enabled)
        self.configure(cursor="hand2" if self._enabled else "arrow")
        self._apply_style()

    def _set_hover(self, h: bool) -> None:
        self._hover = h
        self._apply_style()

    def _on_click(self, _evt=None) -> None:
        if self._enabled and self._command is not None:
            self._command()

    def _apply_style(self) -> None:
        if not self._enabled:
            self.configure(bg=ET_PANEL_2, fg=ET_TEXT_DIM, highlightbackground=ET_BORDER, highlightcolor=ET_BORDER)
            return
        if self._variant == "danger":
            bg = ET_DANGER_HOVER_BG if self._hover else ET_PANEL_2
            fg = ET_TEXT_BRIGHT if self._hover else ET_LOSS
            bd = ET_BLOOD if self._hover else ET_BLOOD_DEEP
        elif self._variant == "signal":
            bg = ET_GOOD if not self._hover else "#66de9c"
            fg = ET_ON_SIGNAL
            bd = ET_GOOD
        elif self._variant == "ghost":
            bg = ET_PANEL_HI if self._hover else ET_TOPBAR
            fg = ET_TEXT_BRIGHT if self._hover else ET_TEXT_DIM
            bd = ET_BORDER_STRONG if self._hover else ET_TOPBAR
        else:
            bg = ET_PANEL_HI if self._hover else ET_PANEL_2
            fg = ET_TEXT_BRIGHT if self._hover else ET_TEXT
            bd = ET_BORDER_STRONG
        self.configure(bg=bg, fg=fg, highlightbackground=bd, highlightcolor=bd)


class ETDropdown(tk.Frame):
    """Sharp 0px dark Entity Tracker dropdown with custom dark scrollable popup menu."""

    _active_popup: tk.Toplevel | None = None

    def __init__(
        self,
        parent: tk.Widget,
        *,
        options: list[str],
        selected: int = 0,
        on_select: Callable[[int], None] | None = None,
        width_chars: int = 0,
    ) -> None:
        super().__init__(
            parent,
            bg=ET_PANEL_2,
            highlightbackground=ET_BORDER_STRONG,
            highlightcolor=ET_BORDER_STRONG,
            highlightthickness=1,
            cursor="hand2",
        )
        self._items = list(options) if options else ["—"]
        self._selected = max(0, min(len(self._items) - 1, int(selected)))
        self._on_select = on_select
        self._hover = False

        self._lbl = tk.Label(
            self,
            text=self._items[self._selected],
            bg=ET_PANEL_2,
            fg=ET_TEXT,
            font=(UI_FONT, 9),
            anchor="w",
            padx=9,
            pady=4,
            cursor="hand2",
        )
        if width_chars > 0:
            self._lbl.configure(width=width_chars)
        self._lbl.pack(side="left", fill="x", expand=True)

        self._chev = tk.Label(
            self,
            text="▾",
            bg=ET_PANEL_2,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 9),
            padx=8,
            pady=4,
            cursor="hand2",
        )
        self._chev.pack(side="right")

        for w in (self, self._lbl, self._chev):
            w.bind("<Button-1>", self._open_popup)
            w.bind("<Enter>", lambda _e: self._set_hover(True))
            w.bind("<Leave>", lambda _e: self._set_hover(False))

    @classmethod
    def close_active_popup(cls) -> None:
        if cls._active_popup is not None:
            try:
                if cls._active_popup.winfo_exists():
                    cls._active_popup.destroy()
            except Exception:
                pass
            cls._active_popup = None

    def set_options(self, options: list[str], selected: int = 0) -> None:
        self._items = list(options) if options else ["—"]
        self._selected = max(0, min(len(self._items) - 1, int(selected)))
        self._lbl.configure(text=self._items[self._selected])

    def set_selected(self, idx: int) -> None:
        if 0 <= idx < len(self._items):
            self._selected = idx
            self._lbl.configure(text=self._items[idx])

    def get_selected(self) -> int:
        return self._selected

    def _set_hover(self, h: bool) -> None:
        self._hover = h
        bg = ET_PANEL_HI if h else ET_PANEL_2
        fg = ET_TEXT_BRIGHT if h else ET_TEXT
        self.configure(bg=bg)
        self._lbl.configure(bg=bg, fg=fg)
        self._chev.configure(bg=bg, fg=fg if h else ET_TEXT_DIM)

    def _open_popup(self, _evt=None) -> None:
        self.close_active_popup()
        top = tk.Toplevel(self)
        top.overrideredirect(True)
        top.configure(bg=ET_BORDER_STRONG)
        try:
            top.attributes("-topmost", True)
        except Exception:
            pass
        ETDropdown._active_popup = top

        self.update_idletasks()
        px = self.winfo_rootx()
        py = self.winfo_rooty() + self.winfo_height()
        pw = max(self.winfo_width(), 160)
        row_h = 28
        max_visible = min(len(self._items), 10)
        ph = max_visible * row_h + 2

        scr_h = top.winfo_screenheight()
        if py + ph > scr_h - 16:
            py = max(8, self.winfo_rooty() - ph)
        top.geometry(f"{pw}x{ph}+{px}+{py}")

        inner = tk.Frame(top, bg=ET_PANEL)
        inner.pack(fill="both", expand=True, padx=1, pady=1)

        if len(self._items) > 10:
            canvas = tk.Canvas(inner, bg=ET_PANEL, highlightthickness=0, bd=0)
            sb = tk.Scrollbar(inner, orient="vertical", command=canvas.yview, width=10)
            list_frame = tk.Frame(canvas, bg=ET_PANEL)
            list_frame.bind("<Configure>", lambda _e: canvas.configure(scrollregion=canvas.bbox("all")))
            win_id = canvas.create_window((0, 0), window=list_frame, anchor="nw")
            canvas.bind("<Configure>", lambda e: canvas.itemconfigure(win_id, width=e.width))
            canvas.configure(yscrollcommand=sb.set)
            canvas.pack(side="left", fill="both", expand=True)
            sb.pack(side="right", fill="y")

            def _on_wheel(ev):
                delta = -1 if getattr(ev, "delta", 0) > 0 else 1
                if getattr(ev, "num", None) == 4:
                    delta = -1
                elif getattr(ev, "num", None) == 5:
                    delta = 1
                canvas.yview_scroll(delta * 2, "units")

            top.bind("<MouseWheel>", _on_wheel)
            top.bind("<Button-4>", _on_wheel)
            top.bind("<Button-5>", _on_wheel)
            container = list_frame
        else:
            container = inner

        def _choose(idx: int) -> None:
            self.set_selected(idx)
            self.close_active_popup()
            if self._on_select is not None:
                self._on_select(idx)

        for idx, opt in enumerate(self._items):
            is_sel = idx == self._selected
            row = tk.Frame(container, bg=ET_BLOOD_ACTIVE_BG if is_sel else ET_PANEL, cursor="hand2")
            row.pack(fill="x")
            if is_sel:
                tk.Frame(row, bg=ET_BLOOD, width=2).pack(side="left", fill="y")
            lbl = tk.Label(
                row,
                text=opt,
                bg=ET_BLOOD_ACTIVE_BG if is_sel else ET_PANEL,
                fg=ET_TEXT_BRIGHT if is_sel else ET_TEXT,
                font=(UI_FONT, 9, "bold" if is_sel else "normal"),
                anchor="w",
                padx=8,
                pady=4,
                cursor="hand2",
            )
            lbl.pack(side="left", fill="x", expand=True)

            def _enter(_e, r=row, l=lbl, s=is_sel):
                if not s:
                    r.configure(bg=ET_PANEL_HI)
                    l.configure(bg=ET_PANEL_HI, fg=ET_TEXT_BRIGHT)

            def _leave(_e, r=row, l=lbl, s=is_sel):
                if not s:
                    r.configure(bg=ET_PANEL)
                    l.configure(bg=ET_PANEL, fg=ET_TEXT)

            for w in (row, lbl):
                w.bind("<Enter>", _enter)
                w.bind("<Leave>", _leave)
                w.bind("<Button-1>", lambda _e, i=idx: _choose(i))

        top.bind("<Escape>", lambda _e: self.close_active_popup())
        top.bind("<FocusOut>", lambda _e: top.after(60, self._check_popup_focus))
        top.focus_force()

    def _check_popup_focus(self) -> None:
        pop = ETDropdown._active_popup
        if pop is None or not pop.winfo_exists():
            return
        try:
            focused = pop.focus_get()
            if focused is None or focused.winfo_toplevel() is not pop:
                self.close_active_popup()
        except Exception:
            self.close_active_popup()


class ETScrollFrame(tk.Frame):
    """Scrollable obsidian tab body with smooth mouse-wheel scrolling."""

    def __init__(self, parent: tk.Widget) -> None:
        super().__init__(parent, bg=ET_BG)
        self._canvas = tk.Canvas(self, bg=ET_BG, highlightthickness=0, bd=0)
        self._sb = tk.Scrollbar(
            self,
            orient="vertical",
            command=self._canvas.yview,
            bg=ET_PANEL_2,
            troughcolor=ET_BG,
            activebackground=ET_BORDER_STRONG,
            highlightthickness=0,
            bd=0,
            width=10,
        )
        self.body = tk.Frame(self._canvas, bg=ET_BG)
        self._win_id = self._canvas.create_window((0, 0), window=self.body, anchor="nw")
        self._canvas.configure(yscrollcommand=self._sb.set)
        self._canvas.pack(side="left", fill="both", expand=True)
        self._sb.pack(side="right", fill="y")

        self.body.bind("<Configure>", self._on_body_cfg)
        self._canvas.bind("<Configure>", self._on_canvas_cfg)

    def _on_body_cfg(self, _evt=None) -> None:
        self._canvas.configure(scrollregion=self._canvas.bbox("all"))

    def _on_canvas_cfg(self, evt) -> None:
        self._canvas.itemconfigure(self._win_id, width=evt.width)

    def scroll_units(self, units: int) -> None:
        bbox = self._canvas.bbox("all")
        if bbox and (bbox[3] - bbox[1]) > self._canvas.winfo_height():
            self._canvas.yview_scroll(units, "units")


# ── Main Windows Settings Window (1:1 Parity with Linux GTK4) ────────────────


class WinSettingsWindow:
    """Entity Tracker HUD Settings Window for Windows 10/11 — 1:1 visual & feature parity."""

    def __init__(
        self,
        root: tk.Tk,
        config: Config,
        *,
        monitor_size: Callable[[], tuple[int, int]],
        monitor_names: list[str],
        overlay_dimensions: Callable[[], dict[str, tuple[int, int]]],
        on_change: Callable[[str], None],
        on_quit: Callable[[], None],
        on_hide: Callable[[], None] | None = None,
        on_save_token: Callable[[str], tuple[bool, str]] | None = None,
        on_clear_token: Callable[[], tuple[bool, str]] | None = None,
        on_reset_chases: Callable[[], None] | None = None,
        keyring_available: bool = True,
        initial_history_status: str = "",
        has_saved_token: bool = False,
        map_catalog: MapCatalog | None = None,
        map_state: MapCalloutState | None = None,
        on_map_action: Callable[[str], None] | None = None,
        ui_dispatch: Callable[[Callable[[], None]], None] | None = None,
    ) -> None:
        self.root = root
        self.config = config
        self._monitor_size_fn = monitor_size
        self.monitor_names = list(monitor_names)
        self._get_overlay_dimensions = overlay_dimensions
        self.on_change = on_change
        self.on_quit = on_quit
        self.on_hide = on_hide
        self.on_save_token = on_save_token
        self.on_clear_token = on_clear_token
        self.on_reset_chases = on_reset_chases
        self.keyring_available = keyring_available
        self._has_saved_token = has_saved_token
        self._initial_history_status = initial_history_status
        self.map_catalog = map_catalog
        self.map_state = map_state
        self.on_map_action = on_map_action
        self._ui_dispatch = ui_dispatch or (lambda fn: self.root.after(0, fn))

        self._updating = False
        self._selected_item = "input"
        self._active_tab = "layout"
        self._drag_item: str | None = None
        self._drag_start_px: tuple[float, float] = (0.0, 0.0)
        self._drag_start_origin: tuple[float, float] = (0.0, 0.0)
        self._hover_item: str | None = None
        self._hover_snap: str | None = None
        self._map_variant_indices: list[int] = [0]

        self._switches: dict[str, list[ETSwitch]] = {}
        self._item_select_btns: dict[str, tuple[tk.Frame, tk.Label, tk.Frame]] = {}
        self._hotkey_dropdowns: dict[str, ETDropdown] = {}
        self._keybind_dropdowns: dict[str, ETDropdown] = {}
        self._swatch_frames: list[tuple[str, tk.Frame]] = []
        self._tab_widgets: dict[str, tuple[tk.Frame, tk.Label, tk.Frame]] = {}
        self._tab_pages: dict[str, ETScrollFrame] = {}
        self._img_refs: dict[str, tk.PhotoImage] = {}

        self._update_info: UpdateInfo | None = None
        self._update_busy = False
        self._update_checked = False
        self._win_drag_origin: tuple[int, int] | None = None

        self.window = tk.Toplevel(root)
        self.window.title("Entity Tracker HUD")
        self.window.configure(bg=ET_BORDER)
        self.window.overrideredirect(True)
        self.window.resizable(False, False)

        mon_w, mon_h = self._monitor_size()
        win_h = min(WINDOW_HEIGHT, max(560, mon_h - 64))
        wx = max(16, (mon_w - WINDOW_WIDTH) // 2)
        wy = max(16, (mon_h - win_h) // 2)
        self.window.geometry(f"{WINDOW_WIDTH}x{win_h}+{wx}+{wy}")

        self.window.bind("<Escape>", self._on_escape)
        self.window.bind("<MouseWheel>", self._on_mouse_wheel)
        self.window.bind("<Button-4>", self._on_mouse_wheel)
        self.window.bind("<Button-5>", self._on_mouse_wheel)
        self.window.protocol("WM_DELETE_WINDOW", self.hide)

        self._shell = tk.Frame(self.window, bg=ET_BG)
        self._shell.pack(fill="both", expand=True, padx=1, pady=1)

        self._build_content()
        self._load_controls()
        _apply_win32_frameless_taskbar(self.window)

    def _monitor_size(self) -> tuple[int, int]:
        mw, mh = self._monitor_size_fn()
        return (max(640, int(mw)), max(480, int(mh)))

    def is_visible(self) -> bool:
        try:
            return bool(self.window.winfo_exists() and self.window.state() != "withdrawn")
        except Exception:
            return False

    def is_focused(self) -> bool:
        if not self.is_visible():
            return False
        try:
            return self.window.focus_displayof() is not None
        except Exception:
            return False

    def is_text_entry_focused(self) -> bool:
        if not self.is_focused():
            return False
        try:
            w = self.window.focus_get()
            return isinstance(w, tk.Entry)
        except Exception:
            return False

    def present(self) -> None:
        if not self.window.winfo_exists():
            return
        self.window.deiconify()
        self.window.lift()
        try:
            self.window.attributes("-topmost", True)
            self.window.after(
                140,
                lambda: self.window.winfo_exists() and self.window.attributes("-topmost", False),
            )
        except Exception:
            pass
        self.window.focus_force()
        _apply_win32_frameless_taskbar(self.window)
        self.refresh_map_preview()
        self.redraw_canvas()
        if not self._update_checked:
            self._update_checked = True
            self.window.after(500, lambda: self._start_update_check(manual=False))

    def hide(self) -> None:
        ETDropdown.close_active_popup()
        if self.window.winfo_exists():
            self.window.withdraw()
        if self.on_hide is not None:
            self.on_hide()

    def destroy(self) -> None:
        ETDropdown.close_active_popup()
        try:
            if self.window.winfo_exists():
                self.window.destroy()
        except Exception:
            pass

    def _on_escape(self, _evt=None) -> None:
        if ETDropdown._active_popup is not None and ETDropdown._active_popup.winfo_exists():
            ETDropdown.close_active_popup()
            return
        self.hide()

    def _on_mouse_wheel(self, evt) -> None:
        page = self._tab_pages.get(self._active_tab)
        if page is None:
            return
        if getattr(evt, "num", None) == 4:
            page.scroll_units(-3)
        elif getattr(evt, "num", None) == 5:
            page.scroll_units(3)
        elif getattr(evt, "delta", 0) != 0:
            page.scroll_units(-3 if evt.delta > 0 else 3)

    # ── Layout Chrome (Topbar, Docked 5-Tab Bar, PageHead, Stack, Footer) ────

    def _build_content(self) -> None:
        # 1. Topbar (.et-topbar) — draggable frameless header
        topbar = tk.Frame(self._shell, bg=ET_TOPBAR, padx=16, pady=9)
        topbar.pack(fill="x")
        tk.Frame(self._shell, bg=ET_BORDER, height=1).pack(fill="x")

        brand_box = tk.Frame(topbar, bg=ET_TOPBAR)
        brand_box.pack(side="left", fill="x", expand=True)

        sigil_img = tk.PhotoImage(data=render_brand_sigil_png(22))
        self._img_refs["sigil"] = sigil_img
        sigil_lbl = tk.Label(brand_box, image=sigil_img, bg=ET_TOPBAR, bd=0)
        sigil_lbl.pack(side="left", padx=(0, 7))

        ent_lbl = tk.Label(brand_box, text="ENTITY", bg=ET_TOPBAR, fg=ET_TEXT_BRIGHT, font=(UI_FONT, 10, "bold"))
        ent_lbl.pack(side="left")
        trk_lbl = tk.Label(brand_box, text="TRACKER", bg=ET_TOPBAR, fg=ET_BLOOD, font=(UI_FONT, 10, "bold"))
        trk_lbl.pack(side="left", padx=(5, 8))
        hud_badge = tk.Label(
            brand_box,
            text="HUD",
            bg=ET_PANEL_2,
            fg=ET_TEXT_BRIGHT,
            font=(UI_FONT, 8, "bold"),
            padx=6,
            pady=1,
            highlightbackground=ET_BORDER_STRONG,
            highlightthickness=1,
        )
        hud_badge.pack(side="left")

        for drag_w in (topbar, brand_box, sigil_lbl, ent_lbl, trk_lbl, hud_badge):
            drag_w.bind("<Button-1>", self._start_win_drag)
            drag_w.bind("<B1-Motion>", self._do_win_drag)
            drag_w.bind("<ButtonRelease-1>", self._end_win_drag)

        close_btn = ETButton(
            topbar,
            text="×",
            command=self.hide,
            variant="ghost",
            padx=9,
            pady=2,
            font_size=12,
            bold=False,
        )
        close_btn.pack(side="right", padx=(8, 0))

        self.monitor_dropdown = ETDropdown(
            topbar,
            options=self._monitor_labels(),
            selected=0,
            on_select=self._on_monitor_changed,
        )
        self.monitor_dropdown.pack(side="right", padx=(8, 0))

        self.live_pill_lbl = tk.Label(
            topbar,
            text="■ API synced" if self._has_saved_token else "□ Local mode",
            bg=ET_PANEL_2,
            fg=ET_TEXT if self._has_saved_token else ET_TEXT_DIM,
            font=(UI_FONT, 9),
            padx=10,
            pady=4,
            highlightbackground=ET_GOOD if self._has_saved_token else ET_BORDER,
            highlightthickness=1,
        )
        self.live_pill_lbl.pack(side="right")

        # 2. Docked 2nd-row HubDockNav segmented strip (36px height, 0px, 1px seams, 2px --blood active bar)
        dock = tk.Frame(self._shell, bg=ET_PANEL, height=36)
        dock.pack(fill="x")
        dock.pack_propagate(False)
        for idx, (tab_id, tab_title) in enumerate(TAB_DEFS):
            dock.columnconfigure(idx, weight=1, uniform="tabs")
            cell = tk.Frame(dock, bg=ET_PANEL, cursor="hand2")
            cell.grid(row=0, column=idx, sticky="nsew")
            if idx < len(TAB_DEFS) - 1:
                tk.Frame(cell, bg=ET_BORDER, width=1).pack(side="right", fill="y")
            inner = tk.Frame(cell, bg=ET_PANEL, cursor="hand2")
            inner.pack(side="left", fill="both", expand=True)
            bar = tk.Frame(inner, bg=ET_PANEL, height=2)
            bar.pack(side="bottom", fill="x")
            lbl = tk.Label(
                inner,
                text=tab_title,
                bg=ET_PANEL,
                fg=ET_TEXT,
                font=(UI_FONT, 9, "bold"),
                cursor="hand2",
            )
            lbl.pack(fill="both", expand=True)
            self._tab_widgets[tab_id] = (inner, lbl, bar)
            for w in (cell, inner, lbl, bar):
                w.bind("<Button-1>", lambda _e, tid=tab_id: self.select_tab(tid))
                w.bind("<Enter>", lambda _e, tid=tab_id: self._hover_tab(tid, True))
                w.bind("<Leave>", lambda _e, tid=tab_id: self._hover_tab(tid, False))
        tk.Frame(self._shell, bg=ET_BORDER, height=1).pack(fill="x")

        # 3. Flush PageHead band (.et-head-band)
        head = tk.Frame(self._shell, bg=ET_PANEL, padx=16, pady=10)
        head.pack(fill="x")
        title_row = tk.Frame(head, bg=ET_PANEL)
        title_row.pack(fill="x")

        mark_img = tk.PhotoImage(data=render_overlays_mark_png(22))
        self._img_refs["hub_mark"] = mark_img
        tk.Label(title_row, image=mark_img, bg=ET_PANEL, bd=0).pack(side="left", padx=(0, 8))
        tk.Label(
            title_row,
            text="Desktop Overlays",
            bg=ET_PANEL,
            fg=ET_TEXT_BRIGHT,
            font=(UI_FONT, 14, "bold"),
        ).pack(side="left")

        self.update_check_btn = ETButton(
            title_row,
            text=f"v{__version__} · Check updates",
            command=lambda: self._start_update_check(manual=True),
            padx=10,
            pady=4,
            font_size=9,
        )
        self.update_check_btn.pack(side="right")

        tk.Label(
            head,
            text="Position every HUD element on your display, auto-record full trials, view 1–12 clock callout maps and sync recent form",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 9),
            anchor="w",
            justify="left",
            wraplength=WINDOW_WIDTH - 40,
        ).pack(fill="x", pady=(4, 0))

        # Collapsible 1-click update banner
        self.update_bar = tk.Frame(
            head,
            bg=ET_PANEL_2,
            padx=10,
            pady=6,
            highlightbackground=ET_GOOD,
            highlightthickness=1,
        )
        self.update_bar_lbl = tk.Label(
            self.update_bar,
            text="",
            bg=ET_PANEL_2,
            fg=ET_TEXT_BRIGHT,
            font=(UI_FONT, 9),
            anchor="w",
            justify="left",
        )
        self.update_bar_lbl.pack(side="left", fill="x", expand=True)
        self.update_apply_btn = ETButton(
            self.update_bar,
            text="Update & Restart",
            command=self._start_one_click_update,
            variant="signal",
            padx=10,
            pady=3,
            font_size=9,
        )
        self.update_apply_btn.pack(side="right", padx=(8, 0))
        tk.Frame(self._shell, bg=ET_BORDER, height=1).pack(fill="x")

        # 4. Content stack
        self._stack = tk.Frame(self._shell, bg=ET_BG)
        self._stack.pack(fill="both", expand=True)

        self._tab_pages["layout"] = self._build_layout_tab()
        self._tab_pages["recording"] = self._build_recording_tab()
        self._tab_pages["input_chase"] = self._build_input_chase_tab()
        self._tab_pages["history"] = self._build_history_tab()
        self._tab_pages["maps"] = self._build_maps_tab()

        # 5. Footer (.et-footer)
        tk.Frame(self._shell, bg=ET_BORDER, height=1).pack(fill="x")
        footer = tk.Frame(self._shell, bg=ET_PANEL, padx=16, pady=9)
        footer.pack(fill="x")

        self.status_lbl = tk.Label(
            footer,
            text=f"Changes apply live · press {self.config.settings_hotkey} anywhere to show/hide Settings",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 8),
            anchor="w",
        )
        self.status_lbl.pack(side="left", fill="x", expand=True)

        ETButton(footer, text="Done", command=self.hide, padx=12, pady=4).pack(side="right", padx=(6, 0))
        ETButton(
            footer,
            text="Quit overlay",
            command=self.on_quit,
            variant="danger",
            padx=12,
            pady=4,
        ).pack(side="right", padx=(6, 0))
        ETButton(footer, text="Reset defaults", command=self._reset, padx=12, pady=4).pack(side="right")

        self.select_tab("layout")

    def _start_win_drag(self, evt) -> None:
        self._win_drag_origin = (evt.x_root - self.window.winfo_x(), evt.y_root - self.window.winfo_y())

    def _do_win_drag(self, evt) -> None:
        if self._win_drag_origin is not None:
            nx = evt.x_root - self._win_drag_origin[0]
            ny = evt.y_root - self._win_drag_origin[1]
            self.window.geometry(f"+{nx}+{ny}")

    def _end_win_drag(self, _evt=None) -> None:
        self._win_drag_origin = None

    def _hover_tab(self, tab_id: str, hovered: bool) -> None:
        if tab_id == self._active_tab:
            return
        inner, lbl, bar = self._tab_widgets[tab_id]
        bg = ET_PANEL_2 if hovered else ET_PANEL
        fg = ET_TEXT_BRIGHT if hovered else ET_TEXT
        inner.configure(bg=bg)
        lbl.configure(bg=bg, fg=fg)
        bar.configure(bg=bg)

    def select_tab(self, tab_id: str) -> None:
        ETDropdown.close_active_popup()
        self._active_tab = tab_id
        for tid, (inner, lbl, bar) in self._tab_widgets.items():
            active = tid == tab_id
            bg = ET_BLOOD_ACTIVE_BG if active else ET_PANEL
            fg = ET_TEXT_BRIGHT if active else ET_TEXT
            inner.configure(bg=bg)
            lbl.configure(bg=bg, fg=fg)
            bar.configure(bg=ET_BLOOD if active else bg)
        for tid, page in self._tab_pages.items():
            if tid == tab_id:
                page.pack(fill="both", expand=True)
            else:
                page.pack_forget()
        if tab_id == "layout":
            self.redraw_canvas()

    # ── Space & Row Builders ─────────────────────────────────────────────────

    def _space(
        self,
        parent: tk.Widget,
        title: str,
        *,
        rubric: bool = False,
        right_builder: Callable[[tk.Frame], None] | None = None,
    ) -> tk.Frame:
        outer = tk.Frame(parent, bg=ET_PANEL)
        outer.pack(fill="x")

        head = tk.Frame(outer, bg=ET_PANEL_2, padx=16, pady=7)
        head.pack(fill="x")
        lbl_text = title.upper() if rubric else title
        lbl_fg = ET_TEXT_DIM if rubric else ET_TEXT_BRIGHT
        lbl_sz = 8 if rubric else 10
        tk.Label(
            head,
            text=lbl_text,
            bg=ET_PANEL_2,
            fg=lbl_fg,
            font=(UI_FONT, lbl_sz, "bold"),
            anchor="w",
        ).pack(side="left", fill="x", expand=True)
        if right_builder is not None:
            right_builder(head)

        tk.Frame(outer, bg=ET_BORDER, height=1).pack(fill="x")
        body = tk.Frame(outer, bg=ET_PANEL, padx=16, pady=11)
        body.pack(fill="x")
        tk.Frame(outer, bg=ET_BORDER, height=1).pack(fill="x")
        return body

    def _switch_row(self, parent: tk.Widget, label: str, field: str, *, pady: int = 3) -> tk.Frame:
        row = tk.Frame(parent, bg=ET_PANEL)
        row.pack(fill="x", pady=pady)
        sw = ETSwitch(
            row,
            initial=bool(getattr(self.config, field)),
            on_change=lambda val, f=field: self._on_switch_changed(f, val),
            bg_parent=ET_PANEL,
        )
        sw.pack(side="right", padx=(10, 0))
        lbl = tk.Label(row, text=label, bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w")
        lbl.pack(side="left", fill="x", expand=True)
        lbl.bind("<Button-1>", lambda _e, s=sw: s._toggle())
        self._switches.setdefault(field, []).append(sw)
        return row

    # ── Tab 1: Layout (Live-Verschieber 16:9 Canvas + Scales) ────────────────

    def _build_layout_tab(self) -> ETScrollFrame:
        page = ETScrollFrame(self._stack)
        box = page.body

        canvas_body = self._space(
            box,
            "Display layout · drag freely or click snap points",
            rubric=True,
            right_builder=lambda h: tk.Label(
                h,
                text="Hold Shift to bypass snap",
                bg=ET_PANEL_2,
                fg=ET_TEXT_DIM,
                font=(UI_FONT, 8),
            ).pack(side="right"),
        )

        mon_w, mon_h = self._monitor_size()
        self._canvas_w = CANVAS_WIDTH
        self._canvas_h = min(264, canvas_height_for_monitor(mon_w, mon_h, CANVAS_WIDTH))
        self.monitor_canvas = tk.Canvas(
            canvas_body,
            width=self._canvas_w,
            height=self._canvas_h,
            bg=ET_BG,
            highlightthickness=0,
            bd=0,
            cursor="hand2",
        )
        self.monitor_canvas.pack(anchor="center", pady=(0, 8))
        self.monitor_canvas.bind("<Motion>", self._on_canvas_motion)
        self.monitor_canvas.bind("<Leave>", self._on_canvas_leave)
        self.monitor_canvas.bind("<Button-1>", self._on_canvas_press)
        self.monitor_canvas.bind("<B1-Motion>", self._on_canvas_drag)
        self.monitor_canvas.bind("<ButtonRelease-1>", self._on_canvas_release)

        # Element selector tiles + live ON/OFF switches for ALL 6 HUD overlays
        sel_grid = tk.Frame(canvas_body, bg=ET_PANEL)
        sel_grid.pack(fill="x")
        for col in range(3):
            sel_grid.columnconfigure(col, weight=1, uniform="el_tiles")

        for idx, (item_id, label_text, _rgb) in enumerate(OVERLAY_ITEMS):
            tile = tk.Frame(
                sel_grid,
                bg=ET_PANEL_2,
                highlightbackground=ET_BORDER,
                highlightthickness=1,
            )
            tile.grid(row=idx // 3, column=idx % 3, sticky="ew", padx=2, pady=2)

            sel_wrap = tk.Frame(tile, bg=ET_PANEL_2, cursor="hand2")
            sel_wrap.pack(side="left", fill="both", expand=True)
            sel_bar = tk.Frame(sel_wrap, bg=ET_PANEL_2, height=2)
            sel_bar.pack(side="bottom", fill="x")
            sel_lbl = tk.Label(
                sel_wrap,
                text=label_text,
                bg=ET_PANEL_2,
                fg=ET_TEXT,
                font=(UI_FONT, 9, "bold"),
                pady=5,
                cursor="hand2",
            )
            sel_lbl.pack(fill="both", expand=True)
            self._item_select_btns[item_id] = (sel_wrap, sel_lbl, sel_bar)
            for w in (sel_wrap, sel_lbl, sel_bar):
                w.bind("<Button-1>", lambda _e, iid=item_id: self._select_item(iid))

            tk.Frame(tile, bg=ET_BORDER, width=1).pack(side="left", fill="y")

            field = OVERLAY_TOGGLE_FIELDS[item_id]
            sw_box = tk.Frame(tile, bg=ET_PANEL_2, padx=7)
            sw_box.pack(side="right", fill="y")
            sw = ETSwitch(
                sw_box,
                initial=bool(getattr(self.config, field)),
                on_change=lambda val, f=field: self._on_switch_changed(f, val),
                bg_parent=ET_PANEL_2,
            )
            sw.pack(expand=True)
            self._switches.setdefault(field, []).append(sw)

        # Unified Size & Global Shortcut Space
        size_body = self._space(
            box,
            "Scale & quick shortcut",
            rubric=True,
        )

        m_row = tk.Frame(size_body, bg=ET_PANEL)
        m_row.pack(fill="x", pady=(0, 6))
        tk.Label(
            m_row,
            text="Master scale (all)",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            width=17,
            anchor="w",
        ).pack(side="left")
        ETButton(
            m_row,
            text="1.0×",
            command=lambda: self.master_scale_slider.set(1.0, notify=True),
            padx=10,
            pady=3,
        ).pack(side="right", padx=(8, 0))
        self.master_scale_slider = ETSlider(
            m_row,
            low=0.6,
            high=2.0,
            step=0.05,
            digits=2,
            initial=self.config.master_scale,
            on_change=self._on_master_scale_changed,
        )
        self.master_scale_slider.pack(side="left", fill="x", expand=True, padx=(8, 0))

        i_row = tk.Frame(size_body, bg=ET_PANEL)
        i_row.pack(fill="x", pady=(0, 8))
        self.item_scale_lbl = tk.Label(
            i_row,
            text="Element: Input",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            width=17,
            anchor="w",
        )
        self.item_scale_lbl.pack(side="left")
        ETButton(
            i_row,
            text="Match all",
            command=self._on_equalize_scales_clicked,
            padx=10,
            pady=3,
        ).pack(side="right", padx=(8, 0))
        self.item_scale_slider = ETSlider(
            i_row,
            low=0.6,
            high=2.0,
            step=0.05,
            digits=2,
            initial=self.config.scale,
            on_change=self._on_item_scale_changed,
        )
        self.item_scale_slider.pack(side="left", fill="x", expand=True, padx=(8, 0))

        hk_row = tk.Frame(size_body, bg=ET_PANEL)
        hk_row.pack(fill="x")
        tk.Label(
            hk_row,
            text="Show / hide Settings shortcut (global)",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            anchor="w",
        ).pack(side="left", fill="x", expand=True)
        settings_hk_dd = ETDropdown(
            hk_row,
            options=list(F_KEYS),
            selected=F_KEYS.index(self.config.settings_hotkey) if self.config.settings_hotkey in F_KEYS else 7,
            on_select=lambda i: self._on_hotkey_changed("settings_hotkey", i),
            width_chars=6,
        )
        settings_hk_dd.pack(side="right")
        self._hotkey_dropdowns["settings_hotkey"] = settings_hk_dd

        return page

    # ── Tab 2: Recording ─────────────────────────────────────────────────────

    def _build_recording_tab(self) -> ETScrollFrame:
        page = ETScrollFrame(self._stack)
        box = page.body

        auto_body = self._space(box, "Automatic trial capture (OBS WebSocket v5)")
        self._switch_row(auto_body, "Show recording badge & enable hotkey", "show_recording")
        self._switch_row(auto_body, "Auto-record from Dead by Daylight WASAPI audio", "record_auto_audio")

        mode_row = tk.Frame(auto_body, bg=ET_PANEL)
        mode_row.pack(fill="x", pady=(6, 4))
        tk.Label(mode_row, text="Start capture on", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", fill="x", expand=True
        )
        self.auto_start_dropdown = ETDropdown(
            mode_row,
            options=list(AUTO_START_LABELS),
            selected=0,
            on_select=self._on_auto_start_changed,
        )
        self.auto_start_dropdown.pack(side="right")

        min_row = tk.Frame(auto_body, bg=ET_PANEL)
        min_row.pack(fill="x", pady=(6, 4))
        tk.Label(
            min_row,
            text="Auto-delete clips shorter than (min, 0 = off)",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            anchor="w",
        ).pack(side="left", padx=(0, 10))
        self.record_min_slider = ETSlider(
            min_row,
            low=0.0,
            high=10.0,
            step=0.5,
            digits=1,
            initial=round(self.config.record_min_seconds / 60.0, 1),
            on_change=self._on_record_min_changed,
        )
        self.record_min_slider.pack(side="right", fill="x", expand=True)

        tk.Label(
            auto_body,
            text="Enable OBS Studio → Tools → WebSocket Server Settings (port 4455). Stops when leaving the post-trial tally screen — dodged lobbies and short clips below the threshold are discarded automatically.",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 8),
            anchor="w",
            justify="left",
            wraplength=WINDOW_WIDTH - 56,
        ).pack(fill="x", pady=(4, 0))

        ctrl_body = self._space(box, "Manual override & duration cues")

        hk_row = tk.Frame(ctrl_body, bg=ET_PANEL)
        hk_row.pack(fill="x", pady=(0, 6))
        tk.Label(hk_row, text="Manual start / stop hotkey", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", fill="x", expand=True
        )
        rec_dd = ETDropdown(
            hk_row,
            options=list(F_KEYS),
            selected=0,
            on_select=lambda idx: self._on_hotkey_changed("record_toggle_key", idx),
            width_chars=6,
        )
        rec_dd.pack(side="right")
        self._hotkey_dropdowns["record_toggle_key"] = rec_dd

        warn_row = tk.Frame(ctrl_body, bg=ET_PANEL)
        warn_row.pack(fill="x", pady=(4, 4))
        tk.Label(warn_row, text="Amber duration cue after (minutes)", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", padx=(0, 10)
        )
        self.record_warn_slider = ETSlider(
            warn_row,
            low=1,
            high=30,
            step=1,
            digits=0,
            initial=self.config.record_warn_minutes,
            on_change=self._on_record_warn_changed,
        )
        self.record_warn_slider.pack(side="right", fill="x", expand=True)

        idle_row = tk.Frame(ctrl_body, bg=ET_PANEL)
        idle_row.pack(fill="x", pady=(4, 0))
        tk.Label(
            idle_row,
            text="Pulse idle reminder after (seconds, manual mode)",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            anchor="w",
        ).pack(side="left", padx=(0, 10))
        self.record_idle_slider = ETSlider(
            idle_row,
            low=15,
            high=600,
            step=15,
            digits=0,
            initial=self.config.record_idle_remind_sec,
            on_change=self._on_record_idle_changed,
        )
        self.record_idle_slider.pack(side="right", fill="x", expand=True)

        return page

    # ── Tab 3: Input & Chase ─────────────────────────────────────────────────

    def _build_input_chase_tab(self) -> ETScrollFrame:
        page = ETScrollFrame(self._stack)
        box = page.body

        style_body = self._space(box, "Input HUD & surface")
        self._switch_row(style_body, "Show input overlay", "show_input", pady=2)

        layout_row = tk.Frame(style_body, bg=ET_PANEL)
        layout_row.pack(fill="x", pady=(6, 4))
        tk.Label(
            layout_row,
            text="Input layout",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            anchor="w",
        ).pack(side="left", fill="x", expand=True)
        self.input_mode_dropdown = ETDropdown(
            layout_row,
            options=list(INPUT_MODE_LABELS),
            selected=0,
            on_select=self._on_input_mode_changed,
        )
        self.input_mode_dropdown.pack(side="right")

        # Official Entity Tracker accent swatches + hex entry
        sw_row = tk.Frame(style_body, bg=ET_PANEL)
        sw_row.pack(fill="x", pady=(8, 8))
        for color in SWATCHES:
            frame = tk.Frame(
                sw_row,
                bg=color,
                width=24,
                height=24,
                highlightbackground=ET_BORDER,
                highlightthickness=1,
                cursor="hand2",
            )
            frame.pack_propagate(False)
            frame.pack(side="left", padx=(0, 7))
            frame.bind("<Button-1>", lambda _e, col=color: self._on_swatch_clicked(col))
            self._swatch_frames.append((color, frame))

        self.hex_var = tk.StringVar(value=self.config.accent)
        hex_wrap = tk.Frame(sw_row, bg=ET_PANEL_2, highlightbackground=ET_BORDER_STRONG, highlightthickness=1)
        hex_wrap.pack(side="right")
        self.hex_entry = tk.Entry(
            hex_wrap,
            textvariable=self.hex_var,
            width=9,
            bg=ET_PANEL_2,
            fg=ET_TEXT_BRIGHT,
            insertbackground=ET_TEXT_BRIGHT,
            font=(MONO_FONT, 9),
            relief="flat",
            bd=4,
        )
        self.hex_entry.pack()
        self.hex_var.trace_add("write", self._on_hex_changed)

        alpha_row = tk.Frame(style_body, bg=ET_PANEL)
        alpha_row.pack(fill="x", pady=(2, 8))
        tk.Label(alpha_row, text="Card background opacity (%)", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", padx=(0, 10)
        )
        self.alpha_slider = ETSlider(
            alpha_row,
            low=0,
            high=100,
            step=1,
            digits=0,
            initial=round(self.config.panel_alpha * 100),
            on_change=self._on_alpha_changed,
        )
        self.alpha_slider.pack(side="right", fill="x", expand=True)

        tog_grid = tk.Frame(style_body, bg=ET_PANEL)
        tog_grid.pack(fill="x")
        tog_grid.columnconfigure(0, weight=1, uniform="in_togs")
        tog_grid.columnconfigure(1, weight=1, uniform="in_togs")
        input_toggles = (
            ("Number row 1–5", "show_numbers"),
            ("Killer keys (Q · R · CTRL · ALT)", "show_extra_keys"),
            ("Mouse cluster", "show_mouse"),
            ("Scroll wheel & M3 indicator", "show_scroll"),
            ("Thumb button M4 (Back)", "show_m4"),
            ("Thumb button M5 (Forward)", "show_m5"),
        )
        for idx, (lbl_txt, field) in enumerate(input_toggles):
            cell = tk.Frame(tog_grid, bg=ET_PANEL)
            cell.grid(row=idx // 2, column=idx % 2, sticky="ew", padx=(0 if idx % 2 == 0 else 12, 0), pady=3)
            self._switch_row(cell, lbl_txt, field, pady=0)
        self._kbm_tog_grid = tog_grid

        self._controller_hint_lbl = tk.Label(
            style_body,
            text="Passive controller overlay — supports Xbox (XInput), Steam Input, DS4Windows & native USB/BT PlayStation controllers.",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 8),
            anchor="w",
            justify="left",
            wraplength=WINDOW_WIDTH - 56,
        )

        # Custom Keybinds space (wrapped so switching to controller hides it cleanly)
        self._kbm_binds_holder = tk.Frame(box, bg=ET_BG)
        self._kbm_binds_holder.pack(fill="x")
        binds_body = self._space(
            self._kbm_binds_holder,
            "Custom keybinds · remap displayed keycaps",
            rubric=True,
            right_builder=lambda h: ETButton(
                h,
                text="Reset binds",
                command=self._on_reset_keybinds_clicked,
                padx=10,
                pady=2,
                font_size=8,
            ).pack(side="right"),
        )
        binds_grid = tk.Frame(binds_body, bg=ET_PANEL)
        binds_grid.pack(fill="x")
        binds_grid.columnconfigure(0, weight=1, uniform="kb_cols")
        binds_grid.columnconfigure(1, weight=1, uniform="kb_cols")
        for idx, slot in enumerate(REBINDABLE_SLOTS):
            cell = tk.Frame(binds_grid, bg=ET_PANEL)
            cell.grid(row=idx // 2, column=idx % 2, sticky="ew", padx=(0 if idx % 2 == 0 else 14, 0), pady=3)
            tk.Label(
                cell,
                text=SLOT_LABELS.get(slot, slot),
                bg=ET_PANEL,
                fg=ET_TEXT,
                font=(UI_FONT, 9),
                anchor="w",
            ).pack(side="left", fill="x", expand=True)
            dd = ETDropdown(
                cell,
                options=list(BINDABLE_KEYS),
                selected=0,
                on_select=lambda i, s=slot: self._on_keybind_changed(s, i),
                width_chars=6,
            )
            dd.pack(side="right")
            self._keybind_dropdowns[slot] = dd

        # Chase stopwatch space
        self._chase_holder = tk.Frame(box, bg=ET_BG)
        self._chase_holder.pack(fill="x")
        chase_body = self._space(self._chase_holder, "Chase stopwatch")
        self._switch_row(chase_body, "Show Chase Timer overlay", "show_chase")
        for lbl_txt, field in (
            ("Start / stop hotkey", "chase_toggle_key"),
            ("Cancel current chase", "chase_cancel_key"),
            ("Reset session history", "chase_reset_key"),
        ):
            r = tk.Frame(chase_body, bg=ET_PANEL)
            r.pack(fill="x", pady=3)
            tk.Label(r, text=lbl_txt, bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
                side="left", fill="x", expand=True
            )
            if field == "chase_reset_key":
                ETButton(r, text="Clear now", command=self._on_clear_chases_clicked, padx=10, pady=3).pack(
                    side="right", padx=(8, 0)
                )
            dd = ETDropdown(
                r,
                options=list(F_KEYS),
                selected=0,
                on_select=lambda i, f=field: self._on_hotkey_changed(f, i),
                width_chars=6,
            )
            dd.pack(side="right")
            self._hotkey_dropdowns[field] = dd

        cl_row = tk.Frame(chase_body, bg=ET_PANEL)
        cl_row.pack(fill="x", pady=(6, 4))
        tk.Label(cl_row, text="Recent chase chips shown", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", padx=(0, 10)
        )
        self.chase_limit_slider = ETSlider(
            cl_row,
            low=1,
            high=15,
            step=1,
            digits=0,
            initial=self.config.chase_limit,
            on_change=self._on_chase_limit_changed,
        )
        self.chase_limit_slider.pack(side="right", fill="x", expand=True)
        self._switch_row(chase_body, "Summary strip (# · avg · best)", "chase_stats")

        return page

    # ── Tab 4: Recent Form ───────────────────────────────────────────────────

    def _build_history_tab(self) -> ETScrollFrame:
        page = ETScrollFrame(self._stack)
        box = page.body

        tok_body = self._space(box, "Entity Tracker account link")
        tok_row = tk.Frame(tok_body, bg=ET_PANEL)
        tok_row.pack(fill="x")

        ent_wrap = tk.Frame(tok_row, bg=ET_PANEL_2, highlightbackground=ET_BORDER_STRONG, highlightthickness=1)
        ent_wrap.pack(side="left", fill="x", expand=True, padx=(0, 8))
        self.token_entry = tk.Entry(
            ent_wrap,
            show="•",
            bg=ET_PANEL_2,
            fg=ET_TEXT_BRIGHT,
            insertbackground=ET_TEXT_BRIGHT,
            font=(MONO_FONT, 9),
            relief="flat",
            bd=5,
        )
        self.token_entry.pack(fill="x")
        self.token_entry.bind("<Return>", lambda _e: self._on_token_save_clicked())

        self.token_clear_btn = ETButton(
            tok_row,
            text="Remove",
            command=self._on_token_clear_clicked,
            variant="danger",
            padx=10,
            pady=5,
        )
        self.token_clear_btn.pack(side="right")

        self.token_save_btn = ETButton(
            tok_row,
            text="Save to keyring",
            command=self._on_token_save_clicked,
            padx=10,
            pady=5,
        )
        self.token_save_btn.pack(side="right", padx=(0, 6))

        self.history_status_lbl = tk.Label(
            tok_body,
            text="",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 8),
            anchor="w",
            justify="left",
            wraplength=WINDOW_WIDTH - 56,
        )
        self.history_status_lbl.pack(fill="x", pady=(6, 0))

        disp_body = self._space(box, "Recent form strip")
        self._switch_row(disp_body, "Show Recent Form strip overlay", "show_history")

        role_row = tk.Frame(disp_body, bg=ET_PANEL)
        role_row.pack(fill="x", pady=(6, 4))
        tk.Label(role_row, text="Match role filter", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", fill="x", expand=True
        )
        self.history_role_dropdown = ETDropdown(
            role_row,
            options=list(HISTORY_ROLE_LABELS),
            selected=0,
            on_select=self._on_history_role_changed,
        )
        self.history_role_dropdown.pack(side="right")

        pal_row = tk.Frame(disp_body, bg=ET_PANEL)
        pal_row.pack(fill="x", pady=(6, 4))
        tk.Label(pal_row, text="Result colours", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", fill="x", expand=True
        )
        self.palette_dropdown = ETDropdown(
            pal_row,
            options=list(PALETTE_LABELS),
            selected=0,
            on_select=self._on_palette_changed,
        )
        self.palette_dropdown.pack(side="right")

        lim_row = tk.Frame(disp_body, bg=ET_PANEL)
        lim_row.pack(fill="x", pady=(6, 4))
        tk.Label(lim_row, text="Trials shown", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", padx=(0, 10)
        )
        self.history_limit_slider = ETSlider(
            lim_row,
            low=5,
            high=45,
            step=1,
            digits=0,
            initial=self.config.history_limit,
            on_change=self._on_history_limit_changed,
        )
        self.history_limit_slider.pack(side="right", fill="x", expand=True)
        self._switch_row(disp_body, "Show header (Recent form · W–L)", "history_header")

        stats_body = self._space(box, "Home stats & streaks board")
        self._switch_row(stats_body, "Show Home Stats Board overlay", "show_stats")

        period_row = tk.Frame(stats_body, bg=ET_PANEL)
        period_row.pack(fill="x", pady=(6, 4))
        tk.Label(
            period_row,
            text="Stats timeframe (requires read:stats for all-time)",
            bg=ET_PANEL,
            fg=ET_TEXT,
            font=(UI_FONT, 10),
            anchor="w",
        ).pack(side="left", fill="x", expand=True)
        self.stats_period_dropdown = ETDropdown(
            period_row,
            options=list(STATS_PERIOD_LABELS),
            selected=0,
            on_select=self._on_stats_period_changed,
        )
        self.stats_period_dropdown.pack(side="right")

        self._switch_row(stats_body, "Overall streak (Current · High / Low)", "stats_show_overall")
        self._switch_row(stats_body, "Survivor streak & escape % (High / Low)", "stats_show_survivor")
        self._switch_row(stats_body, "Killer streak & win % (High / Low)", "stats_show_killer")
        self._switch_row(stats_body, "Recent Survivor & Recent Killer form strips", "stats_show_recent_roles")
        self._switch_row(stats_body, "Today's session card (W–L · Best run)", "stats_show_session")

        return page

    # ── Tab 5: Callouts ──────────────────────────────────────────────────────

    def _build_maps_tab(self) -> ETScrollFrame:
        page = ETScrollFrame(self._stack)
        box = page.body

        cfg_body = self._space(box, "Comp clock callout overlay")
        self._switch_row(cfg_body, "Show map callout overlay", "show_map")
        self._switch_row(cfg_body, "Auto-detect map on trial spawn (audio + lower-third OCR)", "map_auto_detect")
        self._switch_row(cfg_body, "Include Custom / Comp map variants", "map_custom_variants")

        style_row = tk.Frame(cfg_body, bg=ET_PANEL)
        style_row.pack(fill="x", pady=(6, 4))
        tk.Label(style_row, text="Display style", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", fill="x", expand=True
        )
        self.map_display_dropdown = ETDropdown(
            style_row,
            options=list(MAP_DISPLAY_LABELS),
            selected=0,
            on_select=self._on_map_display_mode_changed,
        )
        self.map_display_dropdown.pack(side="right")

        ma_row = tk.Frame(cfg_body, bg=ET_PANEL)
        ma_row.pack(fill="x", pady=(6, 4))
        tk.Label(ma_row, text="Map backdrop opacity (%)", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
            side="left", padx=(0, 10)
        )
        self.map_alpha_slider = ETSlider(
            ma_row,
            low=0,
            high=100,
            step=1,
            digits=0,
            initial=round(self.config.map_alpha * 100),
            on_change=self._on_map_alpha_changed,
        )
        self.map_alpha_slider.pack(side="right", fill="x", expand=True)

        for lbl_txt, field in (
            ("Type-to-filter picker hotkey", "map_picker_key"),
            ("Cycle display mode hotkey", "map_mode_cycle_key"),
        ):
            r = tk.Frame(cfg_body, bg=ET_PANEL)
            r.pack(fill="x", pady=3)
            tk.Label(r, text=lbl_txt, bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), anchor="w").pack(
                side="left", fill="x", expand=True
            )
            dd = ETDropdown(
                r,
                options=list(F_KEYS),
                selected=0,
                on_select=lambda i, f=field: self._on_hotkey_changed(f, i),
                width_chars=6,
            )
            dd.pack(side="right")
            self._hotkey_dropdowns[field] = dd

        prev_body = self._space(box, "Live map preview & override")
        realm_names = (
            [r.name for r in self.map_catalog.realms]
            if (self.map_catalog and self.map_catalog.realms)
            else ["No realms loaded"]
        )

        r_row = tk.Frame(prev_body, bg=ET_PANEL)
        r_row.pack(fill="x", pady=3)
        tk.Label(r_row, text="Realm", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), width=10, anchor="w").pack(side="left")
        self.map_realm_dropdown = ETDropdown(
            r_row,
            options=realm_names,
            selected=0,
            on_select=self._on_preview_realm_changed,
        )
        self.map_realm_dropdown.pack(side="right", fill="x", expand=True)

        m_row = tk.Frame(prev_body, bg=ET_PANEL)
        m_row.pack(fill="x", pady=3)
        tk.Label(m_row, text="Map", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), width=10, anchor="w").pack(side="left")
        self.map_name_dropdown = ETDropdown(
            m_row,
            options=["—"],
            selected=0,
            on_select=self._on_preview_map_changed,
        )
        self.map_name_dropdown.pack(side="right", fill="x", expand=True)

        v_row = tk.Frame(prev_body, bg=ET_PANEL)
        v_row.pack(fill="x", pady=3)
        tk.Label(v_row, text="Variant", bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 10), width=10, anchor="w").pack(side="left")
        self.map_variant_dropdown = ETDropdown(
            v_row,
            options=["I"],
            selected=0,
            on_select=self._on_preview_variant_changed,
        )
        self.map_variant_dropdown.pack(side="right", fill="x", expand=True)

        act_row = tk.Frame(prev_body, bg=ET_PANEL)
        act_row.pack(fill="x", pady=(8, 4))
        ETButton(act_row, text="180° Flip", command=self._on_map_flip_clicked, padx=12, pady=4).pack(
            side="left", padx=(0, 8)
        )
        ETButton(act_row, text="Waiting (idle)", command=self._on_map_idle_clicked, padx=12, pady=4).pack(
            side="left", padx=(0, 8)
        )
        ETButton(act_row, text="Scan banner now", command=self._on_map_rescan_clicked, padx=12, pady=4).pack(side="left")

        self.map_status_lbl = tk.Label(
            prev_body,
            text="Waiting for trial",
            bg=ET_PANEL,
            fg=ET_TEXT_DIM,
            font=(UI_FONT, 8),
            anchor="w",
            justify="left",
            wraplength=WINDOW_WIDTH - 56,
        )
        self.map_status_lbl.pack(fill="x", pady=(4, 0))

        ref_body = self._space(box, "Numpad blind controls (in-game)")
        ref_grid = tk.Frame(ref_body, bg=ET_PANEL)
        ref_grid.pack(fill="x")
        ref_grid.columnconfigure(0, weight=1, uniform="np_cols")
        ref_grid.columnconfigure(1, weight=1, uniform="np_cols")
        for idx, (keys_txt, desc_txt) in enumerate(NUMPAD_BINDINGS):
            cell = tk.Frame(ref_grid, bg=ET_PANEL)
            cell.grid(row=idx // 2, column=idx % 2, sticky="ew", padx=(0 if idx % 2 == 0 else 12, 0), pady=2)
            tk.Label(
                cell,
                text=keys_txt,
                bg=ET_PANEL,
                fg=ET_TEXT_DIM,
                font=(MONO_FONT, 8, "bold"),
                width=11,
                anchor="w",
            ).pack(side="left")
            tk.Label(cell, text=desc_txt, bg=ET_PANEL, fg=ET_TEXT, font=(UI_FONT, 8), anchor="w").pack(side="left")

        return page

    # ── Shared Cairo 16:9 Live-Verschieber Monitor Canvas ────────────────────

    def redraw_canvas(self) -> None:
        if not self.window.winfo_exists():
            return
        mon_w, mon_h = self._monitor_size()
        target_h = min(264, canvas_height_for_monitor(mon_w, mon_h, self._canvas_w))
        if target_h != self._canvas_h:
            self._canvas_h = target_h
            self.monitor_canvas.configure(height=target_h)
        dims = self._get_overlay_dimensions()
        png = render_cairo_to_png_bytes(
            self._canvas_w,
            self._canvas_h,
            lambda cr, w, h: draw_monitor_canvas(
                cr,
                w,
                h,
                config=self.config,
                mon_w=mon_w,
                mon_h=mon_h,
                dims=dims,
                selected_item=self._selected_item,
                hover_item=self._hover_item,
                hover_snap=self._hover_snap,
            ),
        )
        img = tk.PhotoImage(data=png)
        self._img_refs["monitor_canvas"] = img
        self.monitor_canvas.delete("all")
        self.monitor_canvas.create_image(0, 0, anchor="nw", image=img)

    def _on_canvas_motion(self, evt) -> None:
        if self._drag_item is not None:
            return
        mon_w, mon_h = self._monitor_size()
        dims = self._get_overlay_dimensions()
        hit_item = hit_test_canvas_item(
            self.config,
            float(evt.x),
            float(evt.y),
            float(self._canvas_w),
            float(self._canvas_h),
            mon_w,
            mon_h,
            dims,
            self._selected_item,
        )
        hit_snap = None if hit_item else hit_test_canvas_snap(
            float(evt.x), float(evt.y), float(self._canvas_w), float(self._canvas_h)
        )
        if hit_item != self._hover_item or hit_snap != self._hover_snap:
            self._hover_item = hit_item
            self._hover_snap = hit_snap
            self.redraw_canvas()

    def _on_canvas_leave(self, _evt=None) -> None:
        if self._hover_item is not None or self._hover_snap is not None:
            self._hover_item = None
            self._hover_snap = None
            self.redraw_canvas()

    def _on_canvas_press(self, evt) -> None:
        mon_w, mon_h = self._monitor_size()
        dims = self._get_overlay_dimensions()
        hit_item = hit_test_canvas_item(
            self.config,
            float(evt.x),
            float(evt.y),
            float(self._canvas_w),
            float(self._canvas_h),
            mon_w,
            mon_h,
            dims,
            self._selected_item,
        )
        if hit_item is not None:
            self._select_item(hit_item)
            self._drag_item = hit_item
            self._drag_start_px = (float(evt.x), float(evt.y))
            win_w, win_h = dims[hit_item]
            ox, oy = item_origin(self.config, hit_item, mon_w, mon_h, win_w, win_h)
            self._drag_start_origin = (float(ox), float(oy))
            return

        snap = hit_test_canvas_snap(float(evt.x), float(evt.y), float(self._canvas_w), float(self._canvas_h))
        if snap is not None:
            self._drag_item = None
            win_w, win_h = dims[self._selected_item]
            ox, oy = anchor_origin(snap, mon_w, mon_h, win_w, win_h, SNAP_EDGE_MARGIN_PX)
            rx, ry = origin_to_ratios(ox, oy, mon_w, mon_h, win_w, win_h)
            set_item_ratios(self.config, self._selected_item, rx, ry)
            self.redraw_canvas()
            self.on_change(f"pos_{self._selected_item}")

    def _on_canvas_drag(self, evt) -> None:
        if self._drag_item is None:
            return
        mon_w, mon_h = self._monitor_size()
        win_w, win_h = self._get_overlay_dimensions()[self._drag_item]
        offset_x = float(evt.x) - self._drag_start_px[0]
        offset_y = float(evt.y) - self._drag_start_px[1]
        shift_held = bool(getattr(evt, "state", 0) & 0x0001)
        rx, ry = compute_canvas_drag_ratios(
            self._drag_start_origin,
            offset_x,
            offset_y,
            float(self._canvas_w),
            float(self._canvas_h),
            mon_w,
            mon_h,
            win_w,
            win_h,
            shift_held=shift_held,
        )
        set_item_ratios(self.config, self._drag_item, rx, ry)
        self.redraw_canvas()
        self.on_change(f"pos_{self._drag_item}")

    def _on_canvas_release(self, _evt=None) -> None:
        self._drag_item = None

    # ── Control Loading & Event Handlers ─────────────────────────────────────

    def _monitor_labels(self) -> list[str]:
        labels = ["Active display"]
        for name in self.monitor_names:
            if name not in labels:
                labels.append(name)
        if self.config.output and self.config.output not in labels:
            labels.append(self.config.output)
        return labels

    def _select_item(self, item_id: str) -> None:
        self._selected_item = item_id
        for iid, (wrap, lbl, bar) in self._item_select_btns.items():
            active = iid == item_id
            bg = ET_BLOOD_ACTIVE_BG if active else ET_PANEL_2
            fg = ET_TEXT_BRIGHT if active else ET_TEXT
            wrap.configure(bg=bg)
            lbl.configure(bg=bg, fg=fg)
            bar.configure(bg=ET_BLOOD if active else bg)

        names = {
            "input": "Input",
            "history": "Form",
            "stats": "Stats",
            "chase": "Chase",
            "record": "REC",
            "map": "Map",
        }
        self.item_scale_lbl.configure(text=f"Element: {names.get(item_id, item_id)}")
        self._updating = True
        try:
            self.item_scale_slider.set(get_item_scale(self.config, item_id), notify=False)
        finally:
            self._updating = False
        self.redraw_canvas()

    def _load_controls(self) -> None:
        self._updating = True
        try:
            labels = self._monitor_labels()
            self.monitor_dropdown.set_options(labels, 0 if not self.config.output else labels.index(self.config.output))
            self.master_scale_slider.set(self.config.master_scale)
            self.item_scale_slider.set(get_item_scale(self.config, self._selected_item))
            self.alpha_slider.set(round(self.config.panel_alpha * 100))
            self.map_alpha_slider.set(round(self.config.map_alpha * 100))
            md_idx = (
                MAP_DISPLAY_MODES.index(self.config.map_display_mode)
                if self.config.map_display_mode in MAP_DISPLAY_MODES
                else 0
            )
            self.map_display_dropdown.set_selected(md_idx)
            self.history_limit_slider.set(self.config.history_limit)
            self.chase_limit_slider.set(self.config.chase_limit)
            self.record_warn_slider.set(self.config.record_warn_minutes)
            self.record_idle_slider.set(self.config.record_idle_remind_sec)
            self.record_min_slider.set(round(self.config.record_min_seconds / 60.0, 1))

            as_idx = (
                AUTO_START_MODES.index(self.config.record_auto_start)
                if self.config.record_auto_start in AUTO_START_MODES
                else 0
            )
            self.auto_start_dropdown.set_selected(as_idx)

            im_idx = (
                INPUT_MODES.index(self.config.input_mode)
                if self.config.input_mode in INPUT_MODES
                else 0
            )
            self.input_mode_dropdown.set_selected(im_idx)
            self._sync_input_mode_ui()

            for field, dd in self._hotkey_dropdowns.items():
                val = getattr(self.config, field)
                dd.set_selected(F_KEYS.index(val) if val in F_KEYS else 0)
            for slot, dd in self._keybind_dropdowns.items():
                bound = self.config.bound_key(slot)
                dd.set_selected(BINDABLE_KEYS.index(bound) if bound in BINDABLE_KEYS else 0)
            role_idx = (
                HISTORY_ROLES.index(self.config.history_role)
                if self.config.history_role in HISTORY_ROLES
                else 0
            )
            self.history_role_dropdown.set_selected(role_idx)
            pal_idx = (
                PALETTES.index(self.config.history_palette)
                if self.config.history_palette in PALETTES
                else 0
            )
            self.palette_dropdown.set_selected(pal_idx)
            period_idx = (
                STATS_PERIODS.index(self.config.stats_period)
                if self.config.stats_period in STATS_PERIODS
                else 0
            )
            self.stats_period_dropdown.set_selected(period_idx)

            for field, switches in self._switches.items():
                val = bool(getattr(self.config, field))
                for sw in switches:
                    sw.set(val, notify=False)

            self.hex_var.set(self.config.accent)
            self._highlight_swatch(self.config.accent)
            self.status_lbl.configure(
                text=f"Changes apply live · press {self.config.settings_hotkey} anywhere to show/hide Settings"
            )
            self._refresh_token_ui(self._initial_history_status)
            self.refresh_map_preview()
        finally:
            self._updating = False
        self._select_item(self._selected_item)

    def _sync_input_mode_ui(self) -> None:
        is_kbm = self.config.input_mode == "kbm"
        if is_kbm:
            if not self._kbm_tog_grid.winfo_manager():
                self._kbm_tog_grid.pack(fill="x")
            if self._controller_hint_lbl.winfo_manager():
                self._controller_hint_lbl.pack_forget()
            if not self._kbm_binds_holder.winfo_manager():
                self._kbm_binds_holder.pack(fill="x", before=self._chase_holder)
        else:
            if self._kbm_tog_grid.winfo_manager():
                self._kbm_tog_grid.pack_forget()
            if not self._controller_hint_lbl.winfo_manager():
                self._controller_hint_lbl.pack(fill="x", pady=(4, 0))
            if self._kbm_binds_holder.winfo_manager():
                self._kbm_binds_holder.pack_forget()

    def _on_input_mode_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(INPUT_MODES)):
            return
        self.config.input_mode = INPUT_MODES[idx]
        self._sync_input_mode_ui()
        self.redraw_canvas()
        self.on_change("input_mode")

    def sync_toggles_from_config(self) -> None:
        """Refresh switch states when toggled externally (e.g. from System Tray menu)."""
        if not self.window.winfo_exists():
            return
        self._updating = True
        try:
            for field, switches in self._switches.items():
                val = bool(getattr(self.config, field))
                for sw in switches:
                    sw.set(val, notify=False)
        finally:
            self._updating = False
        self.redraw_canvas()

    def _on_monitor_changed(self, idx: int) -> None:
        if self._updating:
            return
        labels = self._monitor_labels()
        if 0 <= idx < len(labels):
            self.config.output = "" if idx == 0 else labels[idx]
            self.on_change("output")
            self.redraw_canvas()

    def _on_switch_changed(self, field: str, val: bool) -> None:
        if self._updating:
            return
        setattr(self.config, field, bool(val))
        self._updating = True
        try:
            for sw in self._switches.get(field, ()):
                sw.set(bool(val), notify=False)
        finally:
            self._updating = False
        self.redraw_canvas()
        self.on_change(field)
        if field == "map_custom_variants":
            self.refresh_map_preview()

    def _on_master_scale_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.master_scale = round(val, 2)
        self.redraw_canvas()
        self.on_change("master_scale")

    def _on_item_scale_changed(self, val: float) -> None:
        if self._updating:
            return
        field = set_item_scale(self.config, self._selected_item, round(val, 2))
        self.redraw_canvas()
        self.on_change(field)

    def _on_equalize_scales_clicked(self) -> None:
        self.config.scale = 1.0
        self.config.history_scale = 1.0
        self.config.stats_scale = 1.0
        self.config.chase_scale = 1.0
        self.config.record_scale = 1.0
        self.config.map_scale = 1.0
        self._updating = True
        try:
            self.item_scale_slider.set(1.0)
        finally:
            self._updating = False
        self.redraw_canvas()
        self.on_change("all_scales")

    def _on_alpha_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.panel_alpha = round(val / 100.0, 2)
        self.on_change("panel_alpha")

    def _on_map_alpha_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.map_alpha = round(val / 100.0, 2)
        self.on_change("map_alpha")

    def _on_map_display_mode_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(MAP_DISPLAY_MODES)):
            return
        self.config.map_display_mode = MAP_DISPLAY_MODES[idx]
        self.on_change("map_display_mode")
        self.redraw_canvas()

    def _on_auto_start_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(AUTO_START_MODES)):
            return
        self.config.record_auto_start = AUTO_START_MODES[idx]
        self.on_change("record_auto_start")

    def _on_record_min_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.record_min_seconds = int(round(val * 60.0))
        self.on_change("record_min_seconds")

    def _on_record_warn_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.record_warn_minutes = int(round(val))
        self.on_change("record_warn_minutes")

    def _on_record_idle_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.record_idle_remind_sec = int(round(val))
        self.on_change("record_idle_remind_sec")

    def _on_chase_limit_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.chase_limit = int(round(val))
        self.redraw_canvas()
        self.on_change("chase_limit")

    def _on_history_limit_changed(self, val: float) -> None:
        if self._updating:
            return
        self.config.history_limit = int(round(val))
        self.redraw_canvas()
        self.on_change("history_limit")

    def _on_history_role_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(HISTORY_ROLES)):
            return
        self.config.history_role = HISTORY_ROLES[idx]
        self.redraw_canvas()
        self.on_change("history_role")

    def _on_stats_period_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(STATS_PERIODS)):
            return
        self.config.stats_period = STATS_PERIODS[idx]
        self.redraw_canvas()
        self.on_change("stats_period")

    def _on_palette_changed(self, idx: int) -> None:
        if self._updating or not (0 <= idx < len(PALETTES)):
            return
        self.config.history_palette = PALETTES[idx]
        self.on_change("history_palette")

    def _on_hotkey_changed(self, field: str, idx: int) -> None:
        if self._updating or not (0 <= idx < len(F_KEYS)):
            return
        setattr(self.config, field, F_KEYS[idx])
        if field == "settings_hotkey":
            self.status_lbl.configure(
                text=f"Changes apply live · press {self.config.settings_hotkey} anywhere to show/hide Settings"
            )
        self.on_change(field)

    def _on_keybind_changed(self, slot: str, idx: int) -> None:
        if self._updating or not (0 <= idx < len(BINDABLE_KEYS)):
            return
        target = BINDABLE_KEYS[idx]
        updated = dict(self.config.key_bindings)
        if target == slot:
            updated.pop(slot, None)
        else:
            updated[slot] = target
        self.config.key_bindings = normalize_key_bindings(updated)
        self.on_change("key_bindings")

    def _on_reset_keybinds_clicked(self) -> None:
        self.config.key_bindings = {}
        self._load_controls()
        self.on_change("key_bindings")

    def _on_clear_chases_clicked(self) -> None:
        if self.on_reset_chases is not None:
            self.on_reset_chases()
            self.redraw_canvas()

    def _highlight_swatch(self, color: str) -> None:
        low = color.lower()
        for sw_col, frame in self._swatch_frames:
            if sw_col.lower() == low:
                frame.configure(highlightbackground=ET_TEXT_BRIGHT, highlightthickness=2)
            else:
                frame.configure(highlightbackground=ET_BORDER, highlightthickness=1)

    def _on_swatch_clicked(self, color: str) -> None:
        self.config.accent = color
        self._updating = True
        try:
            self.hex_var.set(color)
            self._highlight_swatch(color)
        finally:
            self._updating = False
        self.redraw_canvas()
        self.on_change("accent")

    def _on_hex_changed(self, *_args) -> None:
        if self._updating:
            return
        val = self.hex_var.get().strip()
        if not HEX_RE.fullmatch(val) or val.lower() == self.config.accent.lower():
            return
        self.config.accent = val
        self._highlight_swatch(val)
        self.redraw_canvas()
        self.on_change("accent")

    # ── Token & Map Preview Controls ─────────────────────────────────────────

    def set_history_status(self, status: str, has_token: bool) -> None:
        self._has_saved_token = has_token
        self._initial_history_status = status
        if self.window.winfo_exists():
            self._refresh_token_ui(status)

    def _refresh_token_ui(self, status: str = "") -> None:
        if self._has_saved_token:
            self.live_pill_lbl.configure(text="■ API synced", fg=ET_TEXT, highlightbackground=ET_GOOD)
        else:
            self.live_pill_lbl.configure(text="□ Local mode", fg=ET_TEXT_DIM, highlightbackground=ET_BORDER)
        self.token_save_btn.set_enabled(self.keyring_available)
        self.token_clear_btn.set_enabled(self.keyring_available and self._has_saved_token)
        if status:
            self.history_status_lbl.configure(text=status)
        elif not self.keyring_available:
            self.history_status_lbl.configure(
                text="Windows Credential Manager unavailable — set ENTITY_TRACKER_TOKEN in your environment"
            )
        elif self._has_saved_token:
            self.history_status_lbl.configure(
                text="Stored in Windows Credential Manager — never written to config.toml"
            )
        else:
            self.history_status_lbl.configure(
                text="Create a personal token at app.entity-tracker.com › Settings › API tokens (scopes: read:matches + read:stats)"
            )

    def _on_token_save_clicked(self) -> None:
        raw = self.token_entry.get().strip()
        if not raw or self.on_save_token is None:
            return
        ok, msg = self.on_save_token(raw)
        if ok:
            self.token_entry.delete(0, "end")
            self._has_saved_token = True
            self.sync_toggles_from_config()
        self._refresh_token_ui(msg)

    def _on_token_clear_clicked(self) -> None:
        if self.on_clear_token is None:
            return
        self.token_entry.delete(0, "end")
        _ok, msg = self.on_clear_token()
        self._has_saved_token = False
        self._refresh_token_ui(msg)

    def refresh_map_preview(self, status_note: str = "") -> None:
        if not self.window.winfo_exists() or self.map_catalog is None or not self.map_catalog.realms or self.map_state is None:
            return
        was_upd = self._updating
        self._updating = True
        try:
            r_idx = max(0, min(len(self.map_catalog.realms) - 1, self.map_state.realm_idx))
            self.map_realm_dropdown.set_selected(r_idx)
            realm = self.map_catalog.realms[r_idx]

            map_labels = [m.name for m in realm.maps]
            m_idx = max(0, min(len(realm.maps) - 1, self.map_state.map_idx))
            self.map_name_dropdown.set_options(map_labels, m_idx)

            map_def = realm.maps[m_idx]
            if self.config.map_custom_variants:
                allowed = list(range(len(map_def.variants)))
            else:
                allowed = [i for i, v in enumerate(map_def.variants) if v.pool == "standard"] or [0]
            self._map_variant_indices = allowed
            var_labels = [
                f"{map_def.variants[i].label} · {map_def.variants[i].title} ({map_def.variants[i].pool})"
                for i in allowed
            ]
            pos = allowed.index(self.map_state.variant_idx) if self.map_state.variant_idx in allowed else 0
            self.map_variant_dropdown.set_options(var_labels, pos)

            snap = self.map_state.snapshot()
            if status_note:
                self.map_status_lbl.configure(text=status_note)
            elif snap.mode == "active" and snap.variant and snap.realm:
                flip_tag = " · 180° flipped" if snap.flipped_180 else ""
                self.map_status_lbl.configure(
                    text=f"Active: {snap.variant.title} ({snap.realm.short_name}){flip_tag}"
                )
            elif snap.mode == "hidden":
                self.map_status_lbl.configure(text="Hidden in trial (KP0 to show)")
            else:
                self.map_status_lbl.configure(
                    text=f"Waiting for trial · press {self.config.map_picker_key} or pick above"
                )
        finally:
            self._updating = was_upd

    def _enable_map_if_needed(self) -> None:
        if not self.config.show_map:
            self.config.show_map = True
            self.sync_toggles_from_config()
            self.on_change("show_map")

    def _on_preview_realm_changed(self, r_idx: int) -> None:
        if self._updating or self.map_catalog is None or self.map_state is None:
            return
        if 0 <= r_idx < len(self.map_catalog.realms):
            self.map_state.select_map(r_idx, 0, 0)
            self._enable_map_if_needed()
            self.refresh_map_preview()
            self.redraw_canvas()
            if self.on_map_action is not None:
                self.on_map_action("override")

    def _on_preview_map_changed(self, m_idx: int) -> None:
        if self._updating or self.map_catalog is None or self.map_state is None:
            return
        r_idx = self.map_state.realm_idx
        realm = self.map_catalog.realms[r_idx]
        if 0 <= m_idx < len(realm.maps):
            self.map_state.select_map(r_idx, m_idx, 0)
            self._enable_map_if_needed()
            self.refresh_map_preview()
            self.redraw_canvas()
            if self.on_map_action is not None:
                self.on_map_action("override")

    def _on_preview_variant_changed(self, sel: int) -> None:
        if self._updating or self.map_catalog is None or self.map_state is None:
            return
        if 0 <= sel < len(self._map_variant_indices):
            v_idx = self._map_variant_indices[sel]
            self.map_state.select_map(self.map_state.realm_idx, self.map_state.map_idx, v_idx)
            self._enable_map_if_needed()
            self.refresh_map_preview()
            self.redraw_canvas()
            if self.on_map_action is not None:
                self.on_map_action("override")

    def _on_map_flip_clicked(self) -> None:
        if self.map_state is None:
            return
        self.map_state.handle_numpad("KP5")
        self._enable_map_if_needed()
        self.refresh_map_preview()
        if self.on_map_action is not None:
            self.on_map_action("flip")

    def _on_map_idle_clicked(self) -> None:
        if self.map_state is None:
            return
        self.map_state.reset_idle()
        self.refresh_map_preview()
        self.redraw_canvas()
        if self.on_map_action is not None:
            self.on_map_action("idle")

    def _on_map_rescan_clicked(self) -> None:
        self._enable_map_if_needed()
        self.refresh_map_preview("Scanning lower-third trial banner…")
        if self.on_map_action is not None:
            self.on_map_action("rescan")

    # ── 1-Click GitHub Release Updater ───────────────────────────────────────

    def _start_update_check(self, *, manual: bool = False) -> None:
        if self._update_busy:
            return
        self._update_busy = True
        self.update_check_btn.set_enabled(False)
        self.update_check_btn.set_text(f"v{__version__} · Checking…")

        def _worker() -> None:
            info = check_for_update()

            def _done() -> None:
                self._update_busy = False
                self._update_info = info
                if not self.window.winfo_exists():
                    return
                self.update_check_btn.set_enabled(True)
                if info.error:
                    self.update_check_btn.set_text(f"v{__version__} · Check updates")
                    if manual:
                        self.update_bar_lbl.configure(text=info.error)
                        self.update_apply_btn.pack_forget()
                        self.update_bar.pack(fill="x", pady=(8, 0))
                elif info.update_available:
                    self.update_check_btn.set_text(f"v{__version__} → v{info.latest_version}")
                    self.update_bar_lbl.configure(
                        text=f"GitHub Release v{info.latest_version} available ({info.asset_name or 'package'} · SHA-256 verified)"
                    )
                    self.update_apply_btn.set_text(f"Update to v{info.latest_version}")
                    self.update_apply_btn.set_enabled(bool(info.asset_url))
                    self.update_apply_btn.pack(side="right", padx=(8, 0))
                    self.update_bar.pack(fill="x", pady=(8, 0))
                else:
                    self.update_check_btn.set_text(f"v{__version__} · Up to date")
                    if manual:
                        self.update_bar_lbl.configure(
                            text=f"Entity Tracker HUD v{__version__} matches latest GitHub Release (v{info.latest_version})."
                        )
                        self.update_apply_btn.pack_forget()
                        self.update_bar.pack(fill="x", pady=(8, 0))
                    else:
                        self.update_bar.pack_forget()

            self._ui_dispatch(_done)

        threading.Thread(target=_worker, name="win-hud-update-check", daemon=True).start()

    def _start_one_click_update(self) -> None:
        info = self._update_info
        if self._update_busy or info is None or not info.update_available:
            return
        self._update_busy = True
        self.update_check_btn.set_enabled(False)
        self.update_apply_btn.set_enabled(False)
        self.update_apply_btn.set_text("Updating…")

        def _prog(stage: str, _pct: float) -> None:
            self._ui_dispatch(lambda s=stage: self.window.winfo_exists() and self.update_bar_lbl.configure(text=s))

        def _worker() -> None:
            ok, msg = download_and_apply_update(info, on_progress=_prog)

            def _finish() -> None:
                self._update_busy = False
                if self.window.winfo_exists():
                    self.update_check_btn.set_enabled(True)
                    self.update_bar_lbl.configure(text=msg)
                if ok:
                    if msg.startswith("MSI"):
                        self.on_quit()
                    elif relaunch_hud():
                        self.on_quit()
                    elif self.window.winfo_exists():
                        self.update_apply_btn.set_text("Restart HUD")
                elif self.window.winfo_exists():
                    self.update_apply_btn.set_enabled(True)
                    self.update_apply_btn.set_text("Retry update")

            self._ui_dispatch(_finish)

        threading.Thread(target=_worker, name="win-hud-update-apply", daemon=True).start()

    # ── Reset Defaults ───────────────────────────────────────────────────────

    def _reset(self) -> None:
        defaults = Config()
        for field in (
            "output",
            "master_scale",
            "settings_hotkey",
            "anchor",
            "scale",
            "margin",
            "pos_x",
            "pos_y",
            "panel_alpha",
            "accent",
            "font",
            "show_input",
            "input_mode",
            "show_numbers",
            "show_extra_keys",
            "show_mouse",
            "show_m4",
            "show_m5",
            "show_scroll",
            "mouse_device",
            "keyboard_device",
            "controller_device",
            "show_history",
            "history_anchor",
            "history_scale",
            "history_margin",
            "history_pos_x",
            "history_pos_y",
            "history_limit",
            "history_palette",
            "history_header",
            "history_role",
            "show_stats",
            "stats_anchor",
            "stats_scale",
            "stats_margin",
            "stats_pos_x",
            "stats_pos_y",
            "stats_period",
            "stats_show_overall",
            "stats_show_survivor",
            "stats_show_killer",
            "stats_show_recent_roles",
            "stats_show_session",
            "show_chase",
            "chase_anchor",
            "chase_scale",
            "chase_margin",
            "chase_pos_x",
            "chase_pos_y",
            "chase_limit",
            "chase_stats",
            "chase_toggle_key",
            "chase_cancel_key",
            "chase_reset_key",
            "show_recording",
            "record_anchor",
            "record_scale",
            "record_margin",
            "record_pos_x",
            "record_pos_y",
            "record_toggle_key",
            "record_warn_minutes",
            "record_idle_remind_sec",
            "record_min_seconds",
            "record_auto_audio",
            "record_auto_start",
            "show_map",
            "map_anchor",
            "map_scale",
            "map_margin",
            "map_pos_x",
            "map_pos_y",
            "map_alpha",
            "map_display_mode",
            "map_picker_key",
            "map_mode_cycle_key",
            "map_auto_detect",
            "map_custom_variants",
        ):
            setattr(self.config, field, getattr(defaults, field))
        self.config.key_bindings = {}
        self._load_controls()
        self.on_change("reset")
