import base64
import hashlib
import json
import socket
import struct
import tempfile
import threading
import unittest
from pathlib import Path

import cairo

from dbd_overlay import render as render_mod
from dbd_overlay.chase import ChaseState
from dbd_overlay.config import Config
from dbd_overlay.history import HomeStatsSnapshot, HistorySnapshot, demo_cells, demo_home_stats
from dbd_overlay.layout import (
    build_chase_layout,
    build_history_layout,
    build_layout,
    build_map_layout,
    build_record_layout,
    build_stats_layout,
)
from dbd_overlay.map_callout import (
    MapCalloutState,
    load_map_catalog,
    match_ocr_banner,
    prepare_raw_banner_png_for_ocr,
    preprocess_banner_png_for_ocr,
)
from dbd_overlay.obs_recorder import (
    ObsRecorder,
    ObsWsError,
    compute_obs_v5_auth,
    encode_ws_client_text,
    is_allowed_video_path,
    obs_ws_request,
    recv_ws_frame,
)
from dbd_overlay.platform_windows import (
    RI_KEY_BREAK,
    RI_KEY_E0,
    RI_MOUSE_BUTTON_4_DOWN,
    RI_MOUSE_LEFT_BUTTON_DOWN,
    RI_MOUSE_WHEEL,
    _build_ps_winrt_ocr_script,
    _run_ps_winrt_ocr_batch,
    decode_win_raw_key,
    decode_win_raw_mouse,
    peak_to_dbfs,
)
from dbd_overlay.recorder import RecordState
from dbd_overlay.render import (
    ChaseRenderer,
    HistoryRenderer,
    MapCalloutRenderer,
    OverlayRenderer,
    RecordRenderer,
    StatsRenderer,
)
from dbd_overlay.state import OverlayState


def _render_nonzero_bytes(renderer, width: float, height: float) -> int:
    w = max(4, int(round(width)))
    h = max(4, int(round(height)))
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
    cr = cairo.Context(surface)
    renderer.draw(None, cr, w, h)
    surface.flush()
    return sum(1 for b in bytes(surface.get_data()) if b != 0)


def _ws_server_text_frame(obj: dict) -> bytes:
    payload = json.dumps(obj).encode("utf-8")
    length = len(payload)
    if length < 126:
        return bytes([0x81, length]) + payload
    return bytes([0x81, 126]) + struct.pack("!H", length) + payload


