from __future__ import annotations

from collections.abc import Sequence
from dataclasses import dataclass
from typing import TYPE_CHECKING

from .history import HistoryCell

if TYPE_CHECKING:
    from .config import Config


@dataclass(frozen=True)
class Rect:
    x: float
    y: float
    w: float
    h: float


@dataclass(frozen=True)
class Layout:
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    keycaps: dict[str, Rect]
    mouse_body: Rect | None
    mouse_sides: dict[str, Rect]
    compass_center: tuple[float, float]
    compass_radius: float
    close_button: Rect


@dataclass(frozen=True)
class GamepadLayout:
    style: str
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    shoulders: dict[str, Rect]
    center_buttons: dict[str, Rect]
    face_buttons: dict[str, Rect]
    dpad: dict[str, Rect]
    dpad_center: Rect
    left_stick: Rect
    right_stick: Rect
    touchpad: Rect | None
    close_button: Rect


@dataclass(frozen=True)
class HistoryLayout:
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    cells: tuple[Rect, ...]
    dividers: tuple[float, ...]
    cell_y: float
    cell_size: float
    header_y: float | None


@dataclass(frozen=True)
class StatsLayout:
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    card_keys: tuple[str, ...]
    card_rects: tuple[Rect, ...]
    survivor_strip_rect: Rect | None
    killer_strip_rect: Rect | None


@dataclass(frozen=True)
class ChaseLayout:
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    timer_rect: Rect
    info_rect: Rect | None
    chips: tuple[Rect, ...]


@dataclass(frozen=True)
class RecordLayout:
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    pill_rect: Rect
    badge_rect: Rect | None


@dataclass(frozen=True)
class MapCalloutLayout:
    mode: str
    scale: float
    card_width: float
    card_height: float
    window_width: float
    window_height: float
    pill_rect: Rect | None
    header_rect: Rect | None
    floor_rects: tuple[Rect, ...]
    picker_input_rect: Rect | None
    picker_row_rects: tuple[Rect, ...]


PAD = 10.0
KEY = 20.0
GAP = 4.0
NUM_W = 18.0
NUM_H = 14.0
NUM_GAP = 3.0
NUM_ROW_GAP = 5.0
SHIFT_W = 32.0
CTRL_W = 32.0
ALT_W = 28.0
SPACE_W = 60.0
MOUSE_W = 62.0
MOUSE_GAP = 10.0
SHADOW = 6.0

HIST_PAD_X = 8.0
HIST_PAD_Y = 7.0
HIST_CELL = 22.0
HIST_GAP = 3.5
HIST_DIV_PAD = 5.5
HIST_HEAD_H = 13.0
HIST_HEAD_GAP = 5.0

CHASE_PAD_X = 8.0
CHASE_PAD_Y = 7.0
CHASE_TIMER_W = 68.0
CHASE_TIMER_H = 23.0
CHASE_INFO_W = 148.0
CHASE_INFO_GAP = 5.0
CHASE_ROW_GAP = 5.0
CHASE_CHIP_W = 42.0
CHASE_CHIP_H = 17.0
CHASE_CHIP_GAP = 4.0

REC_PAD_X = 8.0
REC_PAD_Y = 7.0
REC_PILL_W = 96.0
REC_PILL_H = 24.0
REC_BADGE_GAP = 4.0
REC_BADGE_W = 64.0

MAP_IDLE_W = 196.0
MAP_IDLE_H = 38.0
MAP_SINGLE_W = 232.0
MAP_SINGLE_H = 264.0
MAP_DUAL_W = 388.0
MAP_DUAL_H = 256.0
MAP_CLOCK_SINGLE_W = 204.0
MAP_CLOCK_SINGLE_H = 224.0
MAP_CLOCK_DUAL_W = 372.0
MAP_CLOCK_DUAL_H = 216.0
MAP_MINIMAL_SINGLE_W = 196.0
MAP_MINIMAL_SINGLE_H = 196.0
MAP_MINIMAL_DUAL_W = 364.0
MAP_MINIMAL_DUAL_H = 192.0
MAP_PICKER_INPUT_H = 22.0
MAP_PICKER_ROW_H = 17.0
MAP_PICKER_ROW_GAP = 0.0


