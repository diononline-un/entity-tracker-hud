#!/usr/bin/env python3
"""Differential Functional & Visual Parity Validator: Rust v2 (`entity-tracker-hud`) vs Python v0.10.0 (`dbd_overlay`).

Executes identical test vectors across every domain engine (config, colors, position anchors,
all 11 layouts, input state, chase stopwatch, auto-recorder + Steam Overlay mute immunity,
history/home-stats streaks, 59-variant callout catalog + 180° flip + 15 EN/DE OCR banners + F5 picker,
OBS-WS v5 auth, updater security) and asserts exact parity.

Also renders all 12 HUD overlays & 16:9 Live-Verschieber monitor canvas via BOTH Python Cairo and
Rust tiny-skia, verifies identical pixel dimensions, and composes side-by-side comparison PNGs.
"""

from __future__ import annotations

import argparse
import json
import struct
import subprocess
import sys
import tempfile
from pathlib import Path

import cairo

REPO_ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(REPO_ROOT))

from dbd_overlay.chase import F_KEYS, ChaseState, format_duration
from dbd_overlay.colors import parse_hex_color
from dbd_overlay.config import Config, load_config, save_config
from dbd_overlay.history import (
    HistorySnapshot,
    classify_match,
    compute_stats_from_matches,
    demo_cells,
    demo_home_stats,
    parse_stats_payload,
)
from dbd_overlay.layout import (
    build_chase_layout,
    build_gamepad_layout,
    build_history_layout,
    build_layout,
    build_map_layout,
    build_record_layout,
    build_stats_layout,
)
from dbd_overlay.map_callout import (
    MapCalloutState,
    format_callout_pin_text,
    load_map_catalog,
    match_ocr_banner,
    rotate_clock_180,
    transform_floor,
)
from dbd_overlay.obs_recorder import compute_obs_v5_auth
from dbd_overlay.position import ANCHORS, anchor_origin, origin_to_ratios, resolve_origin
from dbd_overlay.platform_windows import peak_to_dbfs
from dbd_overlay.recorder import (
    AutoRecordEngine,
    RecordState,
    format_clock,
    format_min_threshold_badge,
    rms_dbfs_s16le,
)
from dbd_overlay.render import (
    ChaseRenderer,
    HistoryRenderer,
    MapCalloutRenderer,
    OverlayRenderer,
    RecordRenderer,
    StatsRenderer,
    _on_accent_fg,
)
from dbd_overlay.settings_canvas import CANVAS_WIDTH, draw_monitor_canvas
from dbd_overlay.state import OverlayState
from dbd_overlay.updater import (
    is_newer_version,
    parse_sha256sums,
    parse_version,
    validate_release_url,
)


def round4(v: float) -> float:
    return round(float(v), 4)


