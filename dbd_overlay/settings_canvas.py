"""Shared OS-agnostic Cairo settings visuals, tokens & 16:9 drag-and-drop monitor canvas.

Used by both Linux GTK4 (`settings.py`) and Windows (`win_settings.py`) so the Settings
window, Entity Tracker sigil/HubMark, and interactive Live-Verschieber monitor canvas render
identically across platforms.
"""

from __future__ import annotations

import io
import math
import re
from collections.abc import Callable

import cairo

from .colors import parse_hex_color
from .config import Config
from .position import ANCHORS, anchor_origin, origin_to_ratios, resolve_origin
from .render import _draw_layout_text, _rounded_rect, draw_hud_sigil

WINDOW_WIDTH = 656
WINDOW_HEIGHT = 736
CANVAS_WIDTH = 592
SNAP_EDGE_MARGIN_PX = 16
SNAP_RADIUS_CANVAS_PX = 11.0

# Entity Tracker DESIGN.md v1.21 — Seamless Tiling Architecture palette tokens
ET_BG = "#09090b"
ET_TOPBAR = "#0a0a0c"
ET_PANEL = "#111114"
ET_PANEL_2 = "#18181c"
ET_PANEL_HI = "#232328"
ET_BORDER = "#26262c"
ET_BORDER_STRONG = "#666670"
ET_TEXT_BRIGHT = "#f7f7f9"
ET_TEXT = "#dedee3"
ET_TEXT_DIM = "#9d9da9"
ET_BLOOD = "#ff334b"
ET_BLOOD_DEEP = "#8b0a1a"
ET_BLOOD_ACTIVE_BG = "#3d1018"
ET_DANGER_HOVER_BG = "#2b0d13"
ET_ON_SIGNAL = "#0b0b0d"
ET_GOOD = "#4fd08a"
ET_LOSS = "#ff6b76"
ET_SURVIVOR = "#7fb2ff"
ET_AMBER = "#f0b243"
ET_LEARN = "#2ccfb8"

PALETTE_LABELS: tuple[str, ...] = (
    "Entity Tracker (Green / Red)",
    "Monochrome",
    "Colour-blind (Blue / Orange)",
)

AUTO_START_LABELS: tuple[str, ...] = (
    "Pre-trial lobby (includes chat & offerings)",
    "Trial loading screen (before camera pan)",
)

MAP_DISPLAY_LABELS: tuple[str, ...] = (
    "Box (Full card & legend)",
    "Map + Clock (Frameless)",
    "Minimal (Schematic only)",
)

INPUT_MODE_LABELS: tuple[str, ...] = (
    "Keyboard & Mouse",
    "Xbox Controller",
    "PlayStation Controller",
)

HISTORY_ROLE_LABELS: tuple[str, ...] = (
    "All trials (Survivor + Killer)",
    "Survivor only",
    "Killer only",
)

STATS_PERIOD_LABELS: tuple[str, ...] = (
    "All time",
    "Today",
    "This week",
    "Last week",
    "This month",
)

TAB_DEFS: tuple[tuple[str, str], ...] = (
    ("layout", "Layout"),
    ("recording", "Recording"),
    ("input_chase", "Input & chase"),
    ("history", "Recent form"),
    ("maps", "Callouts"),
)

# Canvas representation using official Entity Tracker semantic tokens
OVERLAY_ITEMS: tuple[tuple[str, str, tuple[float, float, float]], ...] = (
    ("input", "Input", (0.969, 0.969, 0.976)),     # --text-bright
    ("history", "Form", (0.498, 0.698, 1.000)),    # --survivor #7fb2ff
    ("stats", "Stats", (0.941, 0.698, 0.263)),     # --corrected #f0b243
    ("chase", "Chase", (0.710, 0.549, 1.000)),     # --hub-tracker #b58cff
    ("record", "REC", (1.000, 0.200, 0.294)),      # --blood #ff334b
    ("map", "Map", (0.173, 0.812, 0.722)),         # --hub-learn #2ccfb8
)

