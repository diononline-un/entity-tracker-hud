import io
import unittest
import urllib.error
from unittest import mock

from dbd_overlay.history import (
    HistoryCell,
    HistoryError,
    HistoryPoller,
    HistorySnapshot,
    classify_match,
    compute_stats_from_matches,
    demo_cells,
    fetch_stats,
    normalize_token,
    parse_matches,
    parse_stats_payload,
    validate_api_url,
)


class HistoryTests(unittest.TestCase):
    def test_normalize_token_strips_bearer_prefix(self):
        self.assertEqual(normalize_token("  Bearer et_abc123  "), "et_abc123")
        self.assertEqual(normalize_token("et_abc123"), "et_abc123")

    def test_validate_api_url_enforces_https_except_localhost(self):
        self.assertEqual(validate_api_url("https://api.entity-tracker.com/"), "https://api.entity-tracker.com")
        self.assertEqual(validate_api_url("http://localhost:8787/"), "http://localhost:8787")
        with self.assertRaises(HistoryError):
            validate_api_url("http://evil.example.com")

    def test_survivor_outcomes(self):
        win = classify_match({"match_id": "1", "role": "survivor", "outcome": "escaped", "escaped": True})
        loss = classify_match({"match_id": "2", "role": "survivor", "outcome": "sacrificed", "escaped": False})
        canceled = classify_match({"match_id": "3", "role": "survivor", "outcome": "canceled", "escaped": False})
        surrender_draw = classify_match(
            {"match_id": "4", "role": "survivor", "outcome": "surrender_draw", "escaped": True}
        )

        self.assertIsNotNone(win)
        self.assertEqual(win.result, "win")
        self.assertIsNotNone(loss)
        self.assertEqual(loss.result, "loss")
        self.assertIsNone(canceled)
        self.assertIsNone(surrender_draw)

    def test_killer_regular_and_2v8_outcomes(self):
        win_1v4 = classify_match({"match_id": "1", "role": "killer", "game_mode": "Online", "kills": 3})
        draw_1v4 = classify_match({"match_id": "2", "role": "killer", "game_mode": "Online", "kills": 2})
        loss_1v4 = classify_match({"match_id": "3", "role": "killer", "game_mode": "Online", "kills": 1})
        draw_2v8 = classify_match({"match_id": "4", "role": "killer", "game_mode": "Calamari", "kills": 4})
        win_2v8 = classify_match({"match_id": "5", "role": "killer", "game_mode": "Calamari", "kills": 5})
        loss_2v8 = classify_match({"match_id": "6", "role": "killer", "game_mode": "Calamari", "kills": 3})

        self.assertEqual(win_1v4.result, "win")
        self.assertEqual(draw_1v4.result, "draw")
        self.assertEqual(loss_1v4.result, "loss")
        self.assertEqual(draw_2v8.result, "draw")
        self.assertEqual(win_2v8.result, "win")
        self.assertEqual(loss_2v8.result, "loss")

    def test_parse_matches_skips_neutral_and_respects_limit(self):
        payload = {
            "matches": [
                {"match_id": "a", "role": "survivor", "outcome": "canceled", "escaped": False},
                {"match_id": "b", "role": "survivor", "outcome": "escaped", "escaped": True, "played_at": "1765980000000"},
                {"match_id": "c", "role": "killer", "game_mode": "Online", "kills": 2, "played_at": 1765890000000},
                {"match_id": "d", "role": "survivor", "outcome": "died", "escaped": False, "played_at": 1765880000000},
            ]
        }

        cells = parse_matches(payload, limit=2)
        self.assertEqual([c.match_id for c in cells], ["b", "c"])
        self.assertEqual([c.result for c in cells], ["win", "draw"])
        self.assertIsNotNone(cells[0].day)

    def test_snapshot_counts_and_demo(self):
        cells = tuple(demo_cells(13))
        snap = HistorySnapshot(cells=cells, has_token=True)
        self.assertEqual(snap.wins + snap.draws + snap.losses, 13)
        self.assertGreater(snap.draws, 0)

    def test_compute_stats_from_matches_tracks_current_high_low_today_and_role_strips(self):
        today = (2026, 12, 28)
        prev = (2026, 12, 27)
        # Newest first:
        cells = [
            HistoryCell("1", "survivor", "win", today),
            HistoryCell("2", "survivor", "win", today),
            HistoryCell("3", "killer", "win", today),
            HistoryCell("4", "killer", "draw", today),
            HistoryCell("5", "survivor", "loss", prev),
            HistoryCell("6", "survivor", "loss", prev),
            HistoryCell("7", "killer", "loss", prev),
            HistoryCell("8", "killer", "win", prev),
            HistoryCell("9", "killer", "win", prev),
        ]
        stats = compute_stats_from_matches(cells, today=today, has_token=True, status="Synced")

        # Overall: current 3W, highest win run 3, lowest (worst loss run) 3 (ids 5,6,7)
        self.assertEqual(stats.overall.current, 3)
        self.assertEqual(stats.overall.current_type, "win")
        self.assertEqual(stats.overall.best, 3)
        self.assertEqual(stats.overall.worst, 3)

        # Survivor: W, W, L, L -> current 2W, high 2, low 2, 50% escape rate
        self.assertEqual(stats.survivor_streak.current, 2)
        self.assertEqual(stats.survivor_streak.current_type, "win")
        self.assertEqual(stats.survivor_streak.best, 2)
        self.assertEqual(stats.survivor_streak.worst, 2)
        self.assertAlmostEqual(stats.survivor.rate_pct or 0.0, 50.0, places=1)
        self.assertEqual(len(stats.recent_survivor), 4)

        # Killer: W, D, L, W, W -> current 1W, high 2 (ids 8,9), low 1 (id 7), 60% win rate
        self.assertEqual(stats.killer_streak.current, 1)
        self.assertEqual(stats.killer_streak.current_type, "win")
        self.assertEqual(stats.killer_streak.best, 2)
        self.assertEqual(stats.killer_streak.worst, 1)
        self.assertAlmostEqual(stats.killer.rate_pct or 0.0, 60.0, places=1)
        self.assertEqual(len(stats.recent_killer), 5)

        # Today session: 3W 1D 0L, best run 3
        self.assertEqual((stats.today_wins, stats.today_draws, stats.today_losses), (3, 1, 0))
        self.assertEqual(stats.today_best_run, 3)

    def test_parse_stats_payload_merges_api_stats_with_match_fallback(self):
        fallback = compute_stats_from_matches(demo_cells(20), today=(2026, 12, 28), has_token=True)
        payload = {
            "streaks": {
                "overall": {"current": 7, "currentType": "win", "best": 14},
                "survivor": {"current": 3, "currentType": "loss", "best": 9, "worst": 5},
                "killer": {"current": 5, "currentType": "win", "best": 12},
            },
            "survivor": {"matches": 200, "wins": 112, "escape_rate": 0.56},
            "killer": {"matches": 150, "wins": 108, "win_rate": 72.0},
        }
        merged = parse_stats_payload(payload, fallback, period="all")
        self.assertTrue(merged.has_stats_scope)
        self.assertEqual(merged.overall.current, 7)
        self.assertEqual(merged.overall.best, 14)
        self.assertEqual(merged.overall.worst, fallback.overall.worst)
        self.assertEqual(merged.survivor_streak.current, 3)
        self.assertEqual(merged.survivor_streak.current_type, "loss")
        self.assertEqual(merged.survivor_streak.worst, 5)
        self.assertAlmostEqual(merged.survivor.rate_pct or 0.0, 56.0, places=1)
        self.assertAlmostEqual(merged.killer.rate_pct or 0.0, 72.0, places=1)
        self.assertEqual(merged.recent_survivor, fallback.recent_survivor)
        self.assertEqual(merged.recent_killer, fallback.recent_killer)

    def test_fetch_stats_returns_fallback_tuple_on_403(self):
        err = urllib.error.HTTPError(
            "https://api.entity-tracker.com/api/v1/stats?period=all",
            403,
            "Forbidden",
            {},
            io.BytesIO(b'{"error":"scope_required"}'),
        )
        try:
            with mock.patch("urllib.request.urlopen", side_effect=err):
                data, has_scope = fetch_stats("et_testtoken123", period="all")
            self.assertIsNone(data)
            self.assertFalse(has_scope)
        finally:
            err.close()

    def test_history_poller_demo_role_filter_and_stats_snapshot(self):
        poller = HistoryPoller(token="", limit=10, demo=True, role_filter="survivor", want_stats=True)
        poller.start()
        snap = poller.snapshot()
        self.assertTrue(snap.cells)
        self.assertTrue(all(c.role == "survivor" for c in snap.cells))

        poller.configure(role_filter="killer")
        snap_k = poller.snapshot()
        self.assertTrue(snap_k.cells)
        self.assertTrue(all(c.role == "killer" for c in snap_k.cells))

        stats = poller.stats_snapshot()
        self.assertTrue(stats.has_token)
        self.assertTrue(stats.recent_survivor)
        self.assertTrue(stats.recent_killer)
        self.assertGreater(stats.overall.best, 0)


if __name__ == "__main__":
    unittest.main()
