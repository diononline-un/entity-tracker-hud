from __future__ import annotations

import json
import os
import shutil
import tomllib
from dataclasses import dataclass, field
from pathlib import Path

from .chase import F_KEYS
from .history import DEFAULT_API_URL, HISTORY_ROLES, PALETTES, STATS_PERIODS
from .position import ANCHORS
from .recorder import (
    AUTO_START_MODES,
    DEFAULT_IDLE_REMIND_SECONDS,
    DEFAULT_MIC_SOURCE,
    DEFAULT_MIN_RECORD_SECONDS,
    DEFAULT_WARN_MINUTES,
)


def resolve_default_config_path(
    *,
    win32: bool = False,
    home: Path | None = None,
    appdata: str | None = None,
) -> Path:
    """Return canonical Entity Tracker HUD config.toml, migrating legacy dbd-input-overlay non-destructively."""
    base_home = home if home is not None else Path.home()
    win_appdata = appdata if appdata is not None else os.environ.get("APPDATA", "")
    if win32 and win_appdata:
        root = Path(win_appdata)
    else:
        root = base_home / ".config"

    new_dir = root / "entity-tracker-hud"
    old_dir = root / "dbd-input-overlay"
    new_cfg = new_dir / "config.toml"
    old_cfg = old_dir / "config.toml"

    if not new_cfg.exists() and old_cfg.is_file():
        try:
            new_dir.mkdir(parents=True, exist_ok=True)
            shutil.copy2(old_cfg, new_cfg)
            old_env = old_dir / "upload.env"
            new_env = new_dir / "upload.env"
            if not new_env.exists() and old_env.is_file():
                shutil.copy2(old_env, new_env)
        except OSError:
            return old_cfg
    return new_cfg


MAP_DISPLAY_MODES = ("box", "clock", "minimal")
INPUT_MODES = ("kbm", "xbox", "playstation")

# Gameplay slots that players commonly rebind in Dead by Daylight
REBINDABLE_SLOTS: tuple[str, ...] = (
    "Q",
    "E",
    "R",
    "F",
    "SHIFT",
    "CTRL",
    "ALT",
    "SPACE",
)

# All valid target keys/buttons a keycap slot can be rebound to
BINDABLE_KEYS: tuple[str, ...] = (
    "Q",
    "W",
    "E",
    "R",
    "T",
    "Y",
    "A",
    "S",
    "D",
    "F",
    "G",
    "H",
    "Z",
    "X",
    "C",
    "V",
    "B",
    "N",
    "M",
    "TAB",
    "CAPS",
    "SHIFT",
    "CTRL",
    "ALT",
    "SPACE",
    "1",
    "2",
    "3",
    "4",
    "5",
    "M1",
    "M2",
    "M3",
    "M4",
    "M5",
)
_VALID_BIND_TARGETS = frozenset(
    set(BINDABLE_KEYS) | {chr(c) for c in range(ord("A"), ord("Z") + 1)} | {str(d) for d in range(10)}
)
_BASE_KEY_TARGETS = frozenset(
    {
        "Q",
        "W",
        "E",
        "R",
        "A",
        "S",
        "D",
        "F",
        "SPACE",
        "SHIFT",
        "CTRL",
        "ALT",
        "1",
        "2",
        "3",
        "4",
        "5",
        "M1",
        "M2",
        "M3",
        "M4",
        "M5",
    }
)


def normalize_key_bindings(raw: dict | None) -> dict[str, str]:
    """Validate and prune custom keycap bindings so only non-default overrides remain."""
    if not isinstance(raw, dict):
        return {}
    clean: dict[str, str] = {}
    for slot, target in raw.items():
        slot_norm = str(slot).strip().upper()
        target_norm = str(target).strip().upper()
        if slot_norm not in REBINDABLE_SLOTS:
            continue
        if target_norm not in _VALID_BIND_TARGETS:
            continue
        if target_norm != slot_norm:
            clean[slot_norm] = target_norm
    return clean