def run_python_parity_dump() -> dict:
    default_cfg = Config()

    raw_toml = """
master_scale = 9.5
scale = 0.1
panel_alpha = 2.0
accent = "not-a-color"
input_mode = "playstation"
settings_hotkey = "F1"
history_role = "killer"
history_limit = 99
stats_period = "week"
show_stats = true
record_min_seconds = 9999
map_display_mode = "clock"
[key_bindings]
E = "M4"
SPACE = "SPACE"
BAD = "Z"
"""
    with tempfile.TemporaryDirectory() as td:
        p1 = Path(td) / "c1.toml"
        p2 = Path(td) / "c2.toml"
        p1.write_text(raw_toml, encoding="utf-8")
        clamped_cfg = load_config(p1)
        save_config(p2, clamped_cfg)
        roundtrip_cfg = load_config(p2)
        p3 = Path(td) / "c3.toml"
        save_config(p3, roundtrip_cfg)
        roundtrip_equal = p2.read_text(encoding="utf-8") == p3.read_text(encoding="utf-8")

    colors_out = {}
    for hx in ("#ff334b", "#4fd08a", "#7fb2ff", "#09090b", "#f7f7f9", "#f0b243"):
        rgb = parse_hex_color(hx)
        fg = _on_accent_fg(rgb)
        colors_out[hx] = {
            "rgb": [round4(rgb[0]), round4(rgb[1]), round4(rgb[2])],
            "on_fg": [round4(fg[0]), round4(fg[1]), round4(fg[2])],
        }

    anchors_out = {}
    for anchor in ANCHORS:
        ax, ay = anchor_origin(anchor, 2560, 1440, 320, 140, 24)
        rx, ry = origin_to_ratios(ax, ay, 2560, 1440, 320, 140)
        ox, oy = resolve_origin(anchor, 2560, 1440, 320, 140, 24, rx, ry)
        anchors_out[anchor] = {
            "anchor_origin": [ax, ay],
            "ratios": [round4(rx), round4(ry)],
            "resolved": [ox, oy],
        }

    kbm_layout = build_layout(1.0, True, True, True, True, True)
    xbox_layout = build_gamepad_layout("xbox", 1.0)
    ps_layout = build_gamepad_layout("playstation", 1.0)
    sample_cells = demo_cells(15, role="all")
    hist_layout = build_history_layout(sample_cells, 1.0, True)
    stats_layout = build_stats_layout(
        show_overall=True,
        show_survivor=True,
        show_killer=True,
        show_session=False,
        show_recent_roles=True,
        scale=1.0,
    )
    chase_layout = build_chase_layout(6, 1.0, True)
    rec_layout = build_record_layout(1.0, False)
    map_single_layout = build_map_layout("active", 1, False, 1.0, 5, "box")
    map_dual_layout = build_map_layout("active", 2, False, 1.0, 5, "box")
    map_clock_layout = build_map_layout("active", 1, False, 1.0, 5, "clock")
    map_picker_layout = build_map_layout("active", 1, True, 1.0, 5, "box")

    ov_state = OverlayState()
    ov_state.press_key("W", "kb1")
    ov_state.press_key("W", "kb2")
    ov_state.release_key("W", "kb1")
    w_still_held = ov_state.is_active("W")
    ov_state.release_key("W", "kb2")
    w_released = not ov_state.is_active("W")
    ov_state.set_gamepad_stick("L", 0.05, 0.05)
    stick_in_deadzone = ov_state.snapshot().left_stick
    ov_state.set_gamepad_stick("L", 0.85, -0.50)
    stick_active = ov_state.snapshot().left_stick
    ov_state.press_gamepad_button("DPAD_LEFT", "pad1")
    ov_state.set_gamepad_axis("RT", 0.72)
    gp_snap = ov_state.snapshot()

    chase = ChaseState()
    hk = dict(toggle_key="F6", cancel_key="F7", reset_key="F10")
    chase.handle_hotkey("F6", True, "kb1", now=10.0, **hk)
    chase.handle_hotkey("F6", True, "kb2", now=10.05, **hk)
    chase.handle_hotkey("F6", False, "kb1", now=10.1, **hk)
    chase.handle_hotkey("F6", False, "kb2", now=10.1, **hk)
    chase.handle_hotkey("F6", True, "kb1", now=42.3, **hk)
    chase.handle_hotkey("F6", False, "kb1", now=42.4, **hk)
    chase.handle_hotkey("F6", True, "kb1", now=50.0, **hk)
    chase.handle_hotkey("F7", True, "kb1", now=65.0, **hk)
    chase.handle_hotkey("F6", False, "kb1", now=65.1, **hk)
    chase.handle_hotkey("F7", False, "kb1", now=65.1, **hk)
    chase.handle_hotkey("F6", True, "kb1", now=70.0, **hk)
    chase.handle_hotkey("F6", False, "kb1", now=70.1, **hk)
    chase_snap = chase.snapshot(now=88.5)

    eng = AutoRecordEngine()
    eng_events = []
    recording = False
    script = [
        (3.0, -30.0, True, False),
        (6.5, -90.0, True, False),
        (1.0, -28.0, True, False),
        (21.0, -28.0, True, False),
        (5.0, -90.0, True, True),
        (2.0, -28.0, True, False),
        (3.0, -90.0, True, False),
    ]
    elapsed_t = 0.0
    for dt, db, running, steam_ov in script:
        elapsed_t += dt
        cmd = eng.step(db, dt, recording=recording, dbd_running=running, ignore_silence=steam_ov, start_mode="loadscreen")
        if cmd == "start":
            recording = True
        elif cmd == "stop":
            recording = False
        phase = eng.pop_phase()
        if cmd is not None or phase is not None:
            eng_events.append({"t": round4(elapsed_t), "cmd": cmd, "phase": phase})

    pcm_half = struct.pack("<100h", *([16384] * 100))
    rec_state = RecordState(now=0.0)
    rec_state.mark_started(now=100.0)
    rec_snap = rec_state.snapshot(now=750.0, warn_minutes=10, idle_remind_seconds=120, auto_mode=False)

    sample_matches = [
        {"match_id": "m1", "role": "survivor", "outcome": "escaped", "played_at": "2026-12-28T10:00:00Z"},
        {"match_id": "m2", "role": "survivor", "outcome": "escaped", "played_at": "2026-12-28T10:20:00Z"},
        {"match_id": "m3", "role": "killer", "kills": 4, "played_at": "2026-12-28T10:40:00Z"},
        {"match_id": "m4", "role": "killer", "kills": 2, "played_at": "2026-12-28T11:00:00Z"},
        {"match_id": "m5", "role": "killer", "kills": 1, "played_at": "2026-12-28T11:20:00Z"},
        {"match_id": "m6", "role": "survivor", "outcome": "sacrificed", "played_at": "2026-12-28T11:40:00Z"},
        {"match_id": "m7", "role": "killer", "kills": 5, "is_2v8": True, "played_at": "2026-12-28T12:00:00Z"},
        {"match_id": "m8", "role": "killer", "kills": 4, "game_mode": "Calamari", "played_at": "2026-12-28T12:20:00Z"},
        {"match_id": "m9", "role": "killer", "kills": 2, "is_2v8": True, "played_at": "2026-12-28T12:40:00Z"},
        {"match_id": "m10", "role": "survivor", "outcome": "canceled", "played_at": "2026-12-28T13:00:00Z"},
    ]
    classified_cells = []
    classified_out = []
    for m in sample_matches:
        c = classify_match(m)
        classified_out.append({
            "id": m["match_id"],
            "role": c.role if c else None,
            "result": c.result if c else None,
        })
        if c is not None:
            classified_cells.append(c)
    computed_stats = compute_stats_from_matches(
        classified_cells, period="all", today=(2026, 12, 28), has_token=True, status="ok"
    )
    api_stats_raw = {
        "streaks": {
            "overall": {"current": 4, "currentType": "win", "best": 12, "worst": 5},
            "survivor": {"current": 2, "currentType": "loss", "best": 9, "worst": 4},
            "killer": {"current": 6, "currentType": "win", "best": 15, "worst": 3},
        },
        "survivor": {"matches": 110, "wins": 64, "losses": 46, "escape_rate": 58.4},
        "killer": {"matches": 90, "wins": 71, "losses": 19, "win_rate": 79.2},
    }
    parsed_api_stats = parse_stats_payload(api_stats_raw, computed_stats, period="all")

    catalog = load_map_catalog()
    orig_floor = catalog.realms[0].maps[0].variants[0].floors[0]
    flipped_floor = transform_floor(orig_floor, flipped_180=True)

    ocr_cases = [
        "COAL TOWER\nTHE MACMILLAN ESTATE",
        "KOHLENTURM\nDAS MACMILLAN-ANWESEN",
        "RPD EAST WING\nRACCOON CITY",
        "OSTFLUGEL DER POLIZEISTATION VON RACCOON CITY\nRACCOON CITY",
        "WRECKERS YARD\nAUTOHAVEN WRECKERS",
        "SCHROTTPLATZ\nAUTOHAVEN-SCHROTTPLATZ",
        "AUTOHAVEN-SCHROTTPLATZ",
        "BLOOD LODGE\nAUTOHAVEN WRECKERS",
        "SHATTERED SQUARE\nTHE DECIMATED BORGO",
        "DEAD DAWG SALOON\nGRAVE OF GLENVALE",
        "FATHER CAMPBELLS CHAPEL\nCROTUS PRENN ASYLUM",
        "MOTHER'S DWELLING\nRED FOREST",
        "MIDWICH ELEMENTARY SCHOOL\nSILENT HILL",
        "NOSTR0MO WRECKAGE\nDVARKA DEEPWOOD",
        "DEAD BY DAYLIGHT PRESS SPACE TO CONTINUE",
    ]
    ocr_out = []
    for txt in ocr_cases:
        m = match_ocr_banner(txt, catalog)
        ocr_out.append({
            "input": txt,
            "matched": (
                {
                    "realm_id": catalog.realms[m.realm_idx].id,
                    "map_slug": catalog.realms[m.realm_idx].maps[m.map_idx].slug,
                    "variant_idx": m.variant_idx,
                    "realm_only": m.realm_only,
                }
                if m
                else None
            ),
        })

    picker_st = MapCalloutState(catalog, include_custom_variants=False)
    picker_st.toggle_picker(now=100.0)
    for ch in ("C", "O", "A", "L"):
        picker_st.handle_picker_input(ch, now=100.5)
    picker_before = picker_st.snapshot(now=101.0)
    picker_matches = [m.map_name for m in picker_before.picker_items]
    picker_st.handle_picker_input("1", now=101.5)
    picker_after = picker_st.snapshot(now=102.0)

    def _url_ok(u: str) -> bool:
        try:
            validate_release_url(u)
            return True
        except ValueError:
            return False

    sums = parse_sha256sums("a" * 64)
    sums_pair = parse_sha256sums(f"{'a' * 64}  entity-tracker-hud-linux.tar.gz\n")

    return {
        "config": {
            "default_settings_hotkey": default_cfg.settings_hotkey,
            "default_record_toggle_key": default_cfg.record_toggle_key,
            "default_map_picker_key": default_cfg.map_picker_key,
            "clamped": {
                "master_scale": clamped_cfg.master_scale,
                "scale": clamped_cfg.scale,
                "panel_alpha": clamped_cfg.panel_alpha,
                "accent": clamped_cfg.accent,
                "input_mode": clamped_cfg.input_mode,
                "settings_hotkey": clamped_cfg.settings_hotkey,
                "history_role": clamped_cfg.history_role,
                "history_limit": clamped_cfg.history_limit,
                "stats_period": clamped_cfg.stats_period,
                "show_stats": clamped_cfg.show_stats,
                "record_min_seconds": clamped_cfg.record_min_seconds,
                "map_display_mode": clamped_cfg.map_display_mode,
                "key_bindings": dict(clamped_cfg.key_bindings),
            },
            "roundtrip_equal": roundtrip_equal,
        },
        "colors": colors_out,
        "anchors": anchors_out,
        "layouts": {
            "kbm": {"w": round4(kbm_layout.window_width), "h": round4(kbm_layout.window_height), "keys": len(kbm_layout.keycaps), "mouse_sides": len(kbm_layout.mouse_sides)},
            "xbox": {"w": round4(xbox_layout.window_width), "h": round4(xbox_layout.window_height), "face_buttons": len(xbox_layout.face_buttons)},
            "playstation": {"w": round4(ps_layout.window_width), "h": round4(ps_layout.window_height), "face_buttons": len(ps_layout.face_buttons)},
            "history": {"w": round4(hist_layout.window_width), "h": round4(hist_layout.window_height), "cells": len(hist_layout.cells)},
            "stats": {"w": round4(stats_layout.window_width), "h": round4(stats_layout.window_height), "cards": len(stats_layout.card_keys), "has_role_strips": stats_layout.survivor_strip_rect is not None and stats_layout.killer_strip_rect is not None},
            "chase": {"w": round4(chase_layout.window_width), "h": round4(chase_layout.window_height), "chips": len(chase_layout.chips)},
            "record": {"w": round4(rec_layout.window_width), "h": round4(rec_layout.window_height)},
            "map_single": {"w": round4(map_single_layout.window_width), "h": round4(map_single_layout.window_height)},
            "map_dual": {"w": round4(map_dual_layout.window_width), "h": round4(map_dual_layout.window_height)},
            "map_clock": {"w": round4(map_clock_layout.window_width), "h": round4(map_clock_layout.window_height)},
            "map_picker": {"w": round4(map_picker_layout.window_width), "h": round4(map_picker_layout.window_height)},
        },
        "input_state": {
            "w_still_held": w_still_held,
            "w_released": w_released,
            "stick_in_deadzone": [round4(stick_in_deadzone[0]), round4(stick_in_deadzone[1])],
            "stick_active": [round4(stick_active[0]), round4(stick_active[1])],
            "dpad_left": "DPAD_LEFT" in gp_snap.gamepad_buttons,
            "rt": round4(gp_snap.rt),
        },
        "chase": {
            "running": chase_snap.running,
            "elapsed": round4(chase_snap.elapsed),
            "history_len": len(chase_snap.chases),
            "first_formatted": format_duration(chase_snap.chases[0]),
            "avg_sec": round4(chase_snap.average),
            "best_sec": round4(chase_snap.best),
            "f_keys": list(F_KEYS),
        },
        "recorder": {
            "engine_events": eng_events,
            "rms_half_db": round4(rms_dbfs_s16le(pcm_half)),
            "peak_half_db": round4(peak_to_dbfs(0.5)),
            "format_clock_650": format_clock(650.0),
            "badge_180": format_min_threshold_badge(180),
            "badge_90": format_min_threshold_badge(90),
            "rec_elapsed": round4(rec_snap.elapsed),
            "rec_warn": rec_snap.over_warn,
        },
        "history_stats": {
            "classified": classified_out,
            "computed_overall": {
                "current": computed_stats.overall.current,
                "current_type": computed_stats.overall.current_type,
                "best": computed_stats.overall.best,
                "worst": computed_stats.overall.worst,
            },
            "computed_survivor": {
                "current": computed_stats.survivor_streak.current,
                "best": computed_stats.survivor_streak.best,
                "worst": computed_stats.survivor_streak.worst,
                "rate": round4(computed_stats.survivor.rate_pct) if computed_stats.survivor.rate_pct is not None else None,
            },
            "computed_killer": {
                "current": computed_stats.killer_streak.current,
                "best": computed_stats.killer_streak.best,
                "worst": computed_stats.killer_streak.worst,
                "rate": round4(computed_stats.killer.rate_pct) if computed_stats.killer.rate_pct is not None else None,
            },
            "computed_session": {
                "wins": computed_stats.today_wins,
                "losses": computed_stats.today_losses,
                "draws": computed_stats.today_draws,
                "best_streak": computed_stats.today_best_run,
            },
            "parsed_api_overall_best": parsed_api_stats.overall.best,
            "parsed_api_killer_rate": round4(parsed_api_stats.killer.rate_pct) if parsed_api_stats.killer.rate_pct is not None else None,
        },
        "maps": {
            "realm_count": len(catalog.realms),
            "map_count": len(catalog.maps),
            "variant_count": sum(len(m.variants) for m in catalog.maps),
            "rotate_clock_12": rotate_clock_180(12),
            "rotate_clock_3": rotate_clock_180(3),
            "pin_text_dedup": format_callout_pin_text(3, "3 Shack"),
            "flipped_first_callout_xy": (
                [round4(flipped_floor.callouts[0].x), round4(flipped_floor.callouts[0].y), float(flipped_floor.callouts[0].clock)]
                if flipped_floor.callouts
                else None
            ),
            "ocr_cases": ocr_out,
            "picker_matches": picker_matches,
            "picker_selected_map": picker_after.map_def.name if picker_after.map_def else None,
        },
        "obs_auth": compute_obs_v5_auth("supersecretpassword", "salt123", "challenge456"),
        "updater": {
            "parse_v0_10_0": list(parse_version("v0.10.0")),
            "is_newer_0_11_vs_0_10": is_newer_version("0.11.0", "0.10.0"),
            "is_newer_0_10_vs_0_10": is_newer_version("0.10.0", "0.10.0"),
            "allow_github": _url_ok("https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.10.0/a.tar.gz"),
            "block_http": _url_ok("http://github.com/diononline-un/entity-tracker-hud/releases/download/v0.10.0/a.tar.gz"),
            "block_evil": _url_ok("https://evil.example.com/a.tar.gz"),
            "sums_invalid_empty": len(sums) == 0,
            "sums_valid_has_entry": "entity-tracker-hud-linux.tar.gz" in sums_pair,
        },
    }


