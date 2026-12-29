//! Headless differential parity dump (`--parity-dump`) and visual PNG preview renderer (`--render-previews`).
//!
//! Lets automated validation verify 100% behavioral & geometric parity against Python `v0.10.0`
//! and produce side-by-side PNG previews of every HUD overlay and Settings tab without a display.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

use et_core::chase::{format_duration, ChaseState, F_KEYS};
use et_core::colors::{on_accent_fg, parse_hex_default};
use et_core::config::{format_config_toml, load_config_from_str, Config};
use et_core::history::{
    classify_match, compute_stats_from_matches, demo_cells, demo_home_stats, parse_stats_payload,
    HistoryCell, HistorySnapshot,
};
use et_core::layout::{
    build_chase_layout, build_gamepad_layout, build_history_layout, build_kbm_layout, build_layout,
    build_map_layout, build_record_layout, build_stats_layout, InputLayout,
};
use et_core::map_callout::{
    format_callout_pin_text, load_embedded_catalog, match_ocr_banner, rotate_clock_180,
    transform_floor, MapCalloutState,
};
use et_core::obs_recorder::compute_obs_v5_auth;
use et_core::position::{anchor_origin, origin_to_ratios, resolve_origin, ANCHORS};
use et_core::recorder::{
    format_clock, format_min_threshold_badge, peak_to_dbfs, rms_dbfs_s16le, AutoRecordEngine,
    RecordState,
};
use et_core::state::OverlayState;
use et_core::updater::{is_newer_version, parse_sha256sums, parse_version, validate_release_url};
use et_render::canvas::{pixmap_to_png_bytes, Canvas, TextEngine};
use et_render::chase_record::{render_chase_overlay, render_record_overlay};
use et_render::history::{render_history_overlay, render_stats_overlay};
use et_render::input::{render_input_overlay, InputAnimator};
use et_render::map_callout::render_map_callout_overlay;
use et_render::new_pixmap;
use et_render::settings_canvas::{canvas_height_for_monitor, draw_monitor_canvas, CANVAS_WIDTH};
use et_settings::events::SettingsTab;
use et_settings::{render_settings_pixmap, SettingsUi};
use serde_json::{json, Value};
use tiny_skia::Pixmap;

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