OVERLAY_TOGGLE_FIELDS: dict[str, str] = {
    "input": "show_input",
    "history": "show_history",
    "stats": "show_stats",
    "chase": "show_chase",
    "record": "show_recording",
    "map": "show_map",
}

# Swatches drawn directly from Entity Tracker DESIGN.md v1.21 palette
SWATCHES: tuple[str, ...] = (
    "#ff334b",  # --blood (Brand)
    "#4fd08a",  # --good
    "#7fb2ff",  # --survivor
    "#f0b243",  # --corrected
    "#b58cff",  # --hub-tracker
    "#2ccfb8",  # --hub-learn
    "#38c8e8",  # --hub-news
    "#c6e04a",  # --hub-play
    "#e6dcc3",  # --hub-community
    "#f7f7f9",  # --text-bright
)

SLOT_LABELS: dict[str, str] = {
    "Q": "Q · Power / Drop",
    "E": "E · Ability 1",
    "R": "R · Reload / Drop",
    "F": "F · Ability 2",
    "SHIFT": "SHIFT · Run",
    "CTRL": "CTRL · Crouch / Power",
    "ALT": "ALT · Secondary",
    "SPACE": "SPACE · Action / Vault",
}

NUMPAD_BINDINGS: tuple[tuple[str, str], ...] = (
    ("KP7 / KP9", "Prev / next Realm"),
    ("KP4 / KP6", "Prev / next Map"),
    ("KP1 / KP3", "Prev / next Variant"),
    ("KP5", "180° clock & shack flip"),
    ("KP8", "Scan spawn banner now"),
    ("KP0", "Hide / show in trial"),
    ("KP2", "Reset to waiting"),
    ("F5 / KP.", "Type-to-filter (1–5 pick)"),
)

HEX_RE = re.compile(r"^#[0-9a-fA-F]{6}$")


def draw_overlays_hub_mark(cr: cairo.Context, width: int, height: int) -> None:
    """Draw Entity Tracker's HubMark.overlays (24-grid screen + play signal) in --blood."""
    size = float(min(width, height))
    cr.save()
    cr.translate((width - size) / 2.0, (height - size) / 2.0)
    cr.scale(size / 24.0, size / 24.0)
    cr.set_source_rgba(1.000, 0.200, 0.294, 1.0)  # --blood #ff334b

    cr.set_fill_rule(cairo.FILL_RULE_EVEN_ODD)
    _rounded_rect(cr, 2.5, 3.5, 19.0, 14.0, 1.5)
    cr.new_sub_path()
    cr.rectangle(5.1, 6.1, 13.8, 8.8)
    cr.new_sub_path()
    cr.move_to(9.3, 7.7)
    cr.line_to(14.9, 10.5)
    cr.line_to(9.3, 13.3)
    cr.close_path()
    cr.fill()

    cr.set_fill_rule(cairo.FILL_RULE_WINDING)
    cr.rectangle(10.5, 17.5, 3.0, 1.6)
    cr.rectangle(7.0, 19.0, 10.0, 2.0)
    cr.fill()
    cr.restore()


def render_cairo_to_png_bytes(
    width: int,
    height: int,
    draw_fn: Callable[[cairo.Context, int, int], None],
) -> bytes:
    """Render any Cairo draw callback into ARGB32 PNG bytes (usable directly in tk.PhotoImage)."""
    w = max(2, int(width))
    h = max(2, int(height))
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
    cr = cairo.Context(surf)
    cr.set_operator(cairo.OPERATOR_SOURCE)
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.0)
    cr.paint()
    cr.set_operator(cairo.OPERATOR_OVER)
    draw_fn(cr, w, h)
    surf.flush()
    out = io.BytesIO()
    surf.write_to_png(out)
    return out.getvalue()


def render_brand_sigil_png(size: int = 22) -> bytes:
    return render_cairo_to_png_bytes(
        size,
        size,
        lambda cr, w, h: draw_hud_sigil(cr, w / 2.0, h / 2.0, min(w, h) * 0.96),
    )