def build_layout(
    scale: float = 1.0,
    show_numbers: bool = True,
    show_mouse: bool = True,
    show_m4: bool = True,
    show_m5: bool = True,
    show_extra_keys: bool = True,
) -> Layout:
    # Ergonomic QWERTY left-hand cluster covering both Survivor and Killer default DbD binds:
    #   [1] [2] [3] [4] [5]          (optional gesture / slot row)
    #         [Q] [W] [E] [R]        (Q/R killer powers & drop item; W/E move & active ability 1)
    # [SHIFT] [A] [S] [D] [F]        (sprint + strafe + active ability 2)
    # [CTRL ] [ALT] [   SPACE   ]    (crouch / secondary killer power + alt + vault/pallet/action)
    left_width = SHIFT_W + GAP + KEY * 4 + GAP * 3  # 32 + 4 + 80 + 12 = 128.0
    card_width = PAD * 2 + left_width
    if show_mouse:
        card_width += MOUSE_GAP + MOUSE_W

    y = PAD
    keycaps: dict[str, Rect] = {}

    if show_numbers:
        num_w = (left_width - NUM_GAP * 4) / 5.0
        for index, label in enumerate(("1", "2", "3", "4", "5")):
            x = PAD + index * (num_w + NUM_GAP)
            keycaps[label] = Rect(x, y, num_w, NUM_H)
        y += NUM_H + NUM_ROW_GAP

    alpha_x = PAD + SHIFT_W + GAP
    if show_extra_keys:
        for index, label in enumerate(("Q", "W", "E", "R")):
            keycaps[label] = Rect(alpha_x + index * (KEY + GAP), y, KEY, KEY)
    else:
        keycaps["W"] = Rect(alpha_x + (KEY + GAP), y, KEY, KEY)
        keycaps["E"] = Rect(alpha_x + (KEY + GAP) * 2, y, KEY, KEY)
    y += KEY + GAP

    keycaps["SHIFT"] = Rect(PAD, y, SHIFT_W, KEY)
    for index, label in enumerate(("A", "S", "D", "F")):
        keycaps[label] = Rect(alpha_x + index * (KEY + GAP), y, KEY, KEY)
    y += KEY + GAP

    keycaps["CTRL"] = Rect(PAD, y, CTRL_W, KEY)
    if show_extra_keys:
        keycaps["ALT"] = Rect(PAD + CTRL_W + GAP, y, ALT_W, KEY)
        space_x = PAD + CTRL_W + GAP + ALT_W + GAP
        space_w = left_width - (CTRL_W + GAP + ALT_W + GAP)
        keycaps["SPACE"] = Rect(space_x, y, space_w, KEY)
    else:
        space_x = PAD + CTRL_W + GAP
        space_w = left_width - (CTRL_W + GAP)
        keycaps["SPACE"] = Rect(space_x, y, space_w, KEY)
    y += KEY

    card_height = y + PAD
    mouse_top = PAD if show_numbers else 6.0

    mouse_body = None
    mouse_sides: dict[str, Rect] = {}
    compass_center = (0.0, 0.0)
    compass_radius = 0.0
    if show_mouse:
        mouse_x = PAD + left_width + MOUSE_GAP
        has_sides = show_m4 or show_m5
        body_w = 38.0
        body_h = 44.0
        body_x = mouse_x + 22.0 if has_sides else mouse_x + (MOUSE_W - body_w) / 2.0
        body_y = mouse_top + 30.0
        compass_radius = 12.0
        compass_center = (body_x + body_w / 2.0, mouse_top + compass_radius + 1.0)
        mouse_body = Rect(body_x, body_y, body_w, body_h)
        mouse_sides = {}
        if show_m5:
            mouse_sides["M5"] = Rect(mouse_x, body_y + 4.0, 18.0, 16.0)
        if show_m4:
            mouse_sides["M4"] = Rect(mouse_x, body_y + 24.0, 18.0, 16.0)
        mouse_bottom = body_y + body_h
        if mouse_sides:
            mouse_bottom = max(mouse_bottom, max(rect.y + rect.h for rect in mouse_sides.values()))
        card_height = max(card_height, mouse_bottom + 6.0)

    close_button = Rect(card_width - 18.0, 6.0, 12.0, 12.0)

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        keycaps = {name: scaled(rect) for name, rect in keycaps.items()}
        if mouse_body is not None:
            mouse_body = scaled(mouse_body)
        mouse_sides = {name: scaled(rect) for name, rect in mouse_sides.items()}
        compass_center = (compass_center[0] * scale, compass_center[1] * scale)
        compass_radius *= scale
        close_button = scaled(close_button)
        card_width *= scale
        card_height *= scale

    return Layout(
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        keycaps=keycaps,
        mouse_body=mouse_body,
        mouse_sides=mouse_sides,
        compass_center=compass_center,
        compass_radius=compass_radius,
        close_button=close_button,
    )