@dataclass
class Config:
    output: str = ""
    master_scale: float = 1.0
    anchor: str = "top-right"
    scale: float = 1.0
    margin: int = 16
    pos_x: float | None = None
    pos_y: float | None = None
    panel_alpha: float = 0.28
    accent: str = "#ff334b"
    font: str = "Sans"
    show_input: bool = True
    input_mode: str = "kbm"
    show_numbers: bool = True
    show_extra_keys: bool = True
    show_mouse: bool = True
    show_m4: bool = True
    show_m5: bool = True
    show_scroll: bool = True
    key_bindings: dict[str, str] = field(default_factory=dict)
    mouse_device: str = ""
    keyboard_device: str = ""
    controller_device: str = ""
    settings_hotkey: str = "F8"
    show_history: bool = False
    history_anchor: str = "top-left"
    history_scale: float = 1.0
    history_margin: int = 16
    history_pos_x: float | None = None
    history_pos_y: float | None = None
    history_limit: int = 20
    history_palette: str = "website"
    history_header: bool = False
    history_role: str = "all"
    history_api_url: str = DEFAULT_API_URL
    show_stats: bool = False
    stats_anchor: str = "top-left"
    stats_scale: float = 1.0
    stats_margin: int = 16
    stats_pos_x: float | None = None
    stats_pos_y: float | None = None
    stats_period: str = "all"
    stats_show_overall: bool = True
    stats_show_survivor: bool = True
    stats_show_killer: bool = True
    stats_show_recent_roles: bool = True
    stats_show_session: bool = False
    show_chase: bool = False
    chase_anchor: str = "top-right"
    chase_scale: float = 1.0
    chase_margin: int = 16
    chase_pos_x: float | None = None
    chase_pos_y: float | None = None
    chase_limit: int = 5
    chase_stats: bool = True
    chase_toggle_key: str = "F1"
    chase_cancel_key: str = "F2"
    chase_reset_key: str = "F3"
    show_recording: bool = False
    record_anchor: str = "top-right"
    record_scale: float = 1.0
    record_margin: int = 16
    record_pos_x: float | None = None
    record_pos_y: float | None = None
    record_toggle_key: str = "F4"
    record_warn_minutes: int = DEFAULT_WARN_MINUTES
    record_idle_remind_sec: int = DEFAULT_IDLE_REMIND_SECONDS
    record_min_seconds: int = DEFAULT_MIN_RECORD_SECONDS
    record_mic: str = DEFAULT_MIC_SOURCE
    record_auto_audio: bool = False
    record_auto_start: str = "prelobby"
    show_map: bool = False
    map_anchor: str = "bottom-right"
    map_scale: float = 1.0
    map_margin: int = 16
    map_pos_x: float | None = None
    map_pos_y: float | None = None
    map_alpha: float = 0.52
    map_display_mode: str = "box"
    map_picker_key: str = "F5"
    map_mode_cycle_key: str = "F6"
    map_auto_detect: bool = True
    map_custom_variants: bool = True

    def effective_scale(self, item_scale: float) -> float:
        return max(0.5, min(2.5, round(item_scale * self.master_scale, 3)))

    def bound_key(self, slot: str) -> str:
        """Return the active input name bound to a layout keycap slot."""
        slot_norm = slot.upper()
        target = self.key_bindings.get(slot_norm)
        if target and target in _VALID_BIND_TARGETS:
            return target
        return slot_norm

    def custom_extra_key_names(self) -> frozenset[str]:
        """Return non-default key names that input readers should decode as active keys."""
        return frozenset(
            target
            for target in self.key_bindings.values()
            if target in _VALID_BIND_TARGETS and target not in _BASE_KEY_TARGETS
        )


def _clamp(value: float, low: float, high: float) -> float:
    return max(low, min(high, value))


