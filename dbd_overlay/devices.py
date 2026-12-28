from __future__ import annotations

import queue
import selectors
import threading
import time

import evdev
from evdev import InputDevice, ecodes

from .events import decode_event, is_sony_gamepad


def is_keyboard_caps(caps: dict) -> bool:
    keys = set(caps.get(ecodes.EV_KEY, ()))
    return {ecodes.KEY_W, ecodes.KEY_A, ecodes.KEY_S, ecodes.KEY_D}.issubset(keys)


def is_pointer_caps(caps: dict) -> bool:
    keys = set(caps.get(ecodes.EV_KEY, ()))
    rels = set(caps.get(ecodes.EV_REL, ()))
    return ecodes.BTN_LEFT in keys and {ecodes.REL_X, ecodes.REL_Y}.issubset(rels)


def is_gamepad_caps(caps: dict) -> bool:
    keys = set(caps.get(ecodes.EV_KEY, ()))
    raw_abs = caps.get(ecodes.EV_ABS, ())
    abs_codes = {item[0] if isinstance(item, tuple) else item for item in raw_abs}
    return ecodes.BTN_SOUTH in keys and {ecodes.ABS_X, ecodes.ABS_Y}.issubset(abs_codes)


def is_virtual_name(name: str) -> bool:
    lowered = name.lower()
    return "virtual" in lowered or "ydotoold" in lowered or "uinput" in lowered


def pointer_score(name: str, caps: dict) -> int:
    buttons = [code for code in caps.get(ecodes.EV_KEY, ()) if 0x110 <= code <= 0x11F]
    score = len(buttons) * 100
    lowered = name.lower()
    if "receiver" in lowered:
        score += 10
    if "mouse" in lowered:
        score += 5
    return score


class DeviceSelection:
    def __init__(
        self,
        keyboards: list[InputDevice],
        pointers: list[InputDevice] | InputDevice | None = None,
        gamepads: list[InputDevice] | None = None,
    ) -> None:
        self.keyboards = list(keyboards)
        if pointers is None:
            self.pointers: list[InputDevice] = []
        elif isinstance(pointers, list):
            self.pointers = list(pointers)
        else:
            self.pointers = [pointers]
        self.gamepads: list[InputDevice] = list(gamepads or [])

    @property
    def pointer(self) -> InputDevice | None:
        return self.pointers[0] if self.pointers else None

    @property
    def all_devices(self) -> list[InputDevice]:
        seen: set[str] = set()
        out: list[InputDevice] = []
        for dev in (*self.keyboards, *self.pointers, *self.gamepads):
            if dev.path not in seen:
                seen.add(dev.path)
                out.append(dev)
        return out

    @property
    def paths(self) -> tuple[str, ...]:
        return tuple(sorted(dev.path for dev in self.all_devices))

    def close(self) -> None:
        for device in self.all_devices:
            try:
                device.close()
            except OSError:
                pass


def discover_devices(
    keyboard_hint: str = "",
    mouse_hint: str = "",
    controller_hint: str = "",
) -> tuple[DeviceSelection, list[tuple[str, str, str]]]:
    keyboards: list[InputDevice] = []
    pointers: list[InputDevice] = []
    gamepads: list[InputDevice] = []
    inventory: list[tuple[str, str, str]] = []
    opened: list[InputDevice] = []

    for path in evdev.list_devices():
        try:
            device = InputDevice(path)
        except (OSError, PermissionError):
            continue
        opened.append(device)
        caps = device.capabilities(absinfo=False)
        if is_virtual_name(device.name):
            continue
        if is_keyboard_caps(caps):
            keyboards.append(device)
            inventory.append((path, device.name, "keyboard"))
        if is_pointer_caps(caps):
            pointers.append(device)
            inventory.append((path, device.name, "pointer"))
        if is_gamepad_caps(caps):
            gamepads.append(device)
            inventory.append((path, device.name, "gamepad"))

    if keyboard_hint:
        matched = [d for d in keyboards if keyboard_hint.lower() in d.name.lower()]
        keyboards = matched or keyboards
    if mouse_hint:
        matched = [d for d in pointers if mouse_hint.lower() in d.name.lower()]
        pointers = matched or pointers
    if controller_hint:
        matched = [d for d in gamepads if controller_hint.lower() in d.name.lower()]
        gamepads = matched or gamepads

    pointers.sort(
        key=lambda d: pointer_score(d.name, d.capabilities(absinfo=False)),
        reverse=True,
    )

    selection = DeviceSelection(keyboards, pointers, gamepads)
    selected = set(selection.paths)
    for device in opened:
        if device.path not in selected:
            try:
                device.close()
            except OSError:
                pass

    return selection, inventory