def render_overlays_mark_png(size: int = 22) -> bytes:
    return render_cairo_to_png_bytes(size, size, draw_overlays_hub_mark)


def item_enabled(config: Config, item_id: str) -> bool:
    if item_id == "input":
        return config.show_input
    if item_id == "history":
        return config.show_history
    if item_id == "stats":
        return config.show_stats
    if item_id == "chase":
        return config.show_chase
    if item_id == "record":
        return config.show_recording
    if item_id == "map":
        return config.show_map
    return True


def get_item_scale(config: Config, item_id: str) -> float:
    if item_id == "history":
        return config.history_scale
    if item_id == "stats":
        return config.stats_scale
    if item_id == "chase":
        return config.chase_scale
    if item_id == "record":
        return config.record_scale
    if item_id == "map":
        return config.map_scale
    return config.scale


def set_item_scale(config: Config, item_id: str, value: float) -> str:
    if item_id == "history":
        config.history_scale = value
        return "history_scale"
    if item_id == "stats":
        config.stats_scale = value
        return "stats_scale"
    if item_id == "chase":
        config.chase_scale = value
        return "chase_scale"
    if item_id == "record":
        config.record_scale = value
        return "record_scale"
    if item_id == "map":
        config.map_scale = value
        return "map_scale"
    config.scale = value
    return "scale"


def item_origin(
    config: Config,
    item_id: str,
    mon_w: int,
    mon_h: int,
    win_w: int,
    win_h: int,
) -> tuple[int, int]:
    if item_id == "input":
        return resolve_origin(
            config.anchor, mon_w, mon_h, win_w, win_h, config.margin, config.pos_x, config.pos_y
        )
    if item_id == "history":
        return resolve_origin(
            config.history_anchor,
            mon_w,
            mon_h,
            win_w,
            win_h,
            config.history_margin,
            config.history_pos_x,
            config.history_pos_y,
        )
    if item_id == "stats":
        return resolve_origin(
            config.stats_anchor,
            mon_w,
            mon_h,
            win_w,
            win_h,
            config.stats_margin,
            config.stats_pos_x,
            config.stats_pos_y,
        )
    if item_id == "chase":
        return resolve_origin(
            config.chase_anchor,
            mon_w,
            mon_h,
            win_w,
            win_h,
            config.chase_margin,
            config.chase_pos_x,
            config.chase_pos_y,
        )
    if item_id == "map":
        return resolve_origin(
            config.map_anchor,
            mon_w,
            mon_h,
            win_w,
            win_h,
            config.map_margin,
            config.map_pos_x,
            config.map_pos_y,
        )
    return resolve_origin(
        config.record_anchor,
        mon_w,
        mon_h,
        win_w,
        win_h,
        config.record_margin,
        config.record_pos_x,
        config.record_pos_y,
    )


def set_item_ratios(config: Config, item_id: str, rx: float, ry: float) -> None:
    if item_id == "input":
        config.pos_x, config.pos_y = rx, ry
    elif item_id == "history":
        config.history_pos_x, config.history_pos_y = rx, ry
    elif item_id == "stats":
        config.stats_pos_x, config.stats_pos_y = rx, ry
    elif item_id == "chase":
        config.chase_pos_x, config.chase_pos_y = rx, ry
    elif item_id == "record":
        config.record_pos_x, config.record_pos_y = rx, ry
    elif item_id == "map":
        config.map_pos_x, config.map_pos_y = rx, ry


def canvas_height_for_monitor(mon_w: int, mon_h: int, canvas_w: int = CANVAS_WIDTH) -> int:
    aspect = mon_h / max(1.0, float(mon_w))
    return max(204, min(332, int(round(canvas_w * aspect))))