def load_config(path: Path) -> Config:
    data: dict = {}
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except FileNotFoundError:
        return Config()
    except (OSError, tomllib.TOMLDecodeError) as exc:
        raise ValueError(f"Config could not be read: {exc}") from exc

    cfg = Config()
    if "output" in data:
        cfg.output = str(data["output"])
    if "master_scale" in data:
        cfg.master_scale = _clamp(float(data["master_scale"]), 0.6, 2.0)
    if "anchor" in data:
        anchor = str(data["anchor"])
        cfg.anchor = anchor if anchor in ANCHORS else "top-right"
    if "scale" in data:
        cfg.scale = _clamp(float(data["scale"]), 0.6, 2.0)
    if "margin" in data:
        cfg.margin = max(0, int(data["margin"]))
    if "pos_x" in data and "pos_y" in data:
        cfg.pos_x = _clamp(float(data["pos_x"]), 0.0, 1.0)
        cfg.pos_y = _clamp(float(data["pos_y"]), 0.0, 1.0)
    if "panel_alpha" in data:
        cfg.panel_alpha = _clamp(float(data["panel_alpha"]), 0.0, 1.0)
    if "accent" in data:
        cfg.accent = str(data["accent"])
    if "font" in data:
        cfg.font = str(data["font"])
    if "show_input" in data:
        cfg.show_input = bool(data["show_input"])
    if "input_mode" in data:
        im = str(data["input_mode"]).strip().lower()
        cfg.input_mode = im if im in INPUT_MODES else "kbm"
    if "show_numbers" in data:
        cfg.show_numbers = bool(data["show_numbers"])
    if "show_extra_keys" in data:
        cfg.show_extra_keys = bool(data["show_extra_keys"])
    if "show_mouse" in data:
        cfg.show_mouse = bool(data["show_mouse"])
    if "show_m4" in data:
        cfg.show_m4 = bool(data["show_m4"])
    if "show_m5" in data:
        cfg.show_m5 = bool(data["show_m5"])
    if "show_scroll" in data:
        cfg.show_scroll = bool(data["show_scroll"])
    if "key_bindings" in data:
        cfg.key_bindings = normalize_key_bindings(data["key_bindings"])
    if "mouse_device" in data:
        cfg.mouse_device = str(data["mouse_device"])
    if "keyboard_device" in data:
        cfg.keyboard_device = str(data["keyboard_device"])
    if "controller_device" in data:
        cfg.controller_device = str(data["controller_device"])
    if "settings_hotkey" in data:
        key = str(data["settings_hotkey"]).strip().upper()
        cfg.settings_hotkey = key if key in F_KEYS else "F8"
    if "show_history" in data:
        cfg.show_history = bool(data["show_history"])
    if "history_anchor" in data:
        history_anchor = str(data["history_anchor"])
        cfg.history_anchor = history_anchor if history_anchor in ANCHORS else "top-left"
    if "history_scale" in data:
        cfg.history_scale = _clamp(float(data["history_scale"]), 0.6, 2.0)
    if "history_margin" in data:
        cfg.history_margin = max(0, int(data["history_margin"]))
    if "history_pos_x" in data and "history_pos_y" in data:
        cfg.history_pos_x = _clamp(float(data["history_pos_x"]), 0.0, 1.0)
        cfg.history_pos_y = _clamp(float(data["history_pos_y"]), 0.0, 1.0)
    if "history_limit" in data:
        cfg.history_limit = int(_clamp(int(data["history_limit"]), 5, 45))
    if "history_palette" in data:
        palette = str(data["history_palette"])
        cfg.history_palette = palette if palette in PALETTES else "website"
    if "history_header" in data:
        cfg.history_header = bool(data["history_header"])
    if "history_role" in data:
        role = str(data["history_role"]).strip().lower()
        cfg.history_role = role if role in HISTORY_ROLES else "all"
    if "history_api_url" in data:
        api_url = str(data["history_api_url"]).strip()
        if api_url:
            cfg.history_api_url = api_url
    if "show_stats" in data:
        cfg.show_stats = bool(data["show_stats"])
    if "stats_anchor" in data:
        stats_anchor = str(data["stats_anchor"])
        cfg.stats_anchor = stats_anchor if stats_anchor in ANCHORS else "top-left"
    if "stats_scale" in data:
        cfg.stats_scale = _clamp(float(data["stats_scale"]), 0.6, 2.0)
    if "stats_margin" in data:
        cfg.stats_margin = max(0, int(data["stats_margin"]))
    if "stats_pos_x" in data and "stats_pos_y" in data:
        cfg.stats_pos_x = _clamp(float(data["stats_pos_x"]), 0.0, 1.0)
        cfg.stats_pos_y = _clamp(float(data["stats_pos_y"]), 0.0, 1.0)
    if "stats_period" in data:
        period = str(data["stats_period"]).strip().lower()
        cfg.stats_period = period if period in STATS_PERIODS else "all"
    if "stats_show_overall" in data:
        cfg.stats_show_overall = bool(data["stats_show_overall"])
    if "stats_show_survivor" in data:
        cfg.stats_show_survivor = bool(data["stats_show_survivor"])
    if "stats_show_killer" in data:
        cfg.stats_show_killer = bool(data["stats_show_killer"])
    if "stats_show_recent_roles" in data:
        cfg.stats_show_recent_roles = bool(data["stats_show_recent_roles"])
    if "stats_show_session" in data:
        cfg.stats_show_session = bool(data["stats_show_session"])
    if "show_chase" in data:
        cfg.show_chase = bool(data["show_chase"])
    if "chase_anchor" in data:
        chase_anchor = str(data["chase_anchor"])
        cfg.chase_anchor = chase_anchor if chase_anchor in ANCHORS else "top-right"
    if "chase_scale" in data:
        cfg.chase_scale = _clamp(float(data["chase_scale"]), 0.6, 2.0)
    if "chase_margin" in data:
        cfg.chase_margin = max(0, int(data["chase_margin"]))
    if "chase_pos_x" in data and "chase_pos_y" in data:
        cfg.chase_pos_x = _clamp(float(data["chase_pos_x"]), 0.0, 1.0)
        cfg.chase_pos_y = _clamp(float(data["chase_pos_y"]), 0.0, 1.0)
    if "chase_limit" in data:
        cfg.chase_limit = int(_clamp(int(data["chase_limit"]), 1, 15))
    if "chase_stats" in data:
        cfg.chase_stats = bool(data["chase_stats"])
    if "chase_toggle_key" in data:
        key = str(data["chase_toggle_key"]).upper()
        cfg.chase_toggle_key = key if key in F_KEYS else "F1"
    if "chase_cancel_key" in data:
        key = str(data["chase_cancel_key"]).upper()
        cfg.chase_cancel_key = key if key in F_KEYS else "F2"
    if "chase_reset_key" in data:
        key = str(data["chase_reset_key"]).upper()
        cfg.chase_reset_key = key if key in F_KEYS else "F3"
    if "show_recording" in data:
        cfg.show_recording = bool(data["show_recording"])
    if "record_anchor" in data:
        record_anchor = str(data["record_anchor"])
        cfg.record_anchor = record_anchor if record_anchor in ANCHORS else "top-right"
    if "record_scale" in data:
        cfg.record_scale = _clamp(float(data["record_scale"]), 0.6, 2.0)
    if "record_margin" in data:
        cfg.record_margin = max(0, int(data["record_margin"]))
    if "record_pos_x" in data and "record_pos_y" in data:
        cfg.record_pos_x = _clamp(float(data["record_pos_x"]), 0.0, 1.0)
        cfg.record_pos_y = _clamp(float(data["record_pos_y"]), 0.0, 1.0)
    if "record_toggle_key" in data:
        key = str(data["record_toggle_key"]).upper()
        cfg.record_toggle_key = key if key in F_KEYS else "F4"
    if "record_warn_minutes" in data:
        cfg.record_warn_minutes = int(_clamp(int(data["record_warn_minutes"]), 1, 60))
    if "record_idle_remind_sec" in data:
        cfg.record_idle_remind_sec = int(_clamp(int(data["record_idle_remind_sec"]), 15, 900))
    if "record_min_seconds" in data:
        cfg.record_min_seconds = int(_clamp(int(data["record_min_seconds"]), 0, 1800))
    elif "record_min_minutes" in data:
        cfg.record_min_seconds = int(_clamp(round(float(data["record_min_minutes"]) * 60.0), 0, 1800))
    if "record_mic" in data:
        mic = str(data["record_mic"]).strip()
        if mic:
            cfg.record_mic = mic
    if "record_auto_audio" in data:
        cfg.record_auto_audio = bool(data["record_auto_audio"])
    elif "record_audio_experiment" in data:
        cfg.record_auto_audio = bool(data["record_audio_experiment"])
    if "record_auto_start" in data:
        mode = str(data["record_auto_start"]).lower()
        cfg.record_auto_start = mode if mode in AUTO_START_MODES else "prelobby"
    if "show_map" in data:
        cfg.show_map = bool(data["show_map"])
    if "map_anchor" in data:
        map_anchor = str(data["map_anchor"])
        cfg.map_anchor = map_anchor if map_anchor in ANCHORS else "bottom-right"
    if "map_scale" in data:
        cfg.map_scale = _clamp(float(data["map_scale"]), 0.6, 2.0)
    if "map_margin" in data:
        cfg.map_margin = max(0, int(data["map_margin"]))
    if "map_pos_x" in data and "map_pos_y" in data:
        cfg.map_pos_x = _clamp(float(data["map_pos_x"]), 0.0, 1.0)
        cfg.map_pos_y = _clamp(float(data["map_pos_y"]), 0.0, 1.0)
    if "map_alpha" in data:
        cfg.map_alpha = _clamp(float(data["map_alpha"]), 0.0, 1.0)
    if "map_display_mode" in data:
        md = str(data["map_display_mode"]).lower()
        cfg.map_display_mode = md if md in MAP_DISPLAY_MODES else "box"
    if "map_picker_key" in data:
        key = str(data["map_picker_key"]).upper()
        cfg.map_picker_key = key if key in F_KEYS else "F5"
    if "map_mode_cycle_key" in data:
        key = str(data["map_mode_cycle_key"]).upper()
        cfg.map_mode_cycle_key = key if key in F_KEYS else "F6"
    if "map_auto_detect" in data:
        cfg.map_auto_detect = bool(data["map_auto_detect"])
    if "map_custom_variants" in data:
        cfg.map_custom_variants = bool(data["map_custom_variants"])
    return cfg