def _extract_abs_caps(device: InputDevice) -> dict[int, tuple[int, int]]:
    out: dict[int, tuple[int, int]] = {}
    try:
        caps = device.capabilities(absinfo=True)
    except OSError:
        return out
    for item in caps.get(ecodes.EV_ABS, ()):
        if isinstance(item, tuple) and len(item) == 2:
            code, info = item
            out[int(code)] = (int(info.min), int(info.max))
    return out


class InputReader(threading.Thread):
    """Reads all physical keyboards, pointers, and gamepads passively via evdev (no EVIOCGRAB)."""

    def __init__(
        self,
        events: queue.Queue,
        keyboard_hint: str = "",
        mouse_hint: str = "",
        extra_keys_getter=None,
        controller_hint: str = "",
    ) -> None:
        super().__init__(name="evdev-reader", daemon=True)
        self.events = events
        self.keyboard_hint = keyboard_hint
        self.mouse_hint = mouse_hint
        self.controller_hint = controller_hint
        self._extra_keys_getter = extra_keys_getter
        self._stop = threading.Event()
        self._rescan_requested = threading.Event()
        self._selector: selectors.BaseSelector | None = None
        self._selection: DeviceSelection | None = None
        self._known_paths: set[str] = set()
        self._device_meta: dict[str, tuple[dict[int, tuple[int, int]], bool]] = {}
        self._last_scan = 0.0
        self._warned_no_devices = False

    @property
    def has_readable_devices(self) -> bool:
        return bool(self._known_paths)

    def force_rescan(self) -> None:
        self._rescan_requested.set()

    def run(self) -> None:
        while not self._stop.is_set():
            if self._rescan_requested.is_set():
                self._rescan_requested.clear()
                self._rebuild()
            self._maybe_rebuild()
            if self._selector is None or not self._known_paths:
                # Wait briefly so newly granted udev ACLs or plugged devices pick up quickly.
                self._rescan_requested.wait(1.0)
                if not self._stop.is_set():
                    self._rebuild()
                continue

            try:
                ready = self._selector.select(0.35)
            except OSError:
                self._rebuild()
                continue

            extra_keys = self._extra_keys_getter() if self._extra_keys_getter is not None else None
            for key, _ in ready:
                device = key.data
                abs_caps, is_sony = self._device_meta.get(device.path, ({}, False))
                try:
                    for event in device.read():
                        action = decode_event(
                            event,
                            extra_keys=extra_keys,
                            abs_caps=abs_caps,
                            gamepad_sony=is_sony,
                        )
                        if action is not None:
                            self.events.put((device.path, action))
                except (BlockingIOError, OSError):
                    self._rebuild()
                    break

            now = time.monotonic()
            if now - self._last_scan > 3.0:
                self._last_scan = now
                try:
                    current = set(evdev.list_devices())
                except OSError:
                    current = set()
                if not self._known_paths.issubset(current) or len(current) != getattr(self, "_last_evdev_count", -1):
                    self._last_evdev_count = len(current)
                    self._rebuild()

    def stop(self) -> None:
        self._stop.set()
        self._rescan_requested.set()

    def _maybe_rebuild(self) -> None:
        if self._selector is None:
            self._rebuild()

    def _rebuild(self) -> None:
        if self._selector is not None:
            self._selector.close()
            self._selector = None
        if self._selection is not None:
            self._selection.close()
            self._selection = None

        try:
            self._last_evdev_count = len(evdev.list_devices())
            selection, _ = discover_devices(
                self.keyboard_hint,
                self.mouse_hint,
                self.controller_hint,
            )
        except OSError as exc:
            print(f"entity-tracker-hud: cannot read input devices: {exc}", flush=True)
            self._known_paths = set()
            self._device_meta = {}
            return

        selector = selectors.DefaultSelector()
        meta: dict[str, tuple[dict[int, tuple[int, int]], bool]] = {}
        gamepad_paths = {dev.path for dev in selection.gamepads}
        for device in selection.all_devices:
            selector.register(device.fd, selectors.EVENT_READ, device)
            if device.path in gamepad_paths:
                vendor_id = int(getattr(getattr(device, "info", None), "vendor", 0) or 0)
                meta[device.path] = (
                    _extract_abs_caps(device),
                    is_sony_gamepad(device.name, vendor_id),
                )

        self._selection = selection
        self._selector = selector
        self._device_meta = meta
        self._known_paths = set(selection.paths)
        self._last_scan = time.monotonic()

        if not selection.all_devices and not self._warned_no_devices:
            print(
                "entity-tracker-hud: no readable keyboard, mouse, or controller found. "
                "Grant input access from Settings or run `entity-tracker-hud --setup-input`.",
                flush=True,
            )
            self._warned_no_devices = True
        elif selection.all_devices:
            self._warned_no_devices = False
