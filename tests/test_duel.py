import tempfile
import unittest
from pathlib import Path

import cairo

from dbd_overlay.config import Config, load_config, save_config
from dbd_overlay.duel import (
    DuelState,
    HealthStateDetector,
    format_duel_ms,
    hash_proof_file,
)
from dbd_overlay.layout import build_layout, build_map_layout
from dbd_overlay.map_callout import MapCalloutState, load_map_catalog
from dbd_overlay.render import MapCalloutRenderer, OverlayRenderer
from dbd_overlay.state import OverlayState


def _surface_alpha_sum(renderer, width: float, height: float) -> int:
    w = max(4, int(round(width)))
    h = max(4, int(round(height)))
    surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
    cr = cairo.Context(surface)
    renderer.draw(None, cr, w, h)
    surface.flush()
    data = bytes(surface.get_data())
    # Alpha byte is every 4th byte in ARGB32 (little-endian BGRA)
    return sum(data[3::4])


class DuelAndHudUpgradeTests(unittest.TestCase):
    def test_extra_dbd_keys_state_and_layout(self):
        st = OverlayState()
        for raw, logical in (
            ("Q", "Q"),
            ("R", "R"),
            ("CTRL_L", "CTRL"),
            ("ALT_L", "ALT"),
            ("SHIFT_L", "SHIFT"),
            ("SPACE", "SPACE"),
        ):
            st.press_key(raw, "kb")
            self.assertTrue(st.is_active(logical))
            st.release_key(raw, "kb")
            self.assertFalse(st.is_active(logical))

        full = build_layout(scale=1.0, show_extra_keys=True)
        compact = build_layout(scale=1.0, show_extra_keys=False)
        for k in ("Q", "W", "E", "R", "A", "S", "D", "F", "SHIFT", "CTRL", "ALT", "SPACE"):
            self.assertIn(k, full.keycaps)
        self.assertIn("CTRL", compact.keycaps)
        self.assertNotIn("Q", compact.keycaps)
        self.assertNotIn("ALT", compact.keycaps)

        # Render full layout including active CTRL + ALT
        st.press_key("CTRL_L", "kb")
        st.press_key("ALT_L", "kb")
        st.press_key("Q", "kb")
        rend = OverlayRenderer(st, Config(), full, 1.0)
        rend.tick(0.2)
        self.assertGreater(_surface_alpha_sum(rend, full.window_width, full.window_height), 1000)

    def test_map_transparency_and_frameless_modes(self):
        cat = load_map_catalog()
        ms = MapCalloutState(cat)
        ms.select_by_slug("coal-tower", 0)
        snap = ms.snapshot(now=1.0)

        # Lower map_alpha genuinely lowers rendered opacity (no 0.72 floor!)
        cfg_opaque = Config(show_map=True, map_display_mode="box", map_alpha=0.95)
        cfg_clear = Config(show_map=True, map_display_mode="box", map_alpha=0.10)
        lay_box = build_map_layout("active", 1, False, 1.0, display_mode="box")
        alpha_opaque = _surface_alpha_sum(
            MapCalloutRenderer(snap, cfg_opaque, lay_box, 1.0),
            lay_box.window_width,
            lay_box.window_height,
        )
        alpha_clear = _surface_alpha_sum(
            MapCalloutRenderer(snap, cfg_clear, lay_box, 1.0),
            lay_box.window_width,
            lay_box.window_height,
        )
        self.assertLess(alpha_clear, alpha_opaque * 0.5)

        # Frameless clock & minimal modes are smaller and more transparent than box mode
        lay_clock = build_map_layout("active", 1, False, 1.0, display_mode="clock")
        lay_min = build_map_layout("active", 1, False, 1.0, display_mode="minimal")
        self.assertLess(lay_clock.card_height, lay_box.card_height)
        self.assertLess(lay_min.card_height, lay_clock.card_height)
        self.assertIsNone(lay_min.header_rect)

        for mode, lay in (("clock", lay_clock), ("minimal", lay_min)):
            cfg = Config(show_map=True, map_display_mode=mode, map_alpha=0.45)
            total = _surface_alpha_sum(
                MapCalloutRenderer(snap, cfg, lay, 1.0), lay.window_width, lay.window_height
            )
            self.assertGreater(total, 500)

    def test_config_roundtrip_new_fields(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "config.toml"
            orig = Config(
                show_extra_keys=False,
                map_alpha=0.35,
                map_display_mode="clock",
                map_mode_cycle_key="F9",
                duel_enabled=True,
                duel_sync_code="DUEL-7K9P",
                duel_role="killer",
                duel_auto_detect=False,
            )
            save_config(path, orig)
            loaded = load_config(path)
            self.assertFalse(loaded.show_extra_keys)
            self.assertAlmostEqual(loaded.map_alpha, 0.35, places=2)
            self.assertEqual(loaded.map_display_mode, "clock")
            self.assertEqual(loaded.map_mode_cycle_key, "F9")
            self.assertTrue(loaded.duel_enabled)
            self.assertEqual(loaded.duel_sync_code, "DUEL-7K9P")
            self.assertEqual(loaded.duel_role, "killer")
            self.assertFalse(loaded.duel_auto_detect)

    def test_duel_hotkey_and_passive_health_auto_detection(self):
        duel = DuelState(role="survivor", sync_code="DUEL-ABCD", auto_detect=True)
        duel.killer_name = "The Blight"
        duel.map_slug = "coal-tower"

        # 1. Hotkey start -> stop with recording offsets
        ev1 = duel.handle_hotkey("F7", True, now=10.0, recording_elapsed_s=45.0)
        self.assertEqual(ev1, ("start", None))
        duel.handle_hotkey("F7", False, now=10.1)
        self.assertEqual(duel.snapshot(now=25.5).elapsed_ms, 15500)

        ev2 = duel.handle_hotkey("F7", True, now=72.4, recording_elapsed_s=107.4)
        self.assertIsNotNone(ev2)
        assert ev2 is not None
        self.assertEqual(ev2[0], "downed")
        rec = ev2[1]
        assert rec is not None
        self.assertEqual(rec.chase_ms, 62400)
        self.assertEqual(rec.start_trigger, "hotkey")
        self.assertEqual(rec.end_trigger, "hotkey")
        self.assertAlmostEqual(rec.clip_offset_start_s or 0.0, 45.0)
        self.assertAlmostEqual(rec.clip_offset_end_s or 0.0, 107.4)
        self.assertEqual(format_duel_ms(rec.chase_ms), "01:02.4")

        # 2. Shift+F7 swaps sides cleanly
        duel.handle_hotkey("F7", False, now=72.5)
        duel.handle_modifier("SHIFT_L", True)
        swap = duel.handle_hotkey("F7", True, now=73.0)
        self.assertEqual(swap, ("swap_role", None))
        self.assertEqual(duel.role, "killer")
        duel.handle_hotkey("F7", False, now=73.1)
        duel.handle_modifier("SHIFT_L", False)

        # 3. Passive HealthStateDetector debounce: healthy -> injured (start) -> dying (downed)
        duel.arm()
        self.assertIsNone(duel.observe_health_state("injured", now=100.0))
        started = duel.observe_health_state("injured", now=100.22, recording_elapsed_s=12.0)
        self.assertEqual(started, ("start", None))

        # Transient single-frame dying flash (< 180ms) must NOT falsely stop chase
        self.assertIsNone(duel.observe_health_state("dying", now=115.0))
        self.assertIsNone(duel.observe_health_state("injured", now=115.05))
        self.assertEqual(duel.snapshot(now=115.1).phase, "chasing")

        # Sustained dying state stops chase accurately
        self.assertIsNone(duel.observe_health_state("dying", now=140.0))
        ended = duel.observe_health_state("dying", now=140.22, recording_elapsed_s=52.22)
        self.assertIsNotNone(ended)
        assert ended is not None and ended[1] is not None
        self.assertEqual(ended[0], "downed")
        self.assertEqual(ended[1].start_trigger, "auto_hit")
        self.assertEqual(ended[1].end_trigger, "auto_down")
        self.assertEqual(ended[1].chase_ms, 40000)

        # RGB classifier sanity (calibrated against real 1920x1080 Patch 10.3.0 footage)
        self.assertEqual(HealthStateDetector.classify_rgb((0.45, 0.44, 0.42), red_ratio=0.00), "healthy")
        self.assertEqual(HealthStateDetector.classify_rgb((0.35, 0.35, 0.35), red_ratio=0.15), "injured")
        self.assertEqual(
            HealthStateDetector.classify_rgb(
                (0.28, 0.28, 0.28), red_ratio=0.006, dying_bar_ratio=0.088, crawl_white_ratio=0.014
            ),
            "dying",
        )

    def test_calibrated_crop_classifier_and_red_locker_rejection(self):
        from dbd_overlay.duel import bright_white_ratio, vivid_crimson_ratio

        # 1. Healthy over a dark red locker background (R=115, G=35, B=32) must stay healthy
        locker_ring = bytes([115, 35, 32] * 200)
        neutral_bar = bytes([60, 58, 55] * 200)
        self.assertEqual(vivid_crimson_ratio(locker_ring), 0.0)
        self.assertEqual(HealthStateDetector.classify_crops(locker_ring, neutral_bar), "healthy")

        # 2. Injured: ~15% vivid crimson portrait ring (#dc1e1e) with neutral bleed bar
        injured_ring = bytes([220, 30, 30] * 30 + [80, 75, 72] * 170)
        self.assertGreater(vivid_crimson_ratio(injured_ring), 0.10)
        self.assertEqual(HealthStateDetector.classify_crops(injured_ring, neutral_bar), "injured")

        # 3. Downed / Dying: white crawling icon in portrait (~1.5% crisp white) + crimson bleed bar (~9%)
        dying_ring = bytes([245, 245, 245] * 4 + [40, 38, 38] * 196)
        bleed_bar = bytes([210, 25, 25] * 18 + [35, 35, 35] * 182)
        self.assertGreater(bright_white_ratio(dying_ring), 0.01)
        self.assertEqual(HealthStateDetector.classify_crops(dying_ring, bleed_bar), "dying")

        # 4. Pitch-black loading screen returns unknown (never triggers false transition)
        black = bytes([2, 2, 2] * 200)
        self.assertEqual(HealthStateDetector.classify_crops(black, black), "unknown")

    def test_hash_proof_file(self):
        with tempfile.TemporaryDirectory() as tmp:
            clip = Path(tmp) / "clip.mp4"
            clip.write_bytes(b"entity-tracker-1v1-proof")
            digest = hash_proof_file(clip)
            self.assertEqual(len(digest), 64)

    def test_duel_overlay_renderer_draws_all_phases(self):
        import cairo
        from dbd_overlay.duel import DuelRoundRecord, DuelSnapshot
        from dbd_overlay.layout import build_duel_layout
        from dbd_overlay.render import DuelOverlayRenderer

        cfg = Config(duel_enabled=True, duel_sync_code="DUEL-77AA")
        lay = build_duel_layout(1.0)
        w, h = int(round(lay.window_width)), int(round(lay.window_height))
        prev_round = DuelRoundRecord(
            round_index=1,
            role="survivor",
            chase_ms=42_500,
            start_trigger="auto_hit",
            end_trigger="auto_down",
            killer_name="The Blight",
            map_slug="coal-tower",
            started_at_epoch=100.0,
            ended_at_epoch=142.5,
            synced=True,
        )
        for snap in (
            DuelSnapshot(phase="idle", role="survivor", sync_code="DUEL-77AA"),
            DuelSnapshot(phase="armed", role="survivor", sync_code="DUEL-77AA"),
            DuelSnapshot(phase="chasing", role="survivor", sync_code="DUEL-77AA", elapsed_ms=46_800, rounds=(prev_round,)),
            DuelSnapshot(phase="downed", role="killer", sync_code="DUEL-77AA", last_chase_ms=42_500, rounds=(prev_round,)),
        ):
            renderer = DuelOverlayRenderer(snap, cfg, lay, 1.0)
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
            cr = cairo.Context(surface)
            renderer.draw(None, cr, w, h)
            self.assertTrue(any(surface.get_data()))


if __name__ == "__main__":
    unittest.main()