class HeadlessCairoRenderTests(unittest.TestCase):
    def test_map_callout_renderer_draws_idle_single_dual_flipped_and_picker(self):
        cfg = Config(show_map=True)
        cat = load_map_catalog()
        st = MapCalloutState(cat)

        # 1. Idle pill
        snap_idle = st.snapshot(now=1.0)
        lay_idle = build_map_layout(snap_idle.mode, 1, False, 1.0)
        self.assertGreater(
            _render_nonzero_bytes(
                MapCalloutRenderer(snap_idle, cfg, lay_idle, 1.0),
                lay_idle.window_width,
                lay_idle.window_height,
            ),
            200,
        )

        # 2. Single-floor Coal Tower I + 180° flip + open F5 picker
        st.select_by_slug("coal-tower", 0)
        snap_single = st.snapshot(now=2.0)
        lay_single = build_map_layout("active", 1, False, 1.0)
        self.assertGreater(
            _render_nonzero_bytes(
                MapCalloutRenderer(snap_single, cfg, lay_single, 1.0),
                lay_single.window_width,
                lay_single.window_height,
            ),
            2000,
        )

        st.handle_numpad("KP5", now=2.2)
        st.toggle_picker(now=2.3)
        st.handle_picker_input("C", now=2.4)
        snap_picker = st.snapshot(now=2.5)
        lay_picker = build_map_layout("active", 1, True, 1.0, picker_rows=len(snap_picker.picker_items))
        self.assertGreater(
            _render_nonzero_bytes(
                MapCalloutRenderer(snap_picker, cfg, lay_picker, 1.0),
                lay_picker.window_width,
                lay_picker.window_height,
            ),
            3000,
        )

        # 3. Dual-floor Midwich LOWER | UPPER
        st.toggle_picker(now=2.6)
        st.select_by_slug("midwich-elementary-school", 0)
        snap_dual = st.snapshot(now=3.0)
        self.assertEqual(len(snap_dual.floors), 2)
        lay_dual = build_map_layout("active", 2, False, 1.0)
        self.assertGreater(
            _render_nonzero_bytes(
                MapCalloutRenderer(snap_dual, cfg, lay_dual, 1.0),
                lay_dual.window_width,
                lay_dual.window_height,
            ),
            4000,
        )

        # 4. Hidden in match paints 100% transparent surface
        st.handle_numpad("KP0", now=4.0)
        snap_hidden = st.snapshot(now=4.0)
        lay_hidden = build_map_layout("hidden", 1, False, 1.0)
        self.assertEqual(
            _render_nonzero_bytes(
                MapCalloutRenderer(snap_hidden, cfg, lay_hidden, 1.0),
                lay_hidden.window_width,
                lay_hidden.window_height,
            ),
            0,
        )

    def test_on_accent_fg_enforces_dark_on_signal_ink_for_brand_blood(self):
        # DESIGN.md §2: white on --blood (#ff334b) is 3.37:1 and forbidden; --on-signal (#0b0b0d) is 5.46:1.
        fg_blood = render_mod._on_accent_fg((1.0, 0.200, 0.294))
        self.assertLess(fg_blood[0], 0.1)
        # Dark --blood-deep (#8b0a1a) gets bright #f7f7f9 ink.
        fg_deep = render_mod._on_accent_fg((0.545, 0.039, 0.102))
        self.assertGreater(fg_deep[0], 0.9)

    def test_pure_cairo_text_fallback_renders_all_five_overlays_for_windows(self):
        cfg = Config(history_header=True, show_map=True, show_stats=True, stats_show_session=True)
        prev = render_mod.FORCE_CAIRO_TEXT_FALLBACK
        render_mod.FORCE_CAIRO_TEXT_FALLBACK = True
        try:
            in_state = OverlayState()
            in_state.press_key("W")
            in_lay = build_layout(1.0)
            in_rend = OverlayRenderer(in_state, cfg, in_lay, 1.0)
            in_rend.tick(0.1)
            self.assertGreater(_render_nonzero_bytes(in_rend, in_lay.window_width, in_lay.window_height), 500)

            cells = tuple(demo_cells(8))
            h_snap = HistorySnapshot(cells=cells, status="Demo", has_token=True)
            h_lay = build_history_layout(cells, 1.0, show_header=True)
            self.assertGreater(
                _render_nonzero_bytes(HistoryRenderer(h_snap, cfg, h_lay, 1.0), h_lay.window_width, h_lay.window_height),
                500,
            )

            s_snap = demo_home_stats()
            s_lay = build_stats_layout(show_session=True, scale=1.0)
            self.assertGreater(
                _render_nonzero_bytes(StatsRenderer(s_snap, cfg, s_lay, 1.0), s_lay.window_width, s_lay.window_height),
                1200,
            )
            # Also verify no-token placeholder state renders cleanly
            s_empty = HomeStatsSnapshot(has_token=False, status="API token required")
            self.assertGreater(
                _render_nonzero_bytes(StatsRenderer(s_empty, cfg, s_lay, 1.0), s_lay.window_width, s_lay.window_height),
                500,
            )

            cs = ChaseState()
            cs.seed_demo(now=10.0)
            c_snap = cs.snapshot(now=12.0)
            c_lay = build_chase_layout(3, 1.0, True)
            self.assertGreater(
                _render_nonzero_bytes(ChaseRenderer(c_snap, cfg, c_lay, 1.0), c_lay.window_width, c_lay.window_height),
                500,
            )

            rs = RecordState(now=0.0)
            rs.seed_demo(now=20.0)
            r_snap = rs.snapshot(now=21.0)
            r_lay = build_record_layout(1.0, True)
            self.assertGreater(
                _render_nonzero_bytes(RecordRenderer(r_snap, cfg, r_lay, 1.0), r_lay.window_width, r_lay.window_height),
                300,
            )

            ms = MapCalloutState(load_map_catalog())
            ms.seed_demo()
            m_snap = ms.snapshot(now=1.0)
            m_lay = build_map_layout("active", 1, False, 1.0)
            self.assertGreater(
                _render_nonzero_bytes(MapCalloutRenderer(m_snap, cfg, m_lay, 1.0), m_lay.window_width, m_lay.window_height),
                1500,
            )
        finally:
            render_mod.FORCE_CAIRO_TEXT_FALLBACK = prev