def build_gamepad_layout(
    style: str = "xbox",
    scale: float = 1.0,
) -> GamepadLayout:
    """Build a compact 0 px Obsidian controller overlay for Xbox or PlayStation."""
    norm_style = "playstation" if str(style).strip().lower() == "playstation" else "xbox"
    card_width = 228.0
    card_height = 118.0

    shoulders = {
        "LT": Rect(22.0, 10.0, 30.0, 15.0),
        "LB": Rect(55.0, 10.0, 29.0, 15.0),
        "RB": Rect(144.0, 10.0, 29.0, 15.0),
        "RT": Rect(176.0, 10.0, 30.0, 15.0),
    }
    center_buttons = {
        "BACK": Rect(96.0, 12.0, 15.0, 11.0),
        "START": Rect(117.0, 12.0, 15.0, 11.0),
    }

    # Right-side face button diamond (centered at x=188, y=56; 15x15 tiles, 1.5px seams)
    face_buttons = {
        "NORTH": Rect(180.5, 32.0, 15.0, 15.0),
        "SOUTH": Rect(180.5, 65.0, 15.0, 15.0),
        "WEST": Rect(164.0, 48.5, 15.0, 15.0),
        "EAST": Rect(197.0, 48.5, 15.0, 15.0),
    }

    if norm_style == "playstation":
        # Symmetric DualSense / DualShock layout: upper-left D-Pad + lower center-paired sticks
        arm = 14.0
        dcx, dcy = 33.0, 49.0
        dpad_center = Rect(dcx, dcy, arm, arm)
        dpad = {
            "DPAD_UP": Rect(dcx, dcy - arm, arm, arm),
            "DPAD_DOWN": Rect(dcx, dcy + arm, arm, arm),
            "DPAD_LEFT": Rect(dcx - arm, dcy, arm, arm),
            "DPAD_RIGHT": Rect(dcx + arm, dcy, arm, arm),
        }
        left_stick = Rect(70.0, 69.0, 36.0, 36.0)
        right_stick = Rect(122.0, 69.0, 36.0, 36.0)
        touchpad: Rect | None = Rect(92.0, 34.0, 44.0, 21.0)
    else:
        # Iconic asymmetric Xbox layout: upper-left stick, lower-left D-Pad, lower-right stick
        left_stick = Rect(16.0, 35.0, 36.0, 36.0)
        arm = 13.0
        dcx, dcy = 73.0, 80.0
        dpad_center = Rect(dcx, dcy, arm, arm)
        dpad = {
            "DPAD_UP": Rect(dcx, dcy - arm, arm, arm),
            "DPAD_DOWN": Rect(dcx, dcy + arm, arm, arm),
            "DPAD_LEFT": Rect(dcx - arm, dcy, arm, arm),
            "DPAD_RIGHT": Rect(dcx + arm, dcy, arm, arm),
        }
        right_stick = Rect(126.0, 69.0, 36.0, 36.0)
        touchpad = None

    close_button = Rect(card_width - 16.0, 5.0, 11.0, 11.0)

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        shoulders = {k: scaled(r) for k, r in shoulders.items()}
        center_buttons = {k: scaled(r) for k, r in center_buttons.items()}
        face_buttons = {k: scaled(r) for k, r in face_buttons.items()}
        dpad = {k: scaled(r) for k, r in dpad.items()}
        dpad_center = scaled(dpad_center)
        left_stick = scaled(left_stick)
        right_stick = scaled(right_stick)
        if touchpad is not None:
            touchpad = scaled(touchpad)
        close_button = scaled(close_button)
        card_width *= scale
        card_height *= scale

    return GamepadLayout(
        style=norm_style,
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        shoulders=shoulders,
        center_buttons=center_buttons,
        face_buttons=face_buttons,
        dpad=dpad,
        dpad_center=dpad_center,
        left_stick=left_stick,
        right_stick=right_stick,
        touchpad=touchpad,
        close_button=close_button,
    )


