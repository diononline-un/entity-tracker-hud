from __future__ import annotations

import math
from dataclasses import dataclass

KEY_NAMES = frozenset(
    {chr(c) for c in range(ord("A"), ord("Z") + 1)}
    | {str(d) for d in range(10)}
    | {
        "SPACE",
        "TAB",
        "CAPS",
        "SHIFT_L",
        "SHIFT_R",
        "CTRL_L",
        "CTRL_R",
        "ALT_L",
        "ALT_R",
    }
)
BUTTON_NAMES = frozenset({"M1", "M2", "M3", "M4", "M5", "M6"})

GAMEPAD_BUTTONS = frozenset(
    {
        "SOUTH",
        "EAST",
        "WEST",
        "NORTH",
        "LB",
        "RB",
        "LT",
        "RT",
        "L3",
        "R3",
        "DPAD_UP",
        "DPAD_DOWN",
        "DPAD_LEFT",
        "DPAD_RIGHT",
        "BACK",
        "START",
    }
)

STICK_DEADZONE = 0.12
TRIGGER_ACTIVE_THRESHOLD = 0.18


@dataclass(frozen=True)
class Snapshot:
    keys: frozenset[str]
    buttons: frozenset[str]
    motion: tuple[float, float]
    scroll: int
    visible: bool
    gamepad_buttons: frozenset[str] = frozenset()
    left_stick: tuple[float, float] = (0.0, 0.0)
    right_stick: tuple[float, float] = (0.0, 0.0)
    lt: float = 0.0
    rt: float = 0.0