def render_python_previews(out_dir: Path) -> dict[str, tuple[int, int]]:
    out_dir.mkdir(parents=True, exist_ok=True)
    sizes: dict[str, tuple[int, int]] = {}
    cfg = Config(
        show_stats=True,
        show_history=True,
        show_chase=True,
        show_recording=True,
        show_map=True,
        history_header=True,
        stats_show_session=True,
    )

    def _render_to_png(name: str, w: float, h: float, draw_fn) -> None:
        iw = max(4, int(round(w)))
        ih = max(4, int(round(h)))
        surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, iw, ih)
        cr = cairo.Context(surf)
        draw_fn(cr, iw, ih)
        surf.write_to_png(str(out_dir / f"{name}.png"))
        sizes[name] = (iw, ih)

    # 1. Input KBM
    st = OverlayState()
    st.press_key("W", "demo")
    st.press_key("SHIFT_L", "demo")
    st.press_key("SPACE", "demo")
    st.press_button("M1", "demo")
    st.add_motion(420.0, -180.0)
    st.update(0.05)
    kbm_lay = build_layout(1.0, cfg.show_numbers, cfg.show_mouse, cfg.show_m4, cfg.show_m5, cfg.show_extra_keys)
    kbm_r = OverlayRenderer(st, cfg, kbm_lay, 1.0)
    kbm_r.tick(0.25)
    _render_to_png("input_kbm", kbm_lay.window_width, kbm_lay.window_height, lambda cr, w, h: kbm_r.draw(None, cr, w, h))

    # 2. Xbox & 3. PlayStation
    gp_st = OverlayState()
    gp_st.press_gamepad_button("SOUTH", "pad")
    gp_st.press_gamepad_button("RB", "pad")
    gp_st.set_gamepad_axis("RT", 0.85)
    gp_st.set_gamepad_stick("L", 0.8, -0.45)
    gp_st.set_gamepad_stick("R", -0.5, 0.3)
    for style in ("xbox", "playstation"):
        c_gp = Config(**{**cfg.__dict__, "input_mode": style})
        lay = build_gamepad_layout(style, 1.0)
        rend = OverlayRenderer(gp_st, c_gp, lay, 1.0)
        rend.tick(0.25)
        _render_to_png(f"input_{style}", lay.window_width, lay.window_height, lambda cr, w, h, r=rend: r.draw(None, cr, w, h))

    # 4. Recent Form
    cells = demo_cells(cfg.history_limit, role="all")
    h_snap = HistorySnapshot(cells=tuple(cells), status="Demo", has_token=True)
    h_lay = build_history_layout(cells, 1.0, cfg.history_header)
    h_r = HistoryRenderer(h_snap, cfg, h_lay, 1.0)
    _render_to_png("history", h_lay.window_width, h_lay.window_height, lambda cr, w, h: h_r.draw(None, cr, w, h))

    # 5. Home Stats Board
    s_snap = demo_home_stats("all")
    s_lay = build_stats_layout(
        show_overall=cfg.stats_show_overall,
        show_survivor=cfg.stats_show_survivor,
        show_killer=cfg.stats_show_killer,
        show_session=cfg.stats_show_session,
        show_recent_roles=cfg.stats_show_recent_roles,
        scale=1.0,
    )
    s_r = StatsRenderer(s_snap, cfg, s_lay, 1.0)
    _render_to_png("stats", s_lay.window_width, s_lay.window_height, lambda cr, w, h: s_r.draw(None, cr, w, h))

    # 6. Chase
    cs = ChaseState()
    cs.seed_demo(now=100.0)
    c_snap = cs.snapshot(now=102.0)
    c_lay = build_chase_layout(min(len(c_snap.chases), cfg.chase_limit), 1.0, cfg.chase_stats)
    c_r = ChaseRenderer(c_snap, cfg, c_lay, 1.0)
    _render_to_png("chase", c_lay.window_width, c_lay.window_height, lambda cr, w, h: c_r.draw(None, cr, w, h))

    # 7. Recorder
    rs = RecordState(now=0.0)
    rs.seed_demo(now=100.0)
    r_snap = rs.snapshot(now=101.0, warn_minutes=cfg.record_warn_minutes, idle_remind_seconds=cfg.record_idle_remind_sec, auto_mode=True)
    r_lay = build_record_layout(1.0, True)
    r_r = RecordRenderer(r_snap, cfg, r_lay, 1.0)
    _render_to_png("record_active", r_lay.window_width, r_lay.window_height, lambda cr, w, h: r_r.draw(None, cr, w, h))

    # 8. Callout Maps
    cat = load_map_catalog()
    ms = MapCalloutState(cat, include_custom_variants=True)
    ms.select_by_slug("coal-tower", 0)
    m_lay = build_map_layout("active", 1, False, 1.0, 5, "box")
    m_r = MapCalloutRenderer(ms.snapshot(1.0), cfg, m_lay, 1.0)
    _render_to_png("map_single", m_lay.window_width, m_lay.window_height, lambda cr, w, h: m_r.draw(None, cr, w, h))

    ms.handle_numpad("KP5", now=1.1)
    mf_r = MapCalloutRenderer(ms.snapshot(1.2), cfg, m_lay, 1.0)
    _render_to_png("map_flipped", m_lay.window_width, m_lay.window_height, lambda cr, w, h: mf_r.draw(None, cr, w, h))

    ms.select_by_slug("midwich-elementary-school", 0)
    d_lay = build_map_layout("active", 2, False, 1.0, 5, "box")
    d_r = MapCalloutRenderer(ms.snapshot(1.3), cfg, d_lay, 1.0)
    _render_to_png("map_dual", d_lay.window_width, d_lay.window_height, lambda cr, w, h: d_r.draw(None, cr, w, h))

    ms.toggle_picker(now=2.0)
    ms.handle_picker_input("C", now=2.1)
    ms.handle_picker_input("O", now=2.2)
    p_snap = ms.snapshot(2.3)
    p_lay = build_map_layout("active", 1, True, 1.0, max(1, len(p_snap.picker_items)), "box")
    p_r = MapCalloutRenderer(p_snap, cfg, p_lay, 1.0)
    _render_to_png("map_picker", p_lay.window_width, p_lay.window_height, lambda cr, w, h: p_r.draw(None, cr, w, h))

    # 9. Standalone 16:9 Live-Verschieber Monitor Canvas
    ch = max(204, min(332, int(round(CANVAS_WIDTH * (1440 / 2560)))))
    dims = {
        "input": (240, 120),
        "history": (220, 56),
        "stats": (346, 152),
        "chase": (240, 62),
        "record": (180, 48),
        "map": (244, 276),
    }
    _render_to_png(
        "settings_canvas",
        CANVAS_WIDTH,
        ch,
        lambda cr, w, h: draw_monitor_canvas(
            cr, w, h, config=cfg, mon_w=2560, mon_h=1440, dims=dims, selected_item="input", hover_item="stats", hover_snap=None
        ),
    )
    return sizes