def build_input_layout(config: Config, scale: float = 1.0) -> Layout | GamepadLayout:
    mode = getattr(config, "input_mode", "kbm")
    if mode in ("xbox", "playstation"):
        return build_gamepad_layout(style=mode, scale=scale)
    return build_layout(
        scale=scale,
        show_numbers=config.show_numbers,
        show_mouse=config.show_mouse,
        show_m4=config.show_m4,
        show_m5=config.show_m5,
        show_extra_keys=config.show_extra_keys,
    )


def build_history_layout(
    cells: Sequence[HistoryCell],
    scale: float = 1.0,
    show_header: bool = False,
) -> HistoryLayout:
    y = HIST_PAD_Y
    header_y: float | None = None
    if show_header:
        header_y = y + HIST_HEAD_H / 2
        y += HIST_HEAD_H + HIST_HEAD_GAP

    cell_y = y
    rects: list[Rect] = []
    dividers: list[float] = []

    if cells:
        x = HIST_PAD_X
        prev_day = None
        for index, cell in enumerate(cells):
            if index > 0:
                if prev_day is not None and cell.day is not None and cell.day != prev_day:
                    div_x = x + HIST_DIV_PAD
                    dividers.append(div_x)
                    x = div_x + HIST_DIV_PAD
                else:
                    x += HIST_GAP
            rects.append(Rect(x, cell_y, HIST_CELL, HIST_CELL))
            x += HIST_CELL
            prev_day = cell.day
        min_width = 188.0 if show_header else 0.0
        card_width = max(min_width, x + HIST_PAD_X)
    else:
        card_width = 236.0

    card_height = cell_y + HIST_CELL + HIST_PAD_Y
    cell_size = HIST_CELL

    if scale != 1.0:
        rects = [Rect(r.x * scale, r.y * scale, r.w * scale, r.h * scale) for r in rects]
        dividers = [d * scale for d in dividers]
        cell_y *= scale
        cell_size *= scale
        if header_y is not None:
            header_y *= scale
        card_width *= scale
        card_height *= scale

    return HistoryLayout(
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        cells=tuple(rects),
        dividers=tuple(dividers),
        cell_y=cell_y,
        cell_size=cell_size,
        header_y=header_y,
    )


STATS_PAD = 7.0
STATS_GAP = 4.0
STATS_CARD_W = 104.0
STATS_CARD_H = 50.0
STATS_STRIP_H = 38.0
STATS_MIN_INNER_W = 296.0


def build_stats_layout(
    *,
    show_overall: bool = True,
    show_survivor: bool = True,
    show_killer: bool = True,
    show_session: bool = False,
    show_recent_roles: bool = True,
    scale: float = 1.0,
) -> StatsLayout:
    """Build a 0 px Seamless Tiling layout for Entity Tracker Home Stats & recent role form."""
    keys: list[str] = []
    if show_overall:
        keys.append("overall")
    if show_survivor:
        keys.append("survivor")
    if show_killer:
        keys.append("killer")
    if show_session:
        keys.append("session")
    if not keys and not show_recent_roles:
        keys.append("overall")

    count = len(keys)
    raw_top_w = count * STATS_CARD_W + max(0, count - 1) * STATS_GAP if count > 0 else 0.0
    inner_w = max(raw_top_w, STATS_MIN_INNER_W) if show_recent_roles else max(raw_top_w, STATS_CARD_W)

    y = STATS_PAD
    card_rects: list[Rect] = []
    if count > 0:
        tile_w = (inner_w - max(0, count - 1) * STATS_GAP) / float(count)
        for idx in range(count):
            cx = STATS_PAD + idx * (tile_w + STATS_GAP)
            card_rects.append(Rect(cx, y, tile_w, STATS_CARD_H))
        y += STATS_CARD_H

    surv_strip: Rect | None = None
    kill_strip: Rect | None = None
    if show_recent_roles:
        if count > 0:
            y += STATS_GAP
        half_w = (inner_w - STATS_GAP) / 2.0
        surv_strip = Rect(STATS_PAD, y, half_w, STATS_STRIP_H)
        kill_strip = Rect(STATS_PAD + half_w + STATS_GAP, y, half_w, STATS_STRIP_H)
        y += STATS_STRIP_H

    card_width = inner_w + STATS_PAD * 2.0
    card_height = y + STATS_PAD

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        card_rects = [scaled(r) for r in card_rects]
        if surv_strip is not None:
            surv_strip = scaled(surv_strip)
        if kill_strip is not None:
            kill_strip = scaled(kill_strip)
        card_width *= scale
        card_height *= scale

    return StatsLayout(
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        card_keys=tuple(keys),
        card_rects=tuple(card_rects),
        survivor_strip_rect=surv_strip,
        killer_strip_rect=kill_strip,
    )