def snap_points_canvas(cw: float, ch: float) -> dict[str, tuple[float, float]]:
    pad = 12.0
    xs = (pad, cw / 2.0, cw - pad)
    ys = (pad, ch / 2.0, ch - pad)
    pts: dict[str, tuple[float, float]] = {}
    for idx, anchor in enumerate(ANCHORS):
        pts[anchor] = (xs[idx % 3], ys[idx // 3])
    return pts


def canvas_box_for_item(
    config: Config,
    item_id: str,
    cw: float,
    ch: float,
    mon_w: int,
    mon_h: int,
    dims: dict[str, tuple[int, int]],
) -> tuple[float, float, float, float]:
    win_w, win_h = dims[item_id]
    ox, oy = item_origin(config, item_id, mon_w, mon_h, win_w, win_h)
    sx = cw / float(mon_w)
    sy = ch / float(mon_h)
    bw = max(38.0, win_w * sx)
    bh = max(18.0, win_h * sy)
    bx = max(0.0, min(cw - bw, ox * sx))
    by = max(0.0, min(ch - bh, oy * sy))
    return bx, by, bw, bh


def hit_test_canvas_item(
    config: Config,
    x: float,
    y: float,
    cw: float,
    ch: float,
    mon_w: int,
    mon_h: int,
    dims: dict[str, tuple[int, int]],
    selected_item: str,
) -> str | None:
    order = [selected_item] + [
        it[0] for it in reversed(OVERLAY_ITEMS) if it[0] != selected_item
    ]
    for item_id in order:
        bx, by, bw, bh = canvas_box_for_item(config, item_id, cw, ch, mon_w, mon_h, dims)
        if bx <= x <= bx + bw and by <= y <= by + bh:
            return item_id
    return None


def hit_test_canvas_snap(x: float, y: float, cw: float, ch: float) -> str | None:
    for anchor, (px, py) in snap_points_canvas(cw, ch).items():
        if math.hypot(x - px, y - py) <= 10.5:
            return anchor
    return None


def compute_canvas_drag_ratios(
    drag_start_origin: tuple[float, float],
    offset_x: float,
    offset_y: float,
    cw: float,
    ch: float,
    mon_w: int,
    mon_h: int,
    win_w: int,
    win_h: int,
    *,
    shift_held: bool = False,
) -> tuple[float, float]:
    dx_mon = offset_x * (mon_w / max(1.0, cw))
    dy_mon = offset_y * (mon_h / max(1.0, ch))
    avail_w = max(1.0, float(mon_w - win_w))
    avail_h = max(1.0, float(mon_h - win_h))
    new_x = max(0.0, min(avail_w, drag_start_origin[0] + dx_mon))
    new_y = max(0.0, min(avail_h, drag_start_origin[1] + dy_mon))

    if not shift_held:
        sx = cw / float(mon_w)
        sy = ch / float(mon_h)
        best_dist = SNAP_RADIUS_CANVAS_PX
        snapped: tuple[float, float] | None = None
        for anchor in ANCHORS:
            ax, ay = anchor_origin(anchor, mon_w, mon_h, win_w, win_h, SNAP_EDGE_MARGIN_PX)
            dist = math.hypot((new_x - ax) * sx, (new_y - ay) * sy)
            if dist <= best_dist:
                best_dist = dist
                snapped = (float(ax), float(ay))
        if snapped is not None:
            new_x, new_y = snapped

    return origin_to_ratios(new_x, new_y, mon_w, mon_h, win_w, win_h)


def draw_monitor_canvas(
    cr: cairo.Context,
    width: int,
    height: int,
    *,
    config: Config,
    mon_w: int,
    mon_h: int,
    dims: dict[str, tuple[int, int]],
    selected_item: str,
    hover_item: str | None = None,
    hover_snap: str | None = None,
) -> None:
    """Draw the shared Entity Tracker 16:9 Live-Verschieber monitor layout canvas."""
    cw, ch = float(width), float(height)

    # Monitor frame on Entity Tracker --bg (#09090b) with sharp 0 px --border-strong (#666670) bezel
    cr.rectangle(0.5, 0.5, cw - 1.0, ch - 1.0)
    cr.set_source_rgba(0.035, 0.035, 0.043, 1.0)
    cr.fill_preserve()

    # Subtle top-right --blood ambient glow matching entity-tracker.com body background
    glow = cairo.RadialGradient(cw * 0.82, -ch * 0.08, 8.0, cw * 0.82, -ch * 0.08, cw * 0.65)
    glow.add_color_stop_rgba(0.0, 1.000, 0.200, 0.294, 0.11)
    glow.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0)
    cr.set_source(glow)
    cr.fill_preserve()

    cr.set_source_rgba(0.400, 0.400, 0.439, 0.72)
    cr.set_line_width(1.0)
    cr.stroke()

    # Hairline --border (#26262c) thirds & center grid
    cr.set_source_rgba(0.149, 0.149, 0.173, 0.80)
    cr.set_line_width(0.8)
    for frac in (1.0 / 3.0, 0.5, 2.0 / 3.0):
        cr.move_to(cw * frac, 4.0)
        cr.line_to(cw * frac, ch - 4.0)
        cr.move_to(4.0, ch * frac)
        cr.line_to(cw - 4.0, ch * frac)
    cr.stroke()

    # Display dimensions watermark
    _draw_layout_text(
        cr,
        f"{mon_w} × {mon_h}",
        cw / 2.0,
        ch / 2.0 + 18.0,
        9.0,
        (0.616, 0.616, 0.663, 0.36),
        font_family=config.font,
        bold=False,
        tabular=True,
    )

    # 9 clickable / magnetic sharp diamond snap anchors
    for anchor, (px, py) in snap_points_canvas(cw, ch).items():
        hovered = anchor == hover_snap
        r = 4.6 if hovered else 3.2
        cr.new_path()
        cr.move_to(px, py - r)
        cr.line_to(px + r, py)
        cr.line_to(px, py + r)
        cr.line_to(px - r, py)
        cr.close_path()
        if hovered:
            cr.set_source_rgba(1.000, 0.200, 0.294, 0.98)
        else:
            cr.set_source_rgba(0.616, 0.616, 0.663, 0.48)
        cr.fill()

    # Draw non-selected items first, selected item on top (sharp 0 px HUD tiles)
    ordered = [it for it in OVERLAY_ITEMS if it[0] != selected_item] + [
        it for it in OVERLAY_ITEMS if it[0] == selected_item
    ]
    accent_rgb = parse_hex_color(config.accent)

    for item_id, label_text, base_rgb in ordered:
        enabled = item_enabled(config, item_id)
        selected = item_id == selected_item
        hovered = item_id == hover_item
        bx, by, bw, bh = canvas_box_for_item(config, item_id, cw, ch, mon_w, mon_h, dims)
        rgb = accent_rgb if item_id == "input" else base_rgb

        cr.rectangle(bx, by, bw, bh)
        if selected:
            cr.set_source_rgba(*rgb, 0.26 if enabled else 0.14)
        else:
            cr.set_source_rgba(0.094, 0.094, 0.110, 0.90 if enabled else 0.48)
        cr.fill_preserve()

        if not enabled:
            cr.set_dash([3.0, 3.0])
        border_alpha = 0.98 if selected else (0.82 if hovered else (0.62 if enabled else 0.30))
        cr.set_source_rgba(*rgb, border_alpha)
        cr.set_line_width(1.6 if selected else 1.0)
        cr.stroke()
        cr.set_dash([])

        if selected:
            cr.rectangle(bx, by + bh - 2.0, bw, 2.0)
            cr.set_source_rgba(*rgb, 0.98)
            cr.fill()

        if item_id == "input":
            mode = getattr(config, "input_mode", "kbm")
            shown_lbl = "Xbox" if mode == "xbox" else ("PS" if mode == "playstation" else label_text)
        else:
            shown_lbl = label_text
        tag = shown_lbl if enabled else f"{shown_lbl} · off"
        fg_alpha = 0.98 if (enabled or selected) else 0.50
        _draw_layout_text(
            cr,
            tag,
            bx + bw / 2.0,
            by + bh / 2.0,
            8.5,
            (0.969, 0.969, 0.976, fg_alpha),
            font_family=config.font,
            bold=selected,
        )