pub fn run_parity_dump(out_path: &Path) -> Result<(), String> {
    let default_cfg = Config::default();

    // 1. Config TOML roundtrip + clamping
    let raw_toml = r##"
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
"##;
    let clamped_cfg = load_config_from_str(raw_toml).map_err(|e| e.to_string())?;
    let saved_toml = format_config_toml(&clamped_cfg);
    let roundtrip_cfg = load_config_from_str(&saved_toml).map_err(|e| e.to_string())?;

    // 2. Colors & WCAG contrast
    let mut colors_out = serde_json::Map::new();
    for hex in ["#ff334b", "#4fd08a", "#7fb2ff", "#09090b", "#f7f7f9", "#f0b243"] {
        let rgb = parse_hex_default(hex);
        let fg = on_accent_fg(rgb);
        colors_out.insert(
            hex.to_string(),
            json!({
                "rgb": [round4(rgb.0 as f64), round4(rgb.1 as f64), round4(rgb.2 as f64)],
                "on_fg": [round4(fg.0 as f64), round4(fg.1 as f64), round4(fg.2 as f64)],
            }),
        );
    }

    // 3. Position anchors & free ratios
    let mut anchors_out = serde_json::Map::new();
    for &anchor in ANCHORS {
        let (ax, ay) = anchor_origin(anchor, 2560.0, 1440.0, 320.0, 140.0, 24);
        let (rx, ry) = origin_to_ratios(ax as f64, ay as f64, 2560.0, 1440.0, 320.0, 140.0);
        let (ox, oy) = resolve_origin(anchor, 2560.0, 1440.0, 320.0, 140.0, 24, Some(rx), Some(ry));
        anchors_out.insert(
            anchor.to_string(),
            json!({
                "anchor_origin": [ax, ay],
                "ratios": [round4(rx), round4(ry)],
                "resolved": [ox, oy],
            }),
        );
    }

    // 4. All 7 layout builders
    let kbm_layout = build_layout(1.0, true, true, true, true, true);
    let xbox_layout = build_gamepad_layout("xbox", 1.0);
    let ps_layout = build_gamepad_layout("playstation", 1.0);
    let sample_cells = demo_cells(15, "all");
    let hist_layout = build_history_layout(&sample_cells, 1.0, true);
    let stats_layout = build_stats_layout(true, true, true, false, true, 1.0);
    let chase_layout = build_chase_layout(6, 1.0, true);
    let rec_layout = build_record_layout(1.0, false);
    let map_single_layout = build_map_layout("active", 1, false, 1.0, 5, "box");
    let map_dual_layout = build_map_layout("active", 2, false, 1.0, 5, "box");
    let map_clock_layout = build_map_layout("active", 1, false, 1.0, 5, "clock");
    let map_picker_layout = build_map_layout("active", 1, true, 1.0, 5, "box");

    // 5. OverlayState (KBM + Gamepad refcount & radial deadzone)
    let mut ov_state = OverlayState::default();
    ov_state.press_key("W", "kb1");
    ov_state.press_key("W", "kb2");
    ov_state.release_key("W", "kb1");
    let w_still_held = ov_state.snapshot().is_active("W");
    ov_state.release_key("W", "kb2");
    let w_released = !ov_state.snapshot().is_active("W");
    ov_state.set_gamepad_stick("L", 0.05, 0.05);
    let stick_in_deadzone = ov_state.snapshot().left_stick;
    ov_state.set_gamepad_stick("L", 0.85, -0.50);
    let stick_active = ov_state.snapshot().left_stick;
    ov_state.press_gamepad_button("DPAD_LEFT", "pad1");
    ov_state.set_gamepad_axis("RT", 0.72);
    let gp_snap = ov_state.snapshot();

    // 6. ChaseState scenario
    let mut chase = ChaseState::new();
    chase.handle_hotkey("F6", true, "kb1", "F6", "F7", "F10", 10.0);
    chase.handle_hotkey("F6", true, "kb2", "F6", "F7", "F10", 10.05); // multi-kb dedup
    chase.handle_hotkey("F6", false, "kb1", "F6", "F7", "F10", 10.1);
    chase.handle_hotkey("F6", false, "kb2", "F6", "F7", "F10", 10.1);
    chase.handle_hotkey("F6", true, "kb1", "F6", "F7", "F10", 42.3);
    chase.handle_hotkey("F6", false, "kb1", "F6", "F7", "F10", 42.4);
    chase.handle_hotkey("F6", true, "kb1", "F6", "F7", "F10", 50.0);
    chase.handle_hotkey("F7", true, "kb1", "F6", "F7", "F10", 65.0); // cancel
    chase.handle_hotkey("F6", false, "kb1", "F6", "F7", "F10", 65.1);
    chase.handle_hotkey("F7", false, "kb1", "F6", "F7", "F10", 65.1);
    chase.handle_hotkey("F6", true, "kb1", "F6", "F7", "F10", 70.0);
    chase.handle_hotkey("F6", false, "kb1", "F6", "F7", "F10", 70.1);
    let chase_snap = chase.snapshot(88.5);

    // 7. AutoRecordEngine + RecordState + audio dBFS
    let mut eng = AutoRecordEngine::new();
    let mut eng_events: Vec<Value> = Vec::new();
    let mut recording = false;
    // (dt, dbfs, dbd_running, ignore_silence)
    let script: &[(f64, f64, bool, bool)] = &[
        (3.0, -30.0, true, false), // menu audio established (>= 2.5s)
        (6.5, -90.0, true, false), // loadscreen silence >= 6.0s -> start!
        (1.0, -28.0, true, false), // trial audio returns -> trial_spawned!
        (21.0, -28.0, true, false), // >= 20s -> stop armed
        (5.0, -90.0, true, true),  // Steam overlay open -> MUST NOT STOP!
        (2.0, -28.0, true, false), // overlay closed, audio back
        (3.0, -90.0, true, false), // tally silence >= 2.5s -> stop!
    ];
    let mut elapsed_t = 0.0;
    for &(dt, db, running, steam_ov) in script {
        elapsed_t += dt;
        let cmd = eng.step(db, dt, recording, running, steam_ov, "loadscreen");
        if cmd == Some("start") {
            recording = true;
        } else if cmd == Some("stop") {
            recording = false;
        }
        let phase = eng.pop_phase();
        if cmd.is_some() || phase.is_some() {
            eng_events.push(json!({
                "t": round4(elapsed_t),
                "cmd": cmd,
                "phase": phase,
            }));
        }
    }
    let pcm_half: Vec<u8> = (0..100).flat_map(|_| 16384_i16.to_le_bytes()).collect();
    let mut rec_state = RecordState::new(0.0);
    rec_state.mark_started(100.0);
    let rec_snap = rec_state.snapshot(750.0, 10, 120, false);

    // 8. History classification + Home Stats streaks + /api/v1/stats parse
    let sample_matches: Vec<Value> = vec![
        json!({"match_id":"m1","role":"survivor","outcome":"escaped","played_at":"2026-12-28T10:00:00Z"}),
        json!({"match_id":"m2","role":"survivor","outcome":"escaped","played_at":"2026-12-28T10:20:00Z"}),
        json!({"match_id":"m3","role":"killer","kills":4,"played_at":"2026-12-28T10:40:00Z"}),
        json!({"match_id":"m4","role":"killer","kills":2,"played_at":"2026-12-28T11:00:00Z"}),
        json!({"match_id":"m5","role":"killer","kills":1,"played_at":"2026-12-28T11:20:00Z"}),
        json!({"match_id":"m6","role":"survivor","outcome":"sacrificed","played_at":"2026-12-28T11:40:00Z"}),
        json!({"match_id":"m7","role":"killer","kills":5,"is_2v8":true,"played_at":"2026-12-28T12:00:00Z"}),
        json!({"match_id":"m8","role":"killer","kills":4,"game_mode":"Calamari","played_at":"2026-12-28T12:20:00Z"}),
        json!({"match_id":"m9","role":"killer","kills":2,"is_2v8":true,"played_at":"2026-12-28T12:40:00Z"}),
        json!({"match_id":"m10","role":"survivor","outcome":"canceled","played_at":"2026-12-28T13:00:00Z"}),
    ];
    let mut classified_cells: Vec<HistoryCell> = Vec::new();
    let mut classified_out = Vec::new();
    for m in &sample_matches {
        let c = classify_match(m);
        classified_out.push(json!({
            "id": m["match_id"],
            "role": c.as_ref().map(|x| &x.role),
            "result": c.as_ref().map(|x| &x.result),
        }));
        if let Some(cell) = c {
            classified_cells.push(cell);
        }
    }
    let computed_stats =
        compute_stats_from_matches(&classified_cells, "all", Some((2026, 12, 28)), true, "ok");
    let api_stats_raw = json!({
        "streaks": {
            "overall": {"current": 4, "currentType": "win", "best": 12, "worst": 5},
            "survivor": {"current": 2, "currentType": "loss", "best": 9, "worst": 4},
            "killer": {"current": 6, "currentType": "win", "best": 15, "worst": 3},
        },
        "survivor": {"matches": 110, "wins": 64, "losses": 46, "escape_rate": 58.4},
        "killer": {"matches": 90, "wins": 71, "losses": 19, "win_rate": 79.2},
    });
    let parsed_api_stats = parse_stats_payload(&api_stats_raw, &computed_stats, "all");

    // 9. Canonical Map Catalog + 180° flip + Numpad + F5 Picker + 15 OCR tests
    let catalog = load_embedded_catalog();
    let orig_floor = &catalog.realms[0].maps[0].variants[0].floors[0];
    let flipped_floor = transform_floor(orig_floor, true);

    let ocr_cases = [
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
    ];
    let mut ocr_out = Vec::new();
    for text in ocr_cases {
        let m = match_ocr_banner(text, &catalog);
        ocr_out.push(json!({
            "input": text,
            "matched": m.map(|x| json!({
                "realm_id": catalog.realms[x.realm_idx].id,
                "map_slug": catalog.realms[x.realm_idx].maps[x.map_idx].slug,
                "variant_idx": x.variant_idx,
                "realm_only": x.realm_only,
            })),
        }));
    }

    // F5 picker scenario
    let mut picker_st = MapCalloutState::new(catalog.clone(), false);
    picker_st.toggle_picker(100.0);
    for ch in ["C", "O", "A", "L"] {
        picker_st.handle_picker_input(ch, 100.5);
    }
    let picker_before = picker_st.snapshot(101.0);
    let picker_matches: Vec<String> = picker_before
        .picker_items
        .iter()
        .map(|m| m.map_name.clone())
        .collect();
    picker_st.handle_picker_input("1", 101.5);
    let picker_after = picker_st.snapshot(102.0);

    // 10. OBS-WS v5 auth + Updater
    let obs_auth = compute_obs_v5_auth("supersecretpassword", "salt123", "challenge456");
    let sums = parse_sha256sums(&"a".repeat(64));
    let sums_pair =
        parse_sha256sums(&format!("{}  entity-tracker-hud-linux.tar.gz\n", "a".repeat(64)));

    let dump = json!({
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
                "key_bindings": clamped_cfg.key_bindings,
            },
            "roundtrip_equal": format_config_toml(&clamped_cfg) == format_config_toml(&roundtrip_cfg),
        },
        "colors": colors_out,
        "anchors": anchors_out,
        "layouts": {
            "kbm": {"w": round4(kbm_layout.window_width), "h": round4(kbm_layout.window_height), "keys": kbm_layout.keycaps.len(), "mouse_sides": kbm_layout.mouse_sides.len()},
            "xbox": {"w": round4(xbox_layout.window_width), "h": round4(xbox_layout.window_height), "face_buttons": xbox_layout.face_buttons.len()},
            "playstation": {"w": round4(ps_layout.window_width), "h": round4(ps_layout.window_height), "face_buttons": ps_layout.face_buttons.len()},
            "history": {"w": round4(hist_layout.window_width), "h": round4(hist_layout.window_height), "cells": hist_layout.cells.len()},
            "stats": {"w": round4(stats_layout.window_width), "h": round4(stats_layout.window_height), "cards": stats_layout.card_keys.len(), "has_role_strips": stats_layout.survivor_strip_rect.is_some() && stats_layout.killer_strip_rect.is_some()},
            "chase": {"w": round4(chase_layout.window_width), "h": round4(chase_layout.window_height), "chips": chase_layout.chips.len()},
            "record": {"w": round4(rec_layout.window_width), "h": round4(rec_layout.window_height)},
            "map_single": {"w": round4(map_single_layout.window_width), "h": round4(map_single_layout.window_height)},
            "map_dual": {"w": round4(map_dual_layout.window_width), "h": round4(map_dual_layout.window_height)},
            "map_clock": {"w": round4(map_clock_layout.window_width), "h": round4(map_clock_layout.window_height)},
            "map_picker": {"w": round4(map_picker_layout.window_width), "h": round4(map_picker_layout.window_height)},
        },
        "input_state": {
            "w_still_held": w_still_held,
            "w_released": w_released,
            "stick_in_deadzone": [round4(stick_in_deadzone.0), round4(stick_in_deadzone.1)],
            "stick_active": [round4(stick_active.0), round4(stick_active.1)],
            "dpad_left": gp_snap.gamepad_buttons.contains("DPAD_LEFT"),
            "rt": round4(gp_snap.rt),
        },
        "chase": {
            "running": chase_snap.running,
            "elapsed": round4(chase_snap.elapsed),
            "history_len": chase_snap.chases.len(),
            "first_formatted": format_duration(chase_snap.chases[0]),
            "avg_sec": round4(chase_snap.average()),
            "best_sec": round4(chase_snap.best()),
            "f_keys": F_KEYS,
        },
        "recorder": {
            "engine_events": eng_events,
            "rms_half_db": round4(rms_dbfs_s16le(&pcm_half)),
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
                "rate": computed_stats.survivor.rate_pct.map(round4),
            },
            "computed_killer": {
                "current": computed_stats.killer_streak.current,
                "best": computed_stats.killer_streak.best,
                "worst": computed_stats.killer_streak.worst,
                "rate": computed_stats.killer.rate_pct.map(round4),
            },
            "computed_session": {
                "wins": computed_stats.today_wins,
                "losses": computed_stats.today_losses,
                "draws": computed_stats.today_draws,
                "best_streak": computed_stats.today_best_run,
            },
            "parsed_api_overall_best": parsed_api_stats.overall.best,
            "parsed_api_killer_rate": parsed_api_stats.killer.rate_pct.map(round4),
        },
        "maps": {
            "realm_count": catalog.realms.len(),
            "map_count": catalog.maps.len(),
            "variant_count": catalog.maps.iter().map(|m| m.variants.len()).sum::<usize>(),
            "rotate_clock_12": rotate_clock_180(12),
            "rotate_clock_3": rotate_clock_180(3),
            "pin_text_dedup": format_callout_pin_text(3, "3 Shack"),
            "flipped_first_callout_xy": flipped_floor.callouts.first().map(|c| [round4(c.x), round4(c.y), c.clock as f64]),
            "ocr_cases": ocr_out,
            "picker_matches": picker_matches,
            "picker_selected_map": picker_after.map_def.as_ref().map(|m| m.name.clone()),
        },
        "obs_auth": obs_auth,
        "updater": {
            "parse_v0_10_0": parse_version("v0.10.0"),
            "is_newer_0_11_vs_0_10": is_newer_version("0.11.0", "0.10.0"),
            "is_newer_0_10_vs_0_10": is_newer_version("0.10.0", "0.10.0"),
            "allow_github": validate_release_url("https://github.com/diononline-un/entity-tracker-hud/releases/download/v0.10.0/a.tar.gz").is_ok(),
            "block_http": validate_release_url("http://github.com/diononline-un/entity-tracker-hud/releases/download/v0.10.0/a.tar.gz").is_ok(),
            "block_evil": validate_release_url("https://evil.example.com/a.tar.gz").is_ok(),
            "sums_invalid_empty": sums.is_empty(),
            "sums_valid_has_entry": sums_pair.contains_key("entity-tracker-hud-linux.tar.gz"),
        }
    });

    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent).map_err(|e| format!("Failed creating dir: {e}"))?;
        }
    }
    let body = serde_json::to_string_pretty(&dump).map_err(|e| e.to_string())?;
    fs::write(out_path, body).map_err(|e| format!("Failed writing {}: {e}", out_path.display()))?;
    Ok(())
}