def build_chase_layout(
    chip_count: int = 0,
    scale: float = 1.0,
    show_info: bool = True,
) -> ChaseLayout:
    chip_count = max(0, int(chip_count))
    timer_rect = Rect(CHASE_PAD_X, CHASE_PAD_Y, CHASE_TIMER_W, CHASE_TIMER_H)
    top_right = timer_rect.x + timer_rect.w
    info_rect: Rect | None = None
    if show_info:
        info_rect = Rect(
            top_right + CHASE_INFO_GAP,
            CHASE_PAD_Y + 1.5,
            CHASE_INFO_W,
            CHASE_TIMER_H - 3.0,
        )
        top_right = info_rect.x + info_rect.w

    chips: list[Rect] = []
    bottom = CHASE_PAD_Y + CHASE_TIMER_H
    chips_right = 0.0
    if chip_count > 0:
        chip_y = bottom + CHASE_ROW_GAP
        for index in range(chip_count):
            chip_x = CHASE_PAD_X + index * (CHASE_CHIP_W + CHASE_CHIP_GAP)
            chips.append(Rect(chip_x, chip_y, CHASE_CHIP_W, CHASE_CHIP_H))
        chips_right = chips[-1].x + chips[-1].w
        bottom = chip_y + CHASE_CHIP_H

    card_width = max(top_right, chips_right) + CHASE_PAD_X
    card_height = bottom + CHASE_PAD_Y

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        timer_rect = scaled(timer_rect)
        if info_rect is not None:
            info_rect = scaled(info_rect)
        chips = [scaled(r) for r in chips]
        card_width *= scale
        card_height *= scale

    return ChaseLayout(
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        timer_rect=timer_rect,
        info_rect=info_rect,
        chips=tuple(chips),
    )


def build_record_layout(
    scale: float = 1.0,
    show_badge: bool = False,
) -> RecordLayout:
    pill_rect = Rect(REC_PAD_X, REC_PAD_Y, REC_PILL_W, REC_PILL_H)
    right = pill_rect.x + pill_rect.w
    badge_rect: Rect | None = None
    if show_badge:
        badge_rect = Rect(
            right + REC_BADGE_GAP,
            REC_PAD_Y + 1.5,
            REC_BADGE_W,
            REC_PILL_H - 3.0,
        )
        right = badge_rect.x + badge_rect.w

    card_width = right + REC_PAD_X
    card_height = REC_PAD_Y * 2 + REC_PILL_H

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        pill_rect = scaled(pill_rect)
        if badge_rect is not None:
            badge_rect = scaled(badge_rect)
        card_width *= scale
        card_height *= scale

    return RecordLayout(
        scale=scale,
        card_width=card_width,
        card_height=card_height,
        window_width=card_width + SHADOW * 2 * scale,
        window_height=card_height + SHADOW * 2 * scale,
        pill_rect=pill_rect,
        badge_rect=badge_rect,
    )