def build_side_by_side_sheet(names: list[str], py_dir: Path, rs_dir: Path, out_png: Path) -> None:
    rows = []
    max_col_w = 100
    total_h = 46
    for name in names:
        p_surf = cairo.ImageSurface.create_from_png(str(py_dir / f"{name}.png"))
        r_surf = cairo.ImageSurface.create_from_png(str(rs_dir / f"{name}.png"))
        max_col_w = max(max_col_w, p_surf.get_width(), r_surf.get_width())
        row_h = max(p_surf.get_height(), r_surf.get_height())
        rows.append((name, p_surf, r_surf, row_h))
        total_h += row_h + 36

    pad = 18
    sheet_w = pad * 3 + max_col_w * 2
    sheet = cairo.ImageSurface(cairo.FORMAT_ARGB32, sheet_w, total_h)
    cr = cairo.Context(sheet)
    cr.set_source_rgb(0.055, 0.055, 0.068)
    cr.paint()

    cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_BOLD)
    cr.set_font_size(14.0)
    cr.set_source_rgb(0.97, 0.97, 0.98)
    cr.move_to(pad, 26)
    cr.show_text("Python v0.10.0 (Cairo / Pango)")
    cr.set_source_rgb(1.0, 0.20, 0.294)
    cr.move_to(pad * 2 + max_col_w, 26)
    cr.show_text("Rust v2 (tiny-skia / cosmic-text)")

    y = 44
    for name, p_surf, r_surf, row_h in rows:
        cr.set_font_size(11.0)
        cr.set_source_rgb(0.62, 0.62, 0.66)
        cr.move_to(pad, y + 12)
        cr.show_text(f"{name}  ({p_surf.get_width()}x{p_surf.get_height()} vs {r_surf.get_width()}x{r_surf.get_height()})")
        y += 18

        cr.set_source_surface(p_surf, pad, y)
        cr.paint()
        cr.set_source_surface(r_surf, pad * 2 + max_col_w, y)
        cr.paint()

        y += row_h + 18
        cr.set_source_rgb(0.15, 0.15, 0.17)
        cr.set_line_width(1.0)
        cr.move_to(pad, y - 9)
        cr.line_to(sheet_w - pad, y - 9)
        cr.stroke()

    sheet.write_to_png(str(out_png))