class OverlayState:
    """Input state shared by the input readers and the renderer.

    Keys, mouse buttons, and controller buttons are reference-counted per source
    device. Some keyboards or controllers expose more than one event node, so
    releasing one source must not clear the input while another still holds it.
    """

    def __init__(self, motion_tau: float = 0.16, scroll_hold: float = 0.28) -> None:
        self._key_sources: dict[str, set[str]] = {}
        self._button_sources: dict[str, set[str]] = {}
        self._gamepad_sources: dict[str, set[str]] = {}
        self._axes: dict[str, float] = {
            "LX": 0.0,
            "LY": 0.0,
            "RX": 0.0,
            "RY": 0.0,
            "LT": 0.0,
            "RT": 0.0,
        }
        self._motion = [0.0, 0.0]
        self._pending_motion = [0.0, 0.0]
        self._scroll = 0
        self._scroll_age = 0.0
        self._visible = True
        self._motion_tau = motion_tau
        self._scroll_hold = scroll_hold

    @property
    def motion(self) -> tuple[float, float]:
        return (self._motion[0], self._motion[1])

    @property
    def left_stick(self) -> tuple[float, float]:
        return (self._axes["LX"], self._axes["LY"])

    @property
    def right_stick(self) -> tuple[float, float]:
        return (self._axes["RX"], self._axes["RY"])

    @property
    def lt_value(self) -> float:
        if "LT" in self._gamepad_sources:
            return max(1.0, self._axes["LT"])
        return self._axes["LT"]

    @property
    def rt_value(self) -> float:
        if "RT" in self._gamepad_sources:
            return max(1.0, self._axes["RT"])
        return self._axes["RT"]

    def press_key(self, name: str, source: str = "default") -> None:
        if name not in KEY_NAMES:
            return
        self._key_sources.setdefault(name, set()).add(source)

    def release_key(self, name: str, source: str = "default") -> None:
        sources = self._key_sources.get(name)
        if sources is None:
            return
        sources.discard(source)
        if not sources:
            self._key_sources.pop(name, None)

    def press_button(self, name: str, source: str = "default") -> None:
        if name not in BUTTON_NAMES:
            return
        self._button_sources.setdefault(name, set()).add(source)

    def release_button(self, name: str, source: str = "default") -> None:
        sources = self._button_sources.get(name)
        if sources is None:
            return
        sources.discard(source)
        if not sources:
            self._button_sources.pop(name, None)

    def press_gamepad_button(self, name: str, source: str = "default") -> None:
        if name not in GAMEPAD_BUTTONS:
            return
        self._gamepad_sources.setdefault(name, set()).add(source)

    def release_gamepad_button(self, name: str, source: str = "default") -> None:
        sources = self._gamepad_sources.get(name)
        if sources is None:
            return
        sources.discard(source)
        if not sources:
            self._gamepad_sources.pop(name, None)

    def set_gamepad_axis(self, axis: str, value: float) -> None:
        if axis not in self._axes:
            return
        if axis in ("LT", "RT"):
            v = max(0.0, min(1.0, float(value)))
            self._axes[axis] = 0.0 if v < 0.04 else v
            return
        v = max(-1.0, min(1.0, float(value)))
        self._axes[axis] = 0.0 if abs(v) < STICK_DEADZONE else v

    def set_gamepad_stick(self, side: str, x: float, y: float) -> None:
        """Set a stick pair with radial deadzone filtering."""
        fx = max(-1.0, min(1.0, float(x)))
        fy = max(-1.0, min(1.0, float(y)))
        mag = math.hypot(fx, fy)
        if mag < STICK_DEADZONE:
            fx = fy = 0.0
        elif mag > 1.0:
            fx /= mag
            fy /= mag
        if side == "L":
            self._axes["LX"] = fx
            self._axes["LY"] = fy
        elif side == "R":
            self._axes["RX"] = fx
            self._axes["RY"] = fy

    def clear_gamepad_source(self, source: str) -> None:
        for name in list(self._gamepad_sources):
            self.release_gamepad_button(name, source)

    def add_motion(self, dx: float, dy: float) -> None:
        self._pending_motion[0] += dx
        self._pending_motion[1] += dy

    def add_scroll(self, direction: int) -> None:
        if direction == 0:
            return
        self._scroll = 1 if direction > 0 else -1
        self._scroll_age = 0.0

    def update(self, dt: float) -> None:
        if dt <= 0:
            return

        if self._pending_motion[0] or self._pending_motion[1]:
            instant_x = self._pending_motion[0] / dt
            instant_y = self._pending_motion[1] / dt
            smoothing = 1.0 - math.exp(-dt / 0.03)
            self._motion[0] += (instant_x - self._motion[0]) * smoothing
            self._motion[1] += (instant_y - self._motion[1]) * smoothing
            self._pending_motion[0] = 0.0
            self._pending_motion[1] = 0.0
        else:
            decay = math.exp(-dt / self._motion_tau)
            self._motion[0] *= decay
            self._motion[1] *= decay

        self._scroll_age += dt
        if self._scroll_age > self._scroll_hold:
            self._scroll = 0

    def is_active(self, name: str) -> bool:
        if name == "SHIFT":
            return "SHIFT_L" in self._key_sources or "SHIFT_R" in self._key_sources
        if name == "CTRL":
            return "CTRL_L" in self._key_sources or "CTRL_R" in self._key_sources
        if name == "ALT":
            return "ALT_L" in self._key_sources or "ALT_R" in self._key_sources
        return name in self._key_sources or name in self._button_sources

    def gamepad_active(self, name: str) -> bool:
        if name == "LT":
            return "LT" in self._gamepad_sources or self._axes["LT"] >= TRIGGER_ACTIVE_THRESHOLD
        if name == "RT":
            return "RT" in self._gamepad_sources or self._axes["RT"] >= TRIGGER_ACTIVE_THRESHOLD
        return name in self._gamepad_sources

    def toggle_visible(self) -> None:
        self._visible = not self._visible

    def snapshot(self) -> Snapshot:
        return Snapshot(
            keys=frozenset(self._key_sources),
            buttons=frozenset(self._button_sources),
            motion=(self._motion[0], self._motion[1]),
            scroll=self._scroll,
            visible=self._visible,
            gamepad_buttons=frozenset(self._gamepad_sources),
            left_stick=self.left_stick,
            right_stick=self.right_stick,
            lt=self.lt_value,
            rt=self.rt_value,
        )