def build_map_layout(
    mode: str = "idle",
    floor_count: int = 1,
    picker_open: bool = False,
    scale: float = 1.0,
    picker_rows: int = 5,
    display_mode: str = "box",
) -> MapCalloutLayout:
    dm = display_mode if display_mode in ("box", "clock", "minimal") else "box"
    if mode == "hidden" and not picker_open:
        card_w = 2.0
        card_h = 2.0
        return MapCalloutLayout(
            mode="hidden",
            scale=scale,
            card_width=card_w * scale,
            card_height=card_h * scale,
            window_width=(card_w + SHADOW * 2) * scale,
            window_height=(card_h + SHADOW * 2) * scale,
            pill_rect=None,
            header_rect=None,
            floor_rects=(),
            picker_input_rect=None,
            picker_row_rects=(),
        )

    pill_rect: Rect | None = None
    header_rect: Rect | None = None
    floors: list[Rect] = []
    picker_input_rect: Rect | None = None
    picker_rects: list[Rect] = []

    if mode != "active":
        card_w = MAP_SINGLE_W if picker_open else MAP_IDLE_W
        pill_rect = Rect(8.0, 7.0, card_w - 16.0, 24.0)
        bottom = MAP_IDLE_H
    else:
        dual = int(floor_count) >= 2
        if dm == "minimal":
            card_w = MAP_MINIMAL_DUAL_W if dual else MAP_MINIMAL_SINGLE_W
            if dual:
                floor_w = (card_w - 8.0) / 2.0
                floor_h = MAP_MINIMAL_DUAL_H - 8.0
                floors.append(Rect(2.0, 4.0, floor_w, floor_h))
                floors.append(Rect(2.0 + floor_w + 4.0, 4.0, floor_w, floor_h))
                bottom = MAP_MINIMAL_DUAL_H
            else:
                floors.append(Rect(2.0, 2.0, card_w - 4.0, MAP_MINIMAL_SINGLE_H - 4.0))
                bottom = MAP_MINIMAL_SINGLE_H
        elif dm == "clock":
            card_w = MAP_CLOCK_DUAL_W if dual else MAP_CLOCK_SINGLE_W
            header_rect = Rect(4.0, 4.0, card_w - 8.0, 18.0)
            if dual:
                floor_w = (card_w - 12.0) / 2.0
                floor_h = MAP_CLOCK_DUAL_H - 28.0
                floors.append(Rect(4.0, 24.0, floor_w, floor_h))
                floors.append(Rect(4.0 + floor_w + 4.0, 24.0, floor_w, floor_h))
                bottom = MAP_CLOCK_DUAL_H
            else:
                floors.append(Rect(4.0, 24.0, card_w - 8.0, MAP_CLOCK_SINGLE_H - 28.0))
                bottom = MAP_CLOCK_SINGLE_H
        else:
            card_w = MAP_DUAL_W if dual else MAP_SINGLE_W
            header_rect = Rect(10.0, 8.0, card_w - 20.0, 32.0)
            if dual:
                floor_w = (card_w - 10.0 * 2 - 10.0) / 2.0
                floor_h = 198.0
                floors.append(Rect(10.0, 46.0, floor_w, floor_h))
                floors.append(Rect(10.0 + floor_w + 10.0, 46.0, floor_w, floor_h))
                bottom = MAP_DUAL_H
            else:
                floors.append(Rect(12.0, 46.0, card_w - 24.0, 206.0))
                bottom = MAP_SINGLE_H

    if picker_open:
        rows = max(1, min(5, int(picker_rows)))
        px = 10.0 if dm == "box" else 4.0
        pw = card_w - px * 2.0
        py = bottom - 2.0
        picker_input_rect = Rect(px, py, pw, MAP_PICKER_INPUT_H)
        ry = py + MAP_PICKER_INPUT_H + 4.0
        for _ in range(rows):
            picker_rects.append(Rect(px, ry, pw, MAP_PICKER_ROW_H))
            ry += MAP_PICKER_ROW_H + MAP_PICKER_ROW_GAP
        card_h = ry + 6.0
    else:
        card_h = bottom

    if scale != 1.0:
        def scaled(rect: Rect) -> Rect:
            return Rect(rect.x * scale, rect.y * scale, rect.w * scale, rect.h * scale)

        if pill_rect is not None:
            pill_rect = scaled(pill_rect)
        if header_rect is not None:
            header_rect = scaled(header_rect)
        floors = [scaled(r) for r in floors]
        if picker_input_rect is not None:
            picker_input_rect = scaled(picker_input_rect)
        picker_rects = [scaled(r) for r in picker_rects]
        card_w *= scale
        card_h *= scale

    return MapCalloutLayout(
        mode=mode,
        scale=scale,
        card_width=card_w,
        card_height=card_h,
        window_width=card_w + SHADOW * 2 * scale,
        window_height=card_h + SHADOW * 2 * scale,
        pill_rect=pill_rect,
        header_rect=header_rect,
        floor_rects=tuple(floors),
        picker_input_rect=picker_input_rect,
        picker_row_rects=tuple(picker_rects),
    )