def compare_dicts(py_val, rs_val, path: str = "") -> list[str]:
    diffs: list[str] = []
    if type(py_val) is not type(rs_val):
        if isinstance(py_val, (int, float)) and isinstance(rs_val, (int, float)):
            if abs(float(py_val) - float(rs_val)) > 1e-3:
                diffs.append(f"{path}: python={py_val!r} != rust={rs_val!r}")
            return diffs
        diffs.append(f"{path}: type mismatch python={type(py_val).__name__}({py_val!r}) != rust={type(rs_val).__name__}({rs_val!r})")
        return diffs
    if isinstance(py_val, dict):
        all_keys = sorted(set(py_val.keys()) | set(rs_val.keys()))
        for k in all_keys:
            sub = f"{path}.{k}" if path else k
            if k not in py_val:
                diffs.append(f"{sub}: missing in python (rust={rs_val[k]!r})")
            elif k not in rs_val:
                diffs.append(f"{sub}: missing in rust (python={py_val[k]!r})")
            else:
                diffs.extend(compare_dicts(py_val[k], rs_val[k], sub))
    elif isinstance(py_val, list):
        if len(py_val) != len(rs_val):
            diffs.append(f"{path}: len mismatch python={len(py_val)} != rust={len(rs_val)}")
        else:
            for i, (a, b) in enumerate(zip(py_val, rs_val)):
                diffs.extend(compare_dicts(a, b, f"{path}[{i}]"))
    elif isinstance(py_val, float):
        if abs(py_val - rs_val) > 1e-3:
            diffs.append(f"{path}: python={py_val} != rust={rs_val}")
    elif py_val != rs_val:
        diffs.append(f"{path}: python={py_val!r} != rust={rs_val!r}")
    return diffs


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust-bin", required=True, help="Path to compiled entity-tracker-hud Rust binary")
    parser.add_argument("--out-dir", required=True, help="Directory for parity JSON & side-by-side PNG previews")
    args = parser.parse_args()

    out_dir = Path(args.out_dir)
    out_dir.mkdir(parents=True, exist_ok=True)

    rust_json_path = out_dir / "parity_rust.json"
    py_json_path = out_dir / "parity_python.json"

    print("1. Running Rust --parity-dump ...")
    subprocess.run([args.rust_bin, "--parity-dump", str(rust_json_path)], check=True)
    rust_dump = json.loads(rust_json_path.read_text(encoding="utf-8"))

    print("2. Running Python v0.10.0 reference parity suite ...")
    py_dump = run_python_parity_dump()
    py_json_path.write_text(json.dumps(py_dump, indent=2), encoding="utf-8")

    diffs = compare_dicts(py_dump, rust_dump)
    if diffs:
        print(f"PARITY MISMATCHES ({len(diffs)}):")
        for d in diffs:
            print(f"  - {d}")
        return 1
    print("✓ 100% EXACT FUNCTIONAL PARITY across all 10 subsystems (0 differences)!")

    rs_img_dir = out_dir / "rust"
    py_img_dir = out_dir / "python"
    print("3. Rendering Rust --render-previews ...")
    subprocess.run([args.rust_bin, "--render-previews", str(rs_img_dir)], check=True)

    print("4. Rendering Python v0.10.0 Cairo reference previews ...")
    py_sizes = render_python_previews(py_img_dir)

    shared_names = [
        "input_kbm",
        "input_xbox",
        "input_playstation",
        "history",
        "stats",
        "chase",
        "record_active",
        "map_single",
        "map_flipped",
        "map_dual",
        "map_picker",
        "settings_canvas",
    ]
    dim_errors = []
    for name in shared_names:
        rs_surf = cairo.ImageSurface.create_from_png(str(rs_img_dir / f"{name}.png"))
        rs_wh = (rs_surf.get_width(), rs_surf.get_height())
        py_wh = py_sizes[name]
        if rs_wh != py_wh:
            dim_errors.append(f"{name}: python={py_wh} != rust={rs_wh}")
    if dim_errors:
        print("DIMENSION MISMATCHES:")
        for e in dim_errors:
            print(f"  - {e}")
        return 1
    print(f"✓ 100% EXACT PIXEL DIMENSION MATCH across all {len(shared_names)} overlays & Live-Verschieber!")

    build_side_by_side_sheet(
        ["input_kbm", "input_xbox", "input_playstation", "history", "stats", "chase", "record_active"],
        py_img_dir,
        rs_img_dir,
        out_dir / "comparison_overlays.png",
    )
    build_side_by_side_sheet(
        ["map_single", "map_flipped", "map_dual", "map_picker", "settings_canvas"],
        py_img_dir,
        rs_img_dir,
        out_dir / "comparison_maps_canvas.png",
    )
    print(f"✓ Wrote side-by-side contact sheets to {out_dir}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