class WindowsPlatformAndObsTests(unittest.TestCase):
    def test_win_raw_input_decodes_numpad_regardless_of_numlock(self):
        # Even when NumLock is OFF (VKey becomes VK_HOME 0x24), physical scancode 0x47 is KP7!
        self.assertEqual(decode_win_raw_key(0x24, 0x47, 0), ("numpad", "KP7"))
        self.assertIsNone(decode_win_raw_key(0x24, 0x47, RI_KEY_BREAK))
        # Extended scancode 0x1C + RI_KEY_E0 is KPENTER; non-extended 0x1C is regular ENTER!
        self.assertEqual(decode_win_raw_key(0x0D, 0x1C, RI_KEY_E0), ("numpad", "KPENTER"))
        self.assertEqual(decode_win_raw_key(0x0D, 0x1C, 0), ("picker_key", "ENTER"))
        # Standard gameplay, F-keys, and picker keys
        self.assertEqual(decode_win_raw_key(ord("W"), 0x11, 0), ("key", "W", True))
        self.assertEqual(decode_win_raw_key(0x74, 0x3F, 0), ("hotkey", "F5", True))
        self.assertEqual(decode_win_raw_key(ord("M"), 0x32, 0), ("picker_key", "M"))

        mouse_events = decode_win_raw_mouse(
            RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_BUTTON_4_DOWN | RI_MOUSE_WHEEL,
            (-120) & 0xFFFF,
            12,
            -5,
        )
        self.assertIn(("button", "M1", True), mouse_events)
        self.assertIn(("button", "M4", True), mouse_events)
        self.assertIn(("scroll", -1), mouse_events)
        self.assertIn(("motion", 12, -5), mouse_events)

        self.assertEqual(peak_to_dbfs(0.0), -96.0)
        self.assertAlmostEqual(peak_to_dbfs(0.5), -6.02, places=1)

    def test_obs_websocket_v5_auth_and_start_stop_over_loopback(self):
        salt = "dbdSalt123"
        challenge = "dbdChallenge456"
        password = "entity-secret"
        expected_auth = compute_obs_v5_auth(password, salt, challenge)

        received_requests: list[str] = []
        srv = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        srv.bind(("127.0.0.1", 0))
        srv.listen(4)
        port = srv.getsockname()[1]
        stop_srv = threading.Event()

        with tempfile.TemporaryDirectory() as tmp:
            short_clip_file = Path(tmp) / "short_match.mkv"
            short_clip_file.write_bytes(b"short-obs-clip")

            def _server_loop():
                srv.settimeout(0.4)
                while not stop_srv.is_set():
                    try:
                        conn, _ = srv.accept()
                    except TimeoutError:
                        continue
                    except OSError:
                        break
                    with conn:
                        req = conn.recv(4096).decode("latin1")
                        key_line = [ln for ln in req.splitlines() if ln.lower().startswith("sec-websocket-key:")][0]
                        ws_key = key_line.split(":", 1)[1].strip()
                        accept = base64.b64encode(
                            hashlib.sha1((ws_key + "258EAFA5-E914-47DA-95CA-C5AB0DC85B11").encode("ascii")).digest()
                        ).decode("ascii")
                        conn.sendall(
                            (
                                "HTTP/1.1 101 Switching Protocols\r\n"
                                "Upgrade: websocket\r\n"
                                "Connection: Upgrade\r\n"
                                f"Sec-WebSocket-Accept: {accept}\r\n\r\n"
                            ).encode("ascii")
                        )
                        conn.sendall(
                            _ws_server_text_frame(
                                {
                                    "op": 0,
                                    "d": {
                                        "obsWebSocketVersion": "5.4.2",
                                        "rpcVersion": 1,
                                        "authentication": {"challenge": challenge, "salt": salt},
                                    },
                                }
                            )
                        )
                        _op, raw_ident = recv_ws_frame(conn)
                        ident = json.loads(raw_ident.decode("utf-8"))
                        if ident["d"].get("authentication") != expected_auth:
                            conn.close()
                            continue
                        conn.sendall(_ws_server_text_frame({"op": 2, "d": {"negotiatedRpcVersion": 1}}))
                        _op, raw_req = recv_ws_frame(conn)
                        obs_req = json.loads(raw_req.decode("utf-8"))["d"]
                        rtype = obs_req["requestType"]
                        received_requests.append(rtype)
                        if rtype == "GetRecordStatus":
                            resp_data = {"outputActive": False}
                        elif rtype == "StopRecord":
                            resp_data = {"outputPath": str(short_clip_file)}
                        else:
                            resp_data = {}
                        conn.sendall(
                            _ws_server_text_frame(
                                {
                                    "op": 7,
                                    "d": {
                                        "requestType": rtype,
                                        "requestId": obs_req["requestId"],
                                        "requestStatus": {"result": True, "code": 100},
                                        "responseData": resp_data,
                                    },
                                }
                            )
                        )

            t = threading.Thread(target=_server_loop, daemon=True)
            t.start()
            try:
                frame = encode_ws_client_text("hello", mask_key=b"\x01\x02\x03\x04")
                self.assertEqual(frame[0], 0x81)

                rec = ObsRecorder(url=f"ws://127.0.0.1:{port}", password=password, base_dir=short_clip_file.parent)
                ok, err = rec.start(min_seconds=180)
                self.assertTrue(ok, err)
                self.assertTrue(rec.is_running())
                discarded = rec.stop(wait=True, min_seconds=180)
                self.assertTrue(discarded)
                self.assertFalse(rec.is_running())
                self.assertFalse(short_clip_file.exists())
                self.assertEqual(received_requests, ["GetRecordStatus", "StartRecord", "StopRecord"])
            finally:
                stop_srv.set()
                srv.close()
                t.join(timeout=1.0)

    def test_crisp_cairo_options_shared_canvas_desktop_entry_and_wix_harvester(self):
        import xml.etree.ElementTree as ET
        from unittest import mock
        from dbd_overlay import settings_canvas
        from dbd_overlay.platform_linux import install_desktop_entry
        import sys

        # 1. Cairo grayscale AA prevents ClearType halos on ARGB32 layered windows
        opts = render_mod._crisp_cairo_font_options()
        self.assertEqual(opts.get_antialias(), cairo.ANTIALIAS_GRAY)
        with mock.patch.object(render_mod.sys, "platform", "win32"):
            self.assertEqual(render_mod._resolve_cairo_font_family("Sans"), "Segoe UI")
            self.assertEqual(render_mod._resolve_cairo_font_family("Inter"), "Inter")

        # 2. Shared Cairo settings canvas renders valid PNGs (with show_input True & False)
        self.assertTrue(settings_canvas.render_brand_sigil_png(28).startswith(b"\x89PNG"))
        self.assertTrue(settings_canvas.render_overlays_mark_png(28).startswith(b"\x89PNG"))
        for show_in in (True, False):
            cfg = Config(show_input=show_in, show_map=True)
            surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, 420, 236)
            cr = cairo.Context(surf)
            settings_canvas.draw_monitor_canvas(
                cr,
                420,
                236,
                config=cfg,
                mon_w=2560,
                mon_h=1440,
                dims={
                    "input": (360, 210),
                    "history": (300, 92),
                    "stats": (346, 108),
                    "chase": (280, 96),
                    "record": (220, 56),
                    "map": (300, 360),
                },
                selected_item="map",
            )
            self.assertGreater(sum(1 for b in bytes(surf.get_data()) if b != 0), 500)

        # 3. Linux desktop entry installer writes valid .desktop, wrappers & icons into isolated HOME
        with tempfile.TemporaryDirectory() as tmp:
            ok, desktop_path = install_desktop_entry(home=Path(tmp))
            self.assertTrue(ok)
            self.assertTrue(desktop_path.is_file())
            txt = desktop_path.read_text(encoding="utf-8")
            self.assertIn("Name=Entity Tracker HUD", txt)
            self.assertIn("NoDisplay=false", txt)
            self.assertTrue((Path(tmp) / ".local" / "bin" / "entity-tracker-hud").is_file())
            self.assertTrue((Path(tmp) / ".local" / "bin" / "dbd-input-overlay").is_file())

        # 4. WiX per-user harvester produces valid HKCU KeyPath XML with MainExe
        root = Path(__file__).resolve().parent.parent
        wix_script = root / "packaging" / "windows" / "generate_wix_files.py"
        if wix_script.is_file():
            import importlib.util

            spec = importlib.util.spec_from_file_location("generate_wix_files", wix_script)
            assert spec is not None and spec.loader is not None
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            with tempfile.TemporaryDirectory() as tmp:
                src = Path(tmp) / "bundle"
                (src / "_internal" / "dbd_overlay" / "data").mkdir(parents=True)
                (src / "EntityTrackerHUD.exe").write_bytes(b"MZ")
                (src / "_internal" / "dbd_overlay" / "data" / "maps_callouts.json").write_text("{}", encoding="utf-8")
                out_wxs = Path(tmp) / "HarvestedFiles.wxs"
                count = mod.generate_harvest_wxs(src, out_wxs)
                self.assertEqual(count, 2)
                xml_root = ET.parse(out_wxs).getroot()
                xml_str = out_wxs.read_text(encoding="utf-8")
                self.assertIn('Id="MainExe"', xml_str)
                self.assertIn('Root="HKCU"', xml_str)
                self.assertIn('KeyPath="yes"', xml_str)
                self.assertTrue(xml_root.tag.endswith("Wix"))

        # 5. Smoke-test WinSettingsWindow instantiation, ETDropdown popup, and Stats/hotkey controls
        try:
            import tkinter as tk
            from dbd_overlay.win_settings import ETDropdown, WinSettingsWindow

            tk_root = tk.Tk()
            tk_root.withdraw()
        except Exception:
            tk_root = None
        if tk_root is not None:
            try:
                cfg = Config(show_input=True, show_map=True)
                changed: list[str] = []
                cat = load_map_catalog()
                ms = MapCalloutState(cat)
                ms.seed_demo()
                win = WinSettingsWindow(
                    tk_root,
                    cfg,
                    monitor_size=lambda: (1920, 1080),
                    monitor_names=["DISPLAY1"],
                    overlay_dimensions=lambda: {
                        "input": (340, 200),
                        "history": (280, 90),
                        "stats": (346, 108),
                        "chase": (260, 90),
                        "record": (210, 54),
                        "map": (300, 350),
                    },
                    on_change=changed.append,
                    on_quit=lambda: None,
                    on_save_token=lambda _t: (True, "ok"),
                    on_clear_token=lambda: (True, "ok"),
                    on_reset_chases=lambda: None,
                    keyring_available=True,
                    initial_history_status="Ready",
                    has_saved_token=False,
                    map_catalog=cat,
                    map_state=ms,
                    on_map_action=lambda _a: None,
                )
                for tab_id in ("layout", "recording", "input_chase", "history", "maps"):
                    win.select_tab(tab_id)
                # Opening an ETDropdown must not raise AttributeError (_options vs _items regression)
                win.monitor_dropdown._open_popup()
                ETDropdown.close_active_popup()

                win._on_switch_changed("show_input", False)
                win._on_switch_changed("show_stats", True)
                win._on_history_role_changed(1)
                win._on_stats_period_changed(2)
                win._on_hotkey_changed("settings_hotkey", 6)  # F7
                win.sync_toggles_from_config()
                self.assertFalse(cfg.show_input)
                self.assertTrue(cfg.show_stats)
                self.assertEqual(cfg.history_role, "survivor")
                self.assertEqual(cfg.stats_period, "week")
                self.assertEqual(cfg.settings_hotkey, "F7")
                self.assertIn("show_input", changed)
                win._on_input_mode_changed(1)
                self.assertEqual(cfg.input_mode, "xbox")
                win._on_input_mode_changed(2)
                self.assertEqual(cfg.input_mode, "playstation")
                win._reset()
                self.assertEqual(cfg.input_mode, "kbm")
                self.assertEqual(cfg.settings_hotkey, "F8")
                self.assertEqual(cfg.history_role, "all")
                self.assertFalse(cfg.show_stats)
                win.destroy()
            finally:
                tk_root.destroy()

    def test_windows_ocr_rgb_passes_and_ps_winrt_contract(self):
        import io
        import sys

        # Build a crisp dark banner PNG with bright white DbD-like text via Cairo
        surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, 480, 140)
        cr = cairo.Context(surf)
        cr.set_source_rgb(0.04, 0.04, 0.06)
        cr.paint()
        cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_BOLD)
        cr.set_source_rgb(0.95, 0.95, 0.97)
        cr.set_font_size(24.0)
        cr.move_to(24.0, 56.0)
        cr.show_text("MACMILLAN ESTATE")
        cr.set_font_size(34.0)
        cr.move_to(24.0, 108.0)
        cr.show_text("COAL TOWER")
        buf = io.BytesIO()
        surf.write_to_png(buf)
        src_png = buf.getvalue()

        p1, p2 = preprocess_banner_png_for_ocr(src_png, exclude_rects=((0, 0, 12, 12),))
        raw = prepare_raw_banner_png_for_ocr(src_png, exclude_rects=((0, 0, 12, 12),))
        for blob in (p1, p2, raw):
            self.assertTrue(blob.startswith(b"\x89PNG"))

        # Verify PowerShell 5.1 WinRT script uses valid Windows.Foundation contracts + Bgra8 conversion
        ps = _build_ps_winrt_ocr_script([r"C:\Temp\banner_0.png", r"C:\Temp\banner_1.png"])
        self.assertIn("[Windows.Graphics.Imaging.SoftwareBitmap, Windows.Foundation, ContentType = WindowsRuntime]", ps)
        self.assertIn("[Windows.Media.Ocr.OcrEngine, Windows.Foundation, ContentType = WindowsRuntime]", ps)
        self.assertIn("[Windows.Graphics.Imaging.BitmapPixelFormat]::Bgra8", ps)
        self.assertIn("Invoke-WinRt", ps)
        self.assertNotIn("Windows.Graphics, ContentType", ps)

        # On real Windows CI runners, execute the PowerShell 5.1 WinRT OCR script end-to-end
        if sys.platform == "win32":
            texts = _run_ps_winrt_ocr_batch([raw, p1])
            self.assertIsNotNone(texts, "PowerShell 5.1 WinRT OCR returned None on Windows")
            assert texts is not None
            self.assertEqual(len(texts), 2)
            # If the Windows runner has an OCR language pack installed, assert accurate Coal Tower match
            combined = "\n".join(t for t in texts if t)
            if combined.strip():
                cat = load_map_catalog()
                match = match_ocr_banner(combined, cat)
                self.assertIsNotNone(match, f"Expected Coal Tower match from WinRT OCR text: {combined!r}")
                assert match is not None
                self.assertEqual(cat.realms[match.realm_idx].maps[match.map_idx].slug, "coal-tower")

    def test_gamepad_pure_cairo_renders_xinput_winmm_and_linux_input_access(self):
        from dbd_overlay.layout import build_gamepad_layout
        from dbd_overlay.platform_linux import (
            INPUT_UDEV_RULE_CONTENT,
            check_input_access,
            run_linux_doctor,
        )
        from dbd_overlay.platform_windows import decode_winmm_joy_state, decode_xinput_state

        # 1. Pure-Cairo fallback renders both Xbox and PlayStation layouts (idle & active + partial analog trigger)
        prev = render_mod.FORCE_CAIRO_TEXT_FALLBACK
        render_mod.FORCE_CAIRO_TEXT_FALLBACK = True
        try:
            for style in ("xbox", "playstation"):
                cfg = Config(input_mode=style, panel_alpha=0.8)
                st = OverlayState()
                st.set_gamepad_stick("L", 0.65, -0.5)
                st.set_gamepad_stick("R", -0.35, 0.8)
                st.set_gamepad_axis("LT", 0.72)
                st.set_gamepad_axis("RT", 0.35)
                st.press_gamepad_button("SOUTH", source=1)
                st.press_gamepad_button("DPAD_LEFT", source=1)
                st.press_gamepad_button("L3", source=1)
                lay = build_gamepad_layout(style=style, scale=1.0)
                rend = OverlayRenderer(st, cfg, lay, 1.0)
                rend.tick(1.0)
                self.assertAlmostEqual(rend._rt_anim, 0.35, places=2)
                self.assertGreater(
                    _render_nonzero_bytes(rend, lay.window_width, lay.window_height),
                    1200,
                )
        finally:
            render_mod.FORCE_CAIRO_TEXT_FALLBACK = prev

        # 2. XInput decoder maps buttons, triggers, and negates thumbstick Y (+Y up -> -Y HUD)
        btns, axes = decode_xinput_state(
            0x1000 | 0x0200 | 0x0001 | 0x0040,  # SOUTH + RB + DPAD_UP + L3
            128,
            255,
            16384,
            32767,  # full UP in XInput -> -1.0 in HUD
            -32767,
            -16384,
        )
        self.assertEqual(btns, frozenset({"SOUTH", "RB", "DPAD_UP", "L3"}))
        self.assertAlmostEqual(axes["LT"], 128 / 255.0, places=3)
        self.assertAlmostEqual(axes["RT"], 1.0, places=3)
        self.assertAlmostEqual(axes["LX"], 0.5, places=2)
        self.assertAlmostEqual(axes["LY"], -1.0, places=2)
        self.assertAlmostEqual(axes["RX"], -1.0, places=2)
        self.assertAlmostEqual(axes["RY"], 0.5, places=2)

        # 3. DirectInput winmm Sony DualSense/DS4 fallback decoder
        ps_btns, ps_axes = decode_winmm_joy_state(
            0x0002 | 0x0008 | 0x0010,  # SOUTH (Cross) + NORTH (Triangle) + LB (L1)
            27000,  # POV Left
            65535,
            0,
            32768,
            32768,
            32768,
            65535,
            is_sony=True,
        )
        self.assertEqual(ps_btns, frozenset({"SOUTH", "NORTH", "LB", "DPAD_LEFT"}))
        self.assertAlmostEqual(ps_axes["LX"], 1.0, places=2)
        self.assertAlmostEqual(ps_axes["LY"], -1.0, places=2)
        self.assertAlmostEqual(ps_axes["LT"], 0.5, places=2)
        self.assertAlmostEqual(ps_axes["RT"], 1.0, places=2)

        # 4. Linux passive udev rule covers keyboard, mouse, key, and joystick with TAG+="uaccess"
        for required in (
            'ENV{ID_INPUT_KEYBOARD}=="1"',
            'ENV{ID_INPUT_MOUSE}=="1"',
            'ENV{ID_INPUT_KEY}=="1"',
            'ENV{ID_INPUT_JOYSTICK}=="1"',
            'TAG+="uaccess"',
        ):
            self.assertIn(required, INPUT_UDEV_RULE_CONTENT)

        with tempfile.TemporaryDirectory() as tmp:
            fake_dev = Path(tmp)
            ev0 = fake_dev / "event0"
            ev0.write_text("", encoding="utf-8")
            ev0.chmod(0o444)
            ok_info = check_input_access(dev_input_dir=fake_dev)
            self.assertTrue(ok_info["has_access"])
            self.assertEqual(ok_info["readable_nodes"], 1)

        doctor = run_linux_doctor()
        self.assertGreaterEqual(len(doctor), 6)
        self.assertTrue(all(isinstance(lbl, str) and isinstance(ok, bool) for lbl, ok, _ in doctor))

    def test_obs_ws_request_rejects_non_ws_schemes_without_connecting(self):
        from unittest import mock

        with mock.patch("dbd_overlay.obs_recorder.socket.create_connection") as mock_conn:
            for bad_url in ("wss://127.0.0.1:4455", "WSS://127.0.0.1:4455", "http://127.0.0.1:4455"):
                with self.assertRaises(ObsWsError):
                    obs_ws_request("GetVersion", url=bad_url)
            mock_conn.assert_not_called()

        with mock.patch(
            "dbd_overlay.obs_recorder.socket.create_connection",
            side_effect=OSError("unreachable"),
        ) as mock_conn:
            with self.assertRaises(ObsWsError) as ctx:
                obs_ws_request("GetVersion", url="   ")
            self.assertIn("127.0.0.1:4455", str(ctx.exception))
            mock_conn.assert_called_once_with(("127.0.0.1", 4455), timeout=2.5)

    def test_obs_recorder_refuses_to_unlink_non_video_or_symlink(self):
        from unittest import mock

        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            video = base / "clip.mkv"
            notes = base / "notes.txt"
            video.write_bytes(b"vid")
            notes.write_bytes(b"keep")
            link = base / "link.mp4"
            link.symlink_to(video)

            self.assertTrue(is_allowed_video_path(video))
            self.assertFalse(is_allowed_video_path(notes))
            self.assertFalse(is_allowed_video_path(link))

            rec = ObsRecorder(url="ws://127.0.0.1:4455", base_dir=base)
            with mock.patch(
                "dbd_overlay.obs_recorder.obs_ws_request",
                return_value={"outputPath": str(notes)},
            ):
                rec.stop(wait=True, discard=True)
            self.assertTrue(notes.exists())

            with mock.patch(
                "dbd_overlay.obs_recorder.obs_ws_request",
                return_value={"outputPath": str(link)},
            ):
                rec.stop(wait=True, discard=True)
            self.assertTrue(link.is_symlink())
            self.assertTrue(video.exists())

            with mock.patch(
                "dbd_overlay.obs_recorder.obs_ws_request",
                return_value={"outputPath": str(video)},
            ):
                rec.stop(wait=True, discard=True)
            self.assertFalse(video.exists())

            # Files outside base_dir or behind a symlinked parent dir must never be unlinked.
            with tempfile.TemporaryDirectory() as other_tmp:
                outside = Path(other_tmp) / "personal.mp4"
                outside.write_bytes(b"keep")
                self.assertFalse(is_allowed_video_path(outside, base_dir=base))
                parent_link = base / "linked_dir"
                parent_link.symlink_to(other_tmp)
                self.assertFalse(is_allowed_video_path(parent_link / "personal.mp4", base_dir=base))
                with mock.patch(
                    "dbd_overlay.obs_recorder.obs_ws_request",
                    return_value={"outputPath": str(outside)},
                ):
                    rec.stop(wait=True, discard=True)
                self.assertTrue(outside.exists())

    def test_obs_ws_request_rejects_non_loopback_hosts(self):
        with self.assertRaises(ObsWsError):
            obs_ws_request("GetVersion", url="ws://example.com:4455")

    def test_desktop_entry_stop_action_targets_exact_python_module(self):
        from dbd_overlay.platform_linux import install_desktop_entry

        with tempfile.TemporaryDirectory() as tmp:
            ok, desktop_path = install_desktop_entry(home=Path(tmp))
            self.assertTrue(ok)
            txt = desktop_path.read_text(encoding="utf-8")
            self.assertIn('Exec=pkill -f "python[0-9.]* -m dbd_overlay"', txt)
            self.assertNotIn("Exec=pkill -f dbd_overlay", txt)


if __name__ == "__main__":
    unittest.main()