def save_config(path: Path, cfg: Config) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = [
        f"output = {json.dumps(cfg.output)}",
        f"master_scale = {cfg.master_scale:g}",
        f"anchor = {json.dumps(cfg.anchor)}",
        f"scale = {cfg.scale:g}",
        f"margin = {cfg.margin}",
    ]
    if cfg.pos_x is not None and cfg.pos_y is not None:
        lines.append(f"pos_x = {cfg.pos_x:.4f}")
        lines.append(f"pos_y = {cfg.pos_y:.4f}")
    lines.extend(
        [
            f"panel_alpha = {cfg.panel_alpha:g}",
            f"accent = {json.dumps(cfg.accent)}",
            f"font = {json.dumps(cfg.font)}",
            f"show_input = {str(cfg.show_input).lower()}",
            f"input_mode = {json.dumps(cfg.input_mode)}",
            f"show_numbers = {str(cfg.show_numbers).lower()}",
            f"show_extra_keys = {str(cfg.show_extra_keys).lower()}",
            f"show_mouse = {str(cfg.show_mouse).lower()}",
            f"show_m4 = {str(cfg.show_m4).lower()}",
            f"show_m5 = {str(cfg.show_m5).lower()}",
            f"show_scroll = {str(cfg.show_scroll).lower()}",
            f"mouse_device = {json.dumps(cfg.mouse_device)}",
            f"keyboard_device = {json.dumps(cfg.keyboard_device)}",
            f"controller_device = {json.dumps(cfg.controller_device)}",
            f"settings_hotkey = {json.dumps(cfg.settings_hotkey)}",
            f"show_history = {str(cfg.show_history).lower()}",
            f"history_anchor = {json.dumps(cfg.history_anchor)}",
            f"history_scale = {cfg.history_scale:g}",
            f"history_margin = {cfg.history_margin}",
        ]
    )
    if cfg.history_pos_x is not None and cfg.history_pos_y is not None:
        lines.append(f"history_pos_x = {cfg.history_pos_x:.4f}")
        lines.append(f"history_pos_y = {cfg.history_pos_y:.4f}")
    lines.extend(
        [
            f"history_limit = {cfg.history_limit}",
            f"history_palette = {json.dumps(cfg.history_palette)}",
            f"history_header = {str(cfg.history_header).lower()}",
            f"history_role = {json.dumps(cfg.history_role)}",
            f"history_api_url = {json.dumps(cfg.history_api_url)}",
            f"show_stats = {str(cfg.show_stats).lower()}",
            f"stats_anchor = {json.dumps(cfg.stats_anchor)}",
            f"stats_scale = {cfg.stats_scale:g}",
            f"stats_margin = {cfg.stats_margin}",
        ]
    )
    if cfg.stats_pos_x is not None and cfg.stats_pos_y is not None:
        lines.append(f"stats_pos_x = {cfg.stats_pos_x:.4f}")
        lines.append(f"stats_pos_y = {cfg.stats_pos_y:.4f}")
    lines.extend(
        [
            f"stats_period = {json.dumps(cfg.stats_period)}",
            f"stats_show_overall = {str(cfg.stats_show_overall).lower()}",
            f"stats_show_survivor = {str(cfg.stats_show_survivor).lower()}",
            f"stats_show_killer = {str(cfg.stats_show_killer).lower()}",
            f"stats_show_recent_roles = {str(cfg.stats_show_recent_roles).lower()}",
            f"stats_show_session = {str(cfg.stats_show_session).lower()}",
            f"show_chase = {str(cfg.show_chase).lower()}",
            f"chase_anchor = {json.dumps(cfg.chase_anchor)}",
            f"chase_scale = {cfg.chase_scale:g}",
            f"chase_margin = {cfg.chase_margin}",
        ]
    )
    if cfg.chase_pos_x is not None and cfg.chase_pos_y is not None:
        lines.append(f"chase_pos_x = {cfg.chase_pos_x:.4f}")
        lines.append(f"chase_pos_y = {cfg.chase_pos_y:.4f}")
    lines.extend(
        [
            f"chase_limit = {cfg.chase_limit}",
            f"chase_stats = {str(cfg.chase_stats).lower()}",
            f"chase_toggle_key = {json.dumps(cfg.chase_toggle_key)}",
            f"chase_cancel_key = {json.dumps(cfg.chase_cancel_key)}",
            f"chase_reset_key = {json.dumps(cfg.chase_reset_key)}",
            f"show_recording = {str(cfg.show_recording).lower()}",
            f"record_anchor = {json.dumps(cfg.record_anchor)}",
            f"record_scale = {cfg.record_scale:g}",
            f"record_margin = {cfg.record_margin}",
        ]
    )
    if cfg.record_pos_x is not None and cfg.record_pos_y is not None:
        lines.append(f"record_pos_x = {cfg.record_pos_x:.4f}")
        lines.append(f"record_pos_y = {cfg.record_pos_y:.4f}")
    lines.extend(
        [
            f"record_toggle_key = {json.dumps(cfg.record_toggle_key)}",
            f"record_warn_minutes = {cfg.record_warn_minutes}",
            f"record_idle_remind_sec = {cfg.record_idle_remind_sec}",
            f"record_min_seconds = {cfg.record_min_seconds}",
            f"record_mic = {json.dumps(cfg.record_mic)}",
            f"record_auto_audio = {str(cfg.record_auto_audio).lower()}",
            f"record_auto_start = {json.dumps(cfg.record_auto_start)}",
            f"show_map = {str(cfg.show_map).lower()}",
            f"map_anchor = {json.dumps(cfg.map_anchor)}",
            f"map_scale = {cfg.map_scale:g}",
            f"map_margin = {cfg.map_margin}",
        ]
    )
    if cfg.map_pos_x is not None and cfg.map_pos_y is not None:
        lines.append(f"map_pos_x = {cfg.map_pos_x:.4f}")
        lines.append(f"map_pos_y = {cfg.map_pos_y:.4f}")
    lines.extend(
        [
            f"map_alpha = {cfg.map_alpha:g}",
            f"map_display_mode = {json.dumps(cfg.map_display_mode)}",
            f"map_picker_key = {json.dumps(cfg.map_picker_key)}",
            f"map_mode_cycle_key = {json.dumps(cfg.map_mode_cycle_key)}",
            f"map_auto_detect = {str(cfg.map_auto_detect).lower()}",
            f"map_custom_variants = {str(cfg.map_custom_variants).lower()}",
        ]
    )
    clean_binds = normalize_key_bindings(cfg.key_bindings)
    if clean_binds:
        lines.append("")
        lines.append("[key_bindings]")
        for slot in REBINDABLE_SLOTS:
            if slot in clean_binds:
                lines.append(f"{slot} = {json.dumps(clean_binds[slot])}")
    temporary = path.with_name(path.name + ".tmp")
    temporary.write_text("\n".join(lines) + "\n", encoding="utf-8")
    temporary.replace(path)
