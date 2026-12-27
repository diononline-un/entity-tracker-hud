from __future__ import annotations

import tempfile
import unittest
from pathlib import Path

import cairo

from dbd_overlay.config import Config, load_config, normalize_key_bindings, save_config
from dbd_overlay.layout import build_layout, build_map_layout
from dbd_overlay.map_callout import MapCalloutState, load_map_catalog
from dbd_overlay.platform_windows import decode_win_raw_key
from dbd_overlay.render import MapCalloutRenderer, OverlayRenderer
from dbd_overlay.state import OverlayState


class CustomKeybindsAndMapsTests(unittest.TestCase):
    def test_key_bindings_roundtrip_and_extra_keys(self):
        with tempfile.TemporaryDirectory() as tmp:
            cfg_path = Path(tmp) / "config.toml"
            cfg = Config(
                show_scroll=False,
                map_alpha=0.18,
                map_display_mode="clock",
                key_bindings={"CTRL": "C", "E": "M4", "Q": "Q", "SPACE": "TAB"},
            )
            save_config(cfg_path, cfg)
            loaded = load_config(cfg_path)
            self.assertFalse(loaded.show_scroll)
            self.assertAlmostEqual(loaded.map_alpha, 0.18, places=2)
            self.assertEqual(loaded.map_display_mode, "clock")
            self.assertEqual(loaded.key_bindings, {"CTRL": "C", "E": "M4", "SPACE": "TAB"})
            self.assertEqual(loaded.bound_key("CTRL"), "C")
            self.assertEqual(loaded.bound_key("E"), "M4")
            self.assertEqual(loaded.bound_key("Q"), "Q")
            self.assertEqual(loaded.custom_extra_key_names(), frozenset({"C", "TAB"}))

    def test_normalize_prunes_invalid_slots_and_targets(self):
        clean = normalize_key_bindings({"INVALID": "C", "CTRL": "NOPE", "ALT": "v", "R": "R"})
        self.assertEqual(clean, {"ALT": "V"})

    def test_windows_decode_respects_extra_keys_without_breaking_defaults(self):
        # Default behavior keeps C as picker_key and TAB as None
        self.assertEqual(decode_win_raw_key(ord("C"), 0x2E, 0), ("picker_key", "C"))
        self.assertIsNone(decode_win_raw_key(0x09, 0x0F, 0))
        # With extra_keys enabled, C and TAB decode as press/release keys
        extra = frozenset({"C", "TAB"})
        self.assertEqual(decode_win_raw_key(ord("C"), 0x2E, 0, extra_keys=extra), ("key", "C", True))
        self.assertEqual(decode_win_raw_key(ord("C"), 0x2E, 1, extra_keys=extra), ("key", "C", False))
        self.assertEqual(decode_win_raw_key(0x09, 0x0F, 0, extra_keys=extra), ("key", "TAB", True))

    def test_overlay_renderer_animates_custom_binds_and_mouse_scroll(self):
        cfg = Config(key_bindings={"CTRL": "C", "E": "M4"}, show_scroll=True, show_m4=True, show_m5=True)
        layout = build_layout(1.0, show_numbers=True, show_mouse=True, show_m4=True, show_m5=True, show_extra_keys=True)
        state = OverlayState()
        renderer = OverlayRenderer(state, cfg, layout, 1.0)

        state.press_key("C")
        state.press_button("M4")
        state.press_button("M1")
        state.add_scroll(1)
        renderer.tick(0.1)

        self.assertGreater(renderer._anim["CTRL"], 0.5)
        self.assertGreater(renderer._anim["E"], 0.5)
        self.assertGreater(renderer._anim["M4"], 0.5)
        self.assertGreater(renderer._anim["M1"], 0.5)

        w, h = int(round(layout.window_width)), int(round(layout.window_height))
        surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
        cr = cairo.Context(surface)
        renderer.draw(None, cr, w, h)
        self.assertTrue(any(surface.get_data()))

    def test_map_modes_and_zero_alpha_render_cleanly(self):
        catalog = load_map_catalog()
        ms = MapCalloutState(catalog)
        ms.seed_demo()
        snap = ms.snapshot()
        for mode in ("box", "clock", "minimal"):
            cfg = Config(map_alpha=0.0, map_display_mode=mode)
            lay = build_map_layout(
                mode=snap.mode,
                floor_count=len(snap.variant.floors) if snap.variant else 1,
                picker_open=False,
                scale=1.0,
                display_mode=mode,
            )
            renderer = MapCalloutRenderer(snap, cfg, lay, 1.0)
            w, h = int(round(lay.window_width)), int(round(lay.window_height))
            surface = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
            cr = cairo.Context(surface)
            renderer.draw(None, cr, w, h)
            self.assertTrue(any(surface.get_data()))


if __name__ == "__main__":
    unittest.main()