pub fn run_render_previews(out_dir: &Path) -> Result<BTreeMap<String, (u32, u32)>, String> {
    fs::create_dir_all(out_dir)
        .map_err(|e| format!("Failed creating {}: {e}", out_dir.display()))?;
    let mut sizes = BTreeMap::new();
    let mut text = TextEngine::new();
    let cfg = Config {
        show_stats: true,
        show_history: true,
        show_chase: true,
        show_recording: true,
        show_map: true,
        history_header: true,
        stats_show_session: true,
        ..Default::default()
    };

    let save = |name: &str, pm: &Pixmap, sizes: &mut BTreeMap<String, (u32, u32)>| -> Result<(), String> {
        let bytes = pixmap_to_png_bytes(pm);
        let path = out_dir.join(format!("{name}.png"));
        fs::write(&path, bytes).map_err(|e| format!("Write {}: {e}", path.display()))?;
        sizes.insert(name.to_string(), (pm.width(), pm.height()));
        Ok(())
    };

    // 1. Input KBM (active keys + mouse compass)
    let mut state = OverlayState::default();
    state.press_key("W", "demo");
    state.press_key("SHIFT_L", "demo");
    state.press_key("SPACE", "demo");
    state.press_button("M1", "demo");
    state.add_motion(420.0, -180.0);
    state.update(0.05);
    let snap = state.snapshot();
    let kbm_lay = InputLayout::Kbm(build_layout(
        1.0,
        cfg.show_numbers,
        cfg.show_mouse,
        cfg.show_m4,
        cfg.show_m5,
        cfg.show_extra_keys,
    ));
    let mut anim = InputAnimator::new();
    anim.tick(0.25, &snap, &cfg, &kbm_lay);
    let mut pm = new_pixmap(kbm_lay.window_width(), kbm_lay.window_height());
    render_input_overlay(&mut pm, &mut text, &snap, &cfg, &kbm_lay, &anim);
    save("input_kbm", &pm, &mut sizes)?;

    // 1b. Slim v2.2 Input KBM (compass-only mouse, no LMB/RMB blocks by default)
    let mut slim_cfg = cfg.clone();
    slim_cfg.show_mouse_buttons = false;
    slim_cfg.show_scroll = false;
    let kbm_slim_lay = InputLayout::Kbm(build_kbm_layout(
        1.0,
        slim_cfg.show_numbers,
        slim_cfg.show_mouse,
        slim_cfg.show_mouse_buttons,
        false,
        false,
        slim_cfg.show_scroll,
        slim_cfg.show_extra_keys,
    ));
    let mut anim_slim = InputAnimator::new();
    anim_slim.tick(0.25, &snap, &slim_cfg, &kbm_slim_lay);
    let mut pm = new_pixmap(kbm_slim_lay.window_width(), kbm_slim_lay.window_height());
    render_input_overlay(&mut pm, &mut text, &snap, &slim_cfg, &kbm_slim_lay, &anim_slim);
    save("input_kbm_slim", &pm, &mut sizes)?;

    // 2. Input Xbox
    let mut xbox_cfg = cfg.clone();
    xbox_cfg.input_mode = "xbox".to_string();
    let mut gp_state = OverlayState::default();
    gp_state.press_gamepad_button("SOUTH", "pad");
    gp_state.press_gamepad_button("RB", "pad");
    gp_state.set_gamepad_axis("RT", 0.85);
    gp_state.set_gamepad_stick("L", 0.8, -0.45);
    gp_state.set_gamepad_stick("R", -0.5, 0.3);
    let gp_snap = gp_state.snapshot();
    let xbox_lay = InputLayout::Gamepad(build_gamepad_layout("xbox", 1.0));
    let mut gp_anim = InputAnimator::new();
    gp_anim.tick(0.25, &gp_snap, &xbox_cfg, &xbox_lay);
    let mut pm = new_pixmap(xbox_lay.window_width(), xbox_lay.window_height());
    render_input_overlay(&mut pm, &mut text, &gp_snap, &xbox_cfg, &xbox_lay, &gp_anim);
    save("input_xbox", &pm, &mut sizes)?;

    // 3. Input PlayStation
    let mut ps_cfg = cfg.clone();
    ps_cfg.input_mode = "playstation".to_string();
    let ps_lay = InputLayout::Gamepad(build_gamepad_layout("playstation", 1.0));
    let mut ps_anim = InputAnimator::new();
    ps_anim.tick(0.25, &gp_snap, &ps_cfg, &ps_lay);
    let mut pm = new_pixmap(ps_lay.window_width(), ps_lay.window_height());
    render_input_overlay(&mut pm, &mut text, &gp_snap, &ps_cfg, &ps_lay, &ps_anim);
    save("input_playstation", &pm, &mut sizes)?;

    // 4. Recent Form strip
    let cells = demo_cells(cfg.history_limit as usize, "all");
    let h_snap = HistorySnapshot {
        cells: cells.clone(),
        status: "Demo".to_string(),
        has_token: true,
    };
    let h_lay = build_history_layout(&cells, 1.0, cfg.history_header);
    let mut pm = new_pixmap(h_lay.window_width, h_lay.window_height);
    render_history_overlay(&mut pm, &mut text, &h_snap, &cfg, &h_lay);
    save("history", &pm, &mut sizes)?;

    // 5. Home Stats & Streaks Board
    let s_snap = demo_home_stats("all");
    let s_lay = build_stats_layout(
        cfg.stats_show_overall,
        cfg.stats_show_survivor,
        cfg.stats_show_killer,
        cfg.stats_show_session,
        cfg.stats_show_recent_roles,
        1.0,
    );
    let mut pm = new_pixmap(s_lay.window_width, s_lay.window_height);
    render_stats_overlay(&mut pm, &mut text, &s_snap, &cfg, &s_lay);
    save("stats", &pm, &mut sizes)?;

    // 6. Chase Stopwatch
    let mut chase = ChaseState::new();
    chase.seed_demo(100.0);
    let c_snap = chase.snapshot(102.0);
    let c_lay = build_chase_layout(c_snap.chases.len().min(cfg.chase_limit as usize), 1.0, cfg.chase_stats);
    let mut pm = new_pixmap(c_lay.window_width, c_lay.window_height);
    render_chase_overlay(&mut pm, &mut text, &c_snap, &cfg, &c_lay);
    save("chase", &pm, &mut sizes)?;

    // 7. Recorder Active
    let mut rec = RecordState::new(0.0);
    rec.seed_demo(100.0);
    let r_snap = rec.snapshot(101.0, cfg.record_warn_minutes, cfg.record_idle_remind_sec, true);
    let r_lay = build_record_layout(1.0, true);
    let mut pm = new_pixmap(r_lay.window_width, r_lay.window_height);
    render_record_overlay(&mut pm, &mut text, &r_snap, &cfg, &r_lay);
    save("record_active", &pm, &mut sizes)?;

    // 8. Callout Map — Single floor (Coal Tower), 180° Flipped, Dual floor (Midwich), F5 Picker
    let catalog = load_embedded_catalog();
    let mut map_st = MapCalloutState::new(catalog.clone(), true);
    map_st.select_by_slug("coal-tower", 0);
    let m_snap = map_st.snapshot(1.0);
    let m_lay = build_map_layout("active", 1, false, 1.0, 5, "box");
    let mut pm = new_pixmap(m_lay.window_width, m_lay.window_height);
    render_map_callout_overlay(&mut pm, &mut text, &m_snap, &cfg, &m_lay);
    save("map_single", &pm, &mut sizes)?;

    map_st.handle_numpad("KP5", 1.1);
    let mf_snap = map_st.snapshot(1.2);
    let mut pm = new_pixmap(m_lay.window_width, m_lay.window_height);
    render_map_callout_overlay(&mut pm, &mut text, &mf_snap, &cfg, &m_lay);
    save("map_flipped", &pm, &mut sizes)?;

    map_st.select_by_slug("midwich-elementary-school", 0);
    let d_snap = map_st.snapshot(1.3);
    let d_lay = build_map_layout("active", 2, false, 1.0, 5, "box");
    let mut pm = new_pixmap(d_lay.window_width, d_lay.window_height);
    render_map_callout_overlay(&mut pm, &mut text, &d_snap, &cfg, &d_lay);
    save("map_dual", &pm, &mut sizes)?;

    map_st.toggle_picker(2.0);
    map_st.handle_picker_input("C", 2.1);
    map_st.handle_picker_input("O", 2.2);
    let p_snap = map_st.snapshot(2.3);
    let p_lay = build_map_layout("active", 1, true, 1.0, p_snap.picker_items.len().max(1), "box");
    let mut pm = new_pixmap(p_lay.window_width, p_lay.window_height);
    render_map_callout_overlay(&mut pm, &mut text, &p_snap, &cfg, &p_lay);
    save("map_picker", &pm, &mut sizes)?;

    // 9. Standalone 16:9 Live-Verschieber Monitor Canvas
    let ch = canvas_height_for_monitor(2560, 1440, CANVAS_WIDTH);
    let mut canvas_pm = Pixmap::new(CANVAS_WIDTH, ch).expect("canvas pixmap");
    let mut dims = HashMap::new();
    dims.insert("input", (240, 120));
    dims.insert("history", (220, 56));
    dims.insert("stats", (346, 152));
    dims.insert("chase", (240, 62));
    dims.insert("record", (180, 48));
    dims.insert("map", (244, 276));
    {
        let mut c = Canvas::new(&mut canvas_pm, &mut text, 1.0, 0.0, 0.0);
        draw_monitor_canvas(
            &mut c,
            0.0,
            0.0,
            CANVAS_WIDTH as f32,
            ch as f32,
            &cfg,
            2560,
            1440,
            &dims,
            "input",
            Some("stats"),
            None,
        );
    }
    save("settings_canvas", &canvas_pm, &mut sizes)?;

    // 10. Settings UI (Layout tab & Recent Form tab)
    let mut ui = SettingsUi::new(&cfg, vec!["DP-1".into(), "HDMI-A-1".into()], true);
    ui.set_overlay_dims(dims);
    ui.has_saved_token = true;
    ui.active_tab = SettingsTab::Layout;
    let pm = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&catalog), Some(&map_st));
    save("settings_layout", &pm, &mut sizes)?;

    ui.active_tab = SettingsTab::History;
    let pm = render_settings_pixmap(&mut ui, &mut text, &cfg, Some(&catalog), Some(&map_st));
    save("settings_history", &pm, &mut sizes)?;

    // 11. Rust v2 extensions showcase previews (Moonwalk Coach, API map stats badge, Killer Matchups, Input & Chase tab)
    let mut mw_kbm = et_core::moonwalk::MoonwalkCoach::default();
    mw_kbm.seed_demo(false);
    let mw_lay = et_core::layout::build_moonwalk_layout(1.0);
    let mut pm = new_pixmap(mw_lay.window_width, mw_lay.window_height);
    et_render::moonwalk::render_moonwalk_overlay(&mut pm, &mut text, &mw_kbm.snapshot(100.0), &cfg, &mw_lay);
    save("moonwalk_kbm", &pm, &mut sizes)?;

    let mut mw_ctrl = et_core::moonwalk::MoonwalkCoach::default();
    mw_ctrl.seed_demo(true);
    let mut pm = new_pixmap(mw_lay.window_width, mw_lay.window_height);
    et_render::moonwalk::render_moonwalk_overlay(&mut pm, &mut text, &mw_ctrl.snapshot(100.0), &cfg, &mw_lay);
    save("moonwalk_controller", &pm, &mut sizes)?;

    let insights = et_core::history::demo_platform_insights();
    let stats_ext_lay = et_core::layout::build_stats_layout_ext(true, true, true, false, true, true, 1.0);
    let mut pm = new_pixmap(stats_ext_lay.window_width, stats_ext_lay.window_height);
    et_render::history::render_stats_overlay_with_matchups(
        &mut pm,
        &mut text,
        &demo_home_stats("all"),
        &insights.killer_matchups,
        &cfg,
        &stats_ext_lay,
    );
    save("stats_matchups", &pm, &mut sizes)?;

    let mut map_api_st = MapCalloutState::new(catalog.clone(), true);
    map_api_st.select_by_slug("coal-tower", 0);
    let mut pm = new_pixmap(m_lay.window_width, m_lay.window_height);
    et_render::map_callout::render_map_callout_overlay_with_stats(
        &mut pm,
        &mut text,
        &map_api_st.snapshot(1.0),
        &cfg,
        &m_lay,
        Some("67% ESC · 12G"),
    );
    save("map_single_api_stats", &pm, &mut sizes)?;

    let mut cfg_zen = cfg.clone();
    cfg_zen.map_display_mode = "zen".to_string();
    let zen_lay = build_map_layout("active", 1, false, 1.0, 5, "zen");
    let mut pm = new_pixmap(zen_lay.window_width, zen_lay.window_height);
    render_map_callout_overlay(&mut pm, &mut text, &map_api_st.snapshot(1.0), &cfg_zen, &zen_lay);
    save("map_zen", &pm, &mut sizes)?;

    ui.active_tab = SettingsTab::Maps;
    let pm = render_settings_pixmap(&mut ui, &mut text, &cfg_zen, Some(&catalog), Some(&map_st));
    save("settings_callouts", &pm, &mut sizes)?;

    ui.active_tab = SettingsTab::Input;
    let mut cfg_mw = cfg.clone();
    cfg_mw.show_moonwalk = true;
    let pm = render_settings_pixmap(&mut ui, &mut text, &cfg_mw, Some(&catalog), Some(&map_st));
    save("settings_input", &pm, &mut sizes)?;

    ui.active_tab = SettingsTab::Controls;
    let pm = render_settings_pixmap(&mut ui, &mut text, &cfg_mw, Some(&catalog), Some(&map_st));
    save("settings_controls", &pm, &mut sizes)?;

    Ok(sizes)
}
