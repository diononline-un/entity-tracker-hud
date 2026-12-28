from __future__ import annotations

import json
import os
import re
import threading
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable, Sequence
from dataclasses import dataclass
from datetime import datetime

PALETTES = ("website", "mono", "cvd")
HISTORY_ROLES = ("all", "survivor", "killer")
STATS_PERIODS = ("all", "today", "week", "last-week", "month")
RECENT_ROLE_STRIP_LIMIT = 12
DEFAULT_API_URL = "https://api.entity-tracker.com"
POLL_SECONDS = 45.0

NEUTRAL_OUTCOMES = {"canceled", "surrender_draw"}
SURVIVOR_LOSS_OUTCOMES = {"died", "bledout", "sacrificed", "dc", "ragequit", "surrender_loss"}
HEADER_SAFE_RE = re.compile(r"^[A-Za-z0-9._:-]+$")

_SECRET = None
_SCHEMA = None
_LEGACY_SCHEMA = None
_PY_KEYRING = None
try:
    import gi

    gi.require_version("Secret", "1")
    from gi.repository import Secret as _Secret

    _SECRET = _Secret
    _SCHEMA = _Secret.Schema.new(
        "io.github.entitytracker.EntityTrackerHud",
        _Secret.SchemaFlags.NONE,
        {"service": _Secret.SchemaAttributeType.STRING},
    )
    _LEGACY_SCHEMA = _Secret.Schema.new(
        "io.github.diononline.DbdInputOverlay",
        _Secret.SchemaFlags.NONE,
        {"service": _Secret.SchemaAttributeType.STRING},
    )
except (ImportError, ValueError):
    try:
        import keyring as _keyring  # type: ignore[import-not-found]

        _PY_KEYRING = _keyring
    except ImportError:
        pass


class HistoryError(Exception):
    def __init__(self, message: str, retry_after: float = 0.0) -> None:
        super().__init__(message)
        self.retry_after = retry_after


@dataclass(frozen=True)
class HistoryCell:
    match_id: str
    role: str
    result: str
    day: tuple[int, int, int] | None = None


@dataclass(frozen=True)
class HistorySnapshot:
    cells: tuple[HistoryCell, ...] = ()
    status: str = ""
    has_token: bool = False

    @property
    def wins(self) -> int:
        return sum(1 for cell in self.cells if cell.result == "win")

    @property
    def draws(self) -> int:
        return sum(1 for cell in self.cells if cell.result == "draw")

    @property
    def losses(self) -> int:
        return sum(1 for cell in self.cells if cell.result == "loss")


@dataclass(frozen=True)
class StreakInfo:
    current: int = 0
    current_type: str = ""  # "win", "loss", or ""
    best: int = 0           # Highest win streak
    worst: int = 0          # Lowest / worst loss streak


@dataclass(frozen=True)
class RoleSummary:
    matches: int = 0
    wins: int = 0
    draws: int = 0
    losses: int = 0
    rate_pct: float | None = None


@dataclass(frozen=True)
class HomeStatsSnapshot:
    overall: StreakInfo = StreakInfo()
    survivor_streak: StreakInfo = StreakInfo()
    killer_streak: StreakInfo = StreakInfo()
    survivor: RoleSummary = RoleSummary()
    killer: RoleSummary = RoleSummary()
    today_wins: int = 0
    today_draws: int = 0
    today_losses: int = 0
    today_best_run: int = 0
    recent_survivor: tuple[HistoryCell, ...] = ()
    recent_killer: tuple[HistoryCell, ...] = ()
    period: str = "all"
    has_stats_scope: bool = False
    status: str = ""
    has_token: bool = False


def normalize_token(raw: str) -> str:
    value = raw.strip()
    if value.lower().startswith("bearer "):
        value = value[7:].strip()
    return value


_KEYRING_SERVICE = "io.github.entitytracker.EntityTrackerHud"
_LEGACY_KEYRING_SERVICE = "io.github.diononline.DbdInputOverlay"


def has_keyring() -> bool:
    return (_SECRET is not None and _SCHEMA is not None) or (_PY_KEYRING is not None)


def load_api_token() -> str:
    if _SECRET is not None and _SCHEMA is not None:
        for schema in (_SCHEMA, _LEGACY_SCHEMA):
            if schema is None:
                continue
            try:
                stored = _SECRET.password_lookup_sync(schema, {"service": "entity-tracker"}, None)
                if stored:
                    return normalize_token(stored)
            except Exception:
                pass
    elif _PY_KEYRING is not None:
        for svc in (_KEYRING_SERVICE, _LEGACY_KEYRING_SERVICE):
            try:
                stored = _PY_KEYRING.get_password(svc, "entity-tracker")
                if stored:
                    return normalize_token(stored)
            except Exception:
                pass
    return normalize_token(os.environ.get("ENTITY_TRACKER_TOKEN", ""))


def store_api_token(raw: str) -> bool:
    token = normalize_token(raw)
    if not token:
        return clear_api_token()
    if _SECRET is not None and _SCHEMA is not None:
        try:
            return bool(
                _SECRET.password_store_sync(
                    _SCHEMA,
                    {"service": "entity-tracker"},
                    _SECRET.COLLECTION_DEFAULT,
                    "Entity Tracker HUD – API Token",
                    token,
                    None,
                )
            )
        except Exception:
            return False
    if _PY_KEYRING is not None:
        try:
            _PY_KEYRING.set_password(_KEYRING_SERVICE, "entity-tracker", token)
            return True
        except Exception:
            return False
    return False


def clear_api_token() -> bool:
    if _SECRET is not None and _SCHEMA is not None:
        ok = False
        for schema in (_SCHEMA, _LEGACY_SCHEMA):
            if schema is None:
                continue
            try:
                _SECRET.password_clear_sync(schema, {"service": "entity-tracker"}, None)
                ok = True
            except Exception:
                pass
        return ok
    if _PY_KEYRING is not None:
        for svc in (_KEYRING_SERVICE, _LEGACY_KEYRING_SERVICE):
            try:
                _PY_KEYRING.delete_password(svc, "entity-tracker")
            except Exception:
                pass
        return True
    return False


def validate_api_url(url: str) -> str:
    base = (url.strip() or DEFAULT_API_URL).rstrip("/")
    parsed = urllib.parse.urlparse(base)
    host = (parsed.hostname or "").lower()
    if parsed.scheme == "https" and host:
        return base
    if parsed.scheme == "http" and host in ("localhost", "127.0.0.1", "::1"):
        return base
    raise HistoryError("API URL must use HTTPS (or localhost).")


def _local_day(played_at: object) -> tuple[int, int, int] | None:
    if played_at is None or isinstance(played_at, bool):
        return None
    try:
        ts = float(str(played_at))
        if ts <= 0:
            return None
        if ts > 1e11:
            ts /= 1000.0
        dt = datetime.fromtimestamp(ts)
        return (dt.year, dt.month, dt.day)
    except (ValueError, OSError, OverflowError):
        pass
    if isinstance(played_at, str):
        try:
            dt = datetime.fromisoformat(played_at.replace("Z", "+00:00")).astimezone()
            return (dt.year, dt.month, dt.day)
        except ValueError:
            return None
    return None


def classify_match(row: dict) -> HistoryCell | None:
    outcome = row.get("outcome")
    if outcome in NEUTRAL_OUTCOMES:
        return None

    role = row.get("role") or row.get("self_role")
    if role == "survivor":
        escaped = row.get("escaped") if "escaped" in row else row.get("self_escaped")
        if escaped is True or outcome == "escaped":
            result = "win"
        elif escaped is False or outcome in SURVIVOR_LOSS_OUTCOMES:
            result = "loss"
        else:
            return None
    elif role == "killer":
        kills_raw = row.get("kills") if "kills" in row else row.get("self_kills")
        if kills_raw is None or isinstance(kills_raw, bool):
            return None
        try:
            kills = int(kills_raw)
        except (TypeError, ValueError):
            return None
        if kills < 0:
            return None
        is_2v8 = bool(row.get("is_2v8")) or row.get("game_mode") == "Calamari"
        half = 4 if is_2v8 else 2
        result = "win" if kills > half else "draw" if kills == half else "loss"
    else:
        return None

    return HistoryCell(
        match_id=str(row.get("match_id") or ""),
        role=role,
        result=result,
        day=_local_day(row.get("played_at")),
    )


def parse_matches(payload: dict, limit: int) -> list[HistoryCell]:
    raw_matches = payload.get("matches")
    if not isinstance(raw_matches, list):
        return []
    cells: list[HistoryCell] = []
    target = max(1, int(limit))
    for item in raw_matches:
        if not isinstance(item, dict):
            continue
        cell = classify_match(item)
        if cell is not None:
            cells.append(cell)
            if len(cells) >= target:
                break
    return cells


def _compute_streak(cells_newest_first: Sequence[HistoryCell]) -> StreakInfo:
    if not cells_newest_first:
        return StreakInfo()

    first_res = cells_newest_first[0].result
    current = 0
    current_type = ""
    if first_res in ("win", "loss"):
        current_type = first_res
        for cell in cells_newest_first:
            if cell.result == first_res:
                current += 1
            else:
                break

    best_win = 0
    worst_loss = 0
    run_win = 0
    run_loss = 0
    for cell in reversed(cells_newest_first):
        if cell.result == "win":
            run_win += 1
            run_loss = 0
            if run_win > best_win:
                best_win = run_win
        elif cell.result == "loss":
            run_loss += 1
            run_win = 0
            if run_loss > worst_loss:
                worst_loss = run_loss
        else:
            run_win = 0
            run_loss = 0

    return StreakInfo(
        current=current,
        current_type=current_type,
        best=best_win,
        worst=worst_loss,
    )


def _summarize_role(cells: Sequence[HistoryCell]) -> RoleSummary:
    total = len(cells)
    wins = sum(1 for c in cells if c.result == "win")
    draws = sum(1 for c in cells if c.result == "draw")
    losses = sum(1 for c in cells if c.result == "loss")
    rate = (100.0 * wins / total) if total > 0 else None
    return RoleSummary(matches=total, wins=wins, draws=draws, losses=losses, rate_pct=rate)


def compute_stats_from_matches(
    cells: Sequence[HistoryCell],
    *,
    period: str = "all",
    today: tuple[int, int, int] | None = None,
    has_token: bool = False,
    status: str = "",
) -> HomeStatsSnapshot:
    """Compute Entity Tracker Home stats (current/highest/lowest streaks + role form) from matches."""
    surv_cells = [c for c in cells if c.role == "survivor"]
    kill_cells = [c for c in cells if c.role == "killer"]

    if today is None:
        now_dt = datetime.now()
        today = (now_dt.year, now_dt.month, now_dt.day)

    today_cells = [c for c in cells if c.day == today]
    today_wins = sum(1 for c in today_cells if c.result == "win")
    today_draws = sum(1 for c in today_cells if c.result == "draw")
    today_losses = sum(1 for c in today_cells if c.result == "loss")
    today_best = _compute_streak(today_cells).best

    return HomeStatsSnapshot(
        overall=_compute_streak(cells),
        survivor_streak=_compute_streak(surv_cells),
        killer_streak=_compute_streak(kill_cells),
        survivor=_summarize_role(surv_cells),
        killer=_summarize_role(kill_cells),
        today_wins=today_wins,
        today_draws=today_draws,
        today_losses=today_losses,
        today_best_run=today_best,
        recent_survivor=tuple(surv_cells[:RECENT_ROLE_STRIP_LIMIT]),
        recent_killer=tuple(kill_cells[:RECENT_ROLE_STRIP_LIMIT]),
        period=period if period in STATS_PERIODS else "all",
        has_stats_scope=False,
        status=status,
        has_token=has_token,
    )


def _safe_int(val: object, default: int = 0) -> int:
    if val is None or isinstance(val, bool):
        return default
    try:
        return max(0, int(val))
    except (TypeError, ValueError):
        return default


def _safe_rate_pct(raw: object) -> float | None:
    if raw is None or isinstance(raw, bool):
        return None
    try:
        num = float(raw)
    except (TypeError, ValueError):
        return None
    if num < 0.0:
        return None
    if num <= 1.0:
        return max(0.0, min(100.0, num * 100.0))
    return max(0.0, min(100.0, num))


def _merge_streak_dict(raw: object, fallback: StreakInfo) -> StreakInfo:
    if not isinstance(raw, dict):
        return fallback
    cur = _safe_int(raw.get("current"), fallback.current)
    ctype = str(
        raw.get("currentType")
        or raw.get("current_type")
        or raw.get("type")
        or fallback.current_type
        or ""
    ).strip().lower()
    if ctype not in ("win", "loss"):
        ctype = fallback.current_type if cur > 0 else ""

    best_raw = raw.get("best")
    if best_raw is None:
        best_raw = raw.get("bestWin") if "bestWin" in raw else raw.get("best_win")
    if best_raw is None:
        best_raw = raw.get("highest")
    best = _safe_int(best_raw, fallback.best)
    if best < fallback.best and best_raw is None:
        best = fallback.best

    worst_raw = raw.get("worst")
    if worst_raw is None:
        worst_raw = raw.get("worstLoss") if "worstLoss" in raw else raw.get("worst_loss")
    if worst_raw is None:
        worst_raw = raw.get("lowest")
    worst = _safe_int(worst_raw, fallback.worst) if worst_raw is not None else fallback.worst

    return StreakInfo(current=cur, current_type=ctype, best=best, worst=worst)


def _merge_role_dict(raw: object, fallback: RoleSummary) -> RoleSummary:
    if not isinstance(raw, dict):
        return fallback
    matches = _safe_int(
        raw.get("matches") if "matches" in raw else raw.get("trials", raw.get("total")),
        fallback.matches,
    )
    wins = _safe_int(
        raw.get("wins") if "wins" in raw else raw.get("escaped", raw.get("escapes")),
        fallback.wins,
    )
    draws = _safe_int(raw.get("draws"), fallback.draws)
    losses = _safe_int(raw.get("losses"), fallback.losses)
    rate_raw = (
        raw.get("escape_rate")
        if "escape_rate" in raw
        else raw.get("escapeRate")
        if "escapeRate" in raw
        else raw.get("win_rate")
        if "win_rate" in raw
        else raw.get("winRate")
        if "winRate" in raw
        else raw.get("rate")
    )
    rate = _safe_rate_pct(rate_raw)
    if rate is None and matches > 0:
        rate = 100.0 * wins / matches
    elif rate is None:
        rate = fallback.rate_pct
    return RoleSummary(matches=matches, wins=wins, draws=draws, losses=losses, rate_pct=rate)


def parse_stats_payload(
    payload: dict,
    fallback: HomeStatsSnapshot,
    *,
    period: str = "all",
) -> HomeStatsSnapshot:
    """Merge authoritative GET /api/v1/stats response with match-derived fallbacks."""
    if not isinstance(payload, dict):
        return fallback
    streaks = payload.get("streaks")
    streaks_dict = streaks if isinstance(streaks, dict) else {}

    overall = _merge_streak_dict(streaks_dict.get("overall"), fallback.overall)
    surv_streak = _merge_streak_dict(streaks_dict.get("survivor"), fallback.survivor_streak)
    kill_streak = _merge_streak_dict(streaks_dict.get("killer"), fallback.killer_streak)

    surv_summary = _merge_role_dict(payload.get("survivor"), fallback.survivor)
    kill_summary = _merge_role_dict(payload.get("killer"), fallback.killer)

    return HomeStatsSnapshot(
        overall=overall,
        survivor_streak=surv_streak,
        killer_streak=kill_streak,
        survivor=surv_summary,
        killer=kill_summary,
        today_wins=fallback.today_wins,
        today_draws=fallback.today_draws,
        today_losses=fallback.today_losses,
        today_best_run=fallback.today_best_run,
        recent_survivor=fallback.recent_survivor,
        recent_killer=fallback.recent_killer,
        period=period if period in STATS_PERIODS else fallback.period,
        has_stats_scope=True,
        status=fallback.status,
        has_token=fallback.has_token,
    )


def fetch_matches(
    token: str,
    limit: int,
    api_url: str = DEFAULT_API_URL,
    timeout: float = 8.0,
) -> list[HistoryCell]:
    clean = normalize_token(token)
    if not clean or not HEADER_SAFE_RE.fullmatch(clean):
        raise HistoryError("Invalid token format (expected et_…).")
    base = validate_api_url(api_url)
    fetch_limit = min(100, max(int(limit) + 15, 30))
    url = f"{base}/api/v1/matches?limit={fetch_limit}"
    request = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {clean}",
            "Accept": "application/json",
            "User-Agent": "entity-tracker-hud/0.10",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            data = json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as exc:
        detail = ""
        try:
            body = json.loads(exc.read().decode("utf-8"))
            detail = str(body.get("error") or "")
        except Exception:
            pass
        if exc.code == 401:
            raise HistoryError("API token invalid or revoked (401).") from exc
        if exc.code == 403:
            if detail == "scope_required":
                raise HistoryError("Token requires read:matches scope (403).") from exc
            if detail == "token_requires_supporter":
                raise HistoryError("API access requires Supporter tier (403).") from exc
            raise HistoryError("Access denied (403).") from exc
        if exc.code == 429:
            retry = 0.0
            try:
                retry = float(exc.headers.get("Retry-After") or 0.0)
            except ValueError:
                pass
            raise HistoryError("Rate limit reached (429).", retry_after=retry) from exc
        raise HistoryError(f"Entity Tracker error ({exc.code}).") from exc
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        raise HistoryError("Entity Tracker unreachable.") from exc
    except json.JSONDecodeError as exc:
        raise HistoryError("Invalid API response.") from exc

    if not isinstance(data, dict):
        raise HistoryError("Invalid API response.")
    return parse_matches(data, limit)


def fetch_stats(
    token: str,
    period: str = "all",
    api_url: str = DEFAULT_API_URL,
    timeout: float = 8.0,
) -> tuple[dict | None, bool]:
    """Fetch GET /api/v1/stats?period=... returning (payload, has_scope).

    Returns (None, False) cleanly when the token lacks the optional read:stats scope or
    when the stats endpoint is temporarily unavailable, so callers seamlessly fall back
    to match-derived streaks.
    """
    clean = normalize_token(token)
    if not clean or not HEADER_SAFE_RE.fullmatch(clean):
        return None, False
    try:
        base = validate_api_url(api_url)
    except HistoryError:
        return None, False
    safe_period = period if period in STATS_PERIODS else "all"
    url = f"{base}/api/v1/stats?period={urllib.parse.quote(safe_period)}"
    request = urllib.request.Request(
        url,
        headers={
            "Authorization": f"Bearer {clean}",
            "Accept": "application/json",
            "User-Agent": "entity-tracker-hud/0.10",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=timeout) as response:
            data = json.loads(response.read().decode("utf-8"))
        if isinstance(data, dict):
            return data, True
        return None, False
    except urllib.error.HTTPError:
        return None, False
    except (urllib.error.URLError, TimeoutError, OSError, json.JSONDecodeError):
        return None, False


def demo_cells(limit: int, *, role: str = "all") -> list[HistoryCell]:
    pattern = (
        ("survivor", "win", (2026, 12, 28)),
        ("survivor", "win", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("survivor", "loss", (2026, 12, 28)),
        ("killer", "win", (2026, 12, 28)),
        ("survivor", "loss", (2026, 12, 28)),
        ("survivor", "win", (2026, 12, 27)),
        ("killer", "draw", (2026, 12, 27)),
        ("survivor", "win", (2026, 12, 27)),
        ("killer", "loss", (2026, 12, 27)),
        ("survivor", "loss", (2026, 12, 27)),
        ("killer", "win", (2026, 12, 27)),
        ("survivor", "win", (2026, 12, 26)),
        ("survivor", "win", (2026, 12, 26)),
        ("killer", "loss", (2026, 12, 26)),
        ("survivor", "win", (2026, 12, 26)),
        ("killer", "win", (2026, 12, 26)),
    )
    filtered = [row for row in pattern if role == "all" or row[0] == role]
    if not filtered:
        filtered = list(pattern)
    count = max(1, int(limit))
    return [
        HistoryCell(match_id=f"demo-{idx}", role=r, result=result, day=day)
        for idx, (r, result, day) in ((i, filtered[i % len(filtered)]) for i in range(count))
    ]


def demo_home_stats(period: str = "all") -> HomeStatsSnapshot:
    cells = demo_cells(36, role="all")
    computed = compute_stats_from_matches(
        cells,
        period=period,
        today=(2026, 12, 28),
        has_token=True,
        status="Demo · Home Stats",
    )
    return HomeStatsSnapshot(
        overall=StreakInfo(current=4, current_type="win", best=7, worst=3),
        survivor_streak=StreakInfo(current=2, current_type="win", best=5, worst=3),
        killer_streak=StreakInfo(current=3, current_type="win", best=6, worst=2),
        survivor=RoleSummary(matches=48, wins=28, draws=0, losses=20, rate_pct=58.3),
        killer=RoleSummary(matches=34, wins=25, draws=3, losses=6, rate_pct=73.5),
        today_wins=5,
        today_draws=0,
        today_losses=2,
        today_best_run=3,
        recent_survivor=computed.recent_survivor,
        recent_killer=computed.recent_killer,
        period=period if period in STATS_PERIODS else "all",
        has_stats_scope=True,
        status="Demo · Home Stats",
        has_token=True,
    )


class HistoryPoller:
    def __init__(
        self,
        token: str,
        limit: int,
        api_url: str = DEFAULT_API_URL,
        on_update: Callable[[], None] | None = None,
        demo: bool = False,
        *,
        role_filter: str = "all",
        stats_period: str = "all",
        want_stats: bool = False,
    ) -> None:
        self._lock = threading.Lock()
        self._wake = threading.Event()
        self._stop = False
        self._token = normalize_token(token)
        self._limit = max(1, int(limit))
        self._api_url = api_url
        self._role_filter = role_filter if role_filter in HISTORY_ROLES else "all"
        self._stats_period = stats_period if stats_period in STATS_PERIODS else "all"
        self._want_stats = bool(want_stats)
        self._on_update = on_update
        self._demo = demo
        self._all_cells: tuple[HistoryCell, ...] = ()
        self._cells: tuple[HistoryCell, ...] = ()
        self._stats: HomeStatsSnapshot = HomeStatsSnapshot(
            period=self._stats_period, has_token=bool(self._token) or demo
        )
        self._status = ""
        self._thread: threading.Thread | None = None

    def _filtered_cells_locked(self) -> tuple[HistoryCell, ...]:
        if self._role_filter == "all":
            return self._all_cells[: self._limit]
        return tuple(c for c in self._all_cells if c.role == self._role_filter)[: self._limit]

    def snapshot(self) -> HistorySnapshot:
        with self._lock:
            return HistorySnapshot(
                cells=self._cells,
                status=self._status,
                has_token=bool(self._token) or self._demo,
            )

    def stats_snapshot(self) -> HomeStatsSnapshot:
        with self._lock:
            return self._stats

    def start(self) -> None:
        if self._demo:
            self._apply_demo()
            return
        if self._thread is not None:
            return
        self._stop = False
        self._thread = threading.Thread(target=self._run, name="entity-tracker-poller", daemon=True)
        self._thread.start()

    def stop(self) -> None:
        self._stop = True
        self._wake.set()
        if self._thread is not None:
            self._thread.join(timeout=1.0)
            self._thread = None

    def configure(
        self,
        *,
        token: str | None = None,
        limit: int | None = None,
        api_url: str | None = None,
        role_filter: str | None = None,
        stats_period: str | None = None,
        want_stats: bool | None = None,
    ) -> None:
        changed = False
        needs_fetch = False
        with self._lock:
            if token is not None:
                clean = normalize_token(token)
                if clean != self._token:
                    self._token = clean
                    if not clean:
                        self._all_cells = ()
                        self._cells = ()
                        self._status = "No API token saved."
                        self._stats = HomeStatsSnapshot(
                            period=self._stats_period, status=self._status, has_token=False
                        )
                    else:
                        self._status = "Loading matches…"
                    changed = True
                    needs_fetch = True
            if limit is not None:
                new_limit = max(1, int(limit))
                if new_limit != self._limit:
                    self._limit = new_limit
                    self._cells = self._filtered_cells_locked()
                    changed = True
                    needs_fetch = True
            if api_url is not None and api_url != self._api_url:
                self._api_url = api_url
                changed = True
                needs_fetch = True
            if role_filter is not None:
                rf = role_filter if role_filter in HISTORY_ROLES else "all"
                if rf != self._role_filter:
                    self._role_filter = rf
                    self._cells = self._filtered_cells_locked()
                    changed = True
                    if rf != "all" and len(self._cells) < self._limit:
                        needs_fetch = True
            if stats_period is not None:
                sp = stats_period if stats_period in STATS_PERIODS else "all"
                if sp != self._stats_period:
                    self._stats_period = sp
                    changed = True
                    needs_fetch = True
            if want_stats is not None and bool(want_stats) != self._want_stats:
                self._want_stats = bool(want_stats)
                changed = True
                if self._want_stats:
                    needs_fetch = True

        if self._demo:
            self._apply_demo()
            return
        if changed:
            self._notify()
        if needs_fetch:
            self._wake.set()

    def refresh_now(self) -> None:
        if self._demo:
            self._apply_demo()
            return
        self._wake.set()

    def _apply_demo(self) -> None:
        with self._lock:
            self._all_cells = tuple(demo_cells(max(self._limit, 36), role="all"))
            self._cells = self._filtered_cells_locked()
            self._stats = demo_home_stats(self._stats_period)
            self._status = f"Demo · {len(self._cells)} matches"
        self._notify()

    def _notify(self) -> None:
        if self._on_update is not None:
            self._on_update()

    def _run(self) -> None:
        while not self._stop:
            with self._lock:
                token = self._token
                limit = self._limit
                api_url = self._api_url
                role_filter = self._role_filter
                stats_period = self._stats_period
                want_stats = self._want_stats

            wait_seconds = POLL_SECONDS
            if not token:
                with self._lock:
                    self._all_cells = ()
                    self._cells = ()
                    self._status = "No API token saved."
                    self._stats = HomeStatsSnapshot(
                        period=stats_period, status=self._status, has_token=False
                    )
                self._notify()
            else:
                try:
                    # Fetch up to 100 rows when Home Stats or role filtering is active
                    fetch_count = 100 if (want_stats or role_filter != "all") else limit
                    all_cells = tuple(fetch_matches(token, fetch_count, api_url=api_url))
                    computed_stats = compute_stats_from_matches(
                        all_cells,
                        period=stats_period,
                        has_token=True,
                        status="",
                    )
                    final_stats = computed_stats
                    if want_stats:
                        payload, has_scope = fetch_stats(token, period=stats_period, api_url=api_url)
                        if payload is not None and has_scope:
                            final_stats = parse_stats_payload(
                                payload, computed_stats, period=stats_period
                            )

                    with self._lock:
                        if token == self._token:
                            self._all_cells = all_cells
                            self._cells = self._filtered_cells_locked()
                            scope_note = (
                                " · Home stats synced"
                                if want_stats and final_stats.has_stats_scope
                                else " · Add read:stats for all-time totals"
                                if want_stats
                                else ""
                            )
                            self._status = f"Connected · {len(self._cells)} matches{scope_note}"
                            self._stats = HomeStatsSnapshot(
                                overall=final_stats.overall,
                                survivor_streak=final_stats.survivor_streak,
                                killer_streak=final_stats.killer_streak,
                                survivor=final_stats.survivor,
                                killer=final_stats.killer,
                                today_wins=final_stats.today_wins,
                                today_draws=final_stats.today_draws,
                                today_losses=final_stats.today_losses,
                                today_best_run=final_stats.today_best_run,
                                recent_survivor=final_stats.recent_survivor,
                                recent_killer=final_stats.recent_killer,
                                period=final_stats.period,
                                has_stats_scope=final_stats.has_stats_scope,
                                status=self._status,
                                has_token=True,
                            )
                    self._notify()
                except HistoryError as exc:
                    if exc.retry_after > 0:
                        wait_seconds = max(POLL_SECONDS, min(300.0, exc.retry_after))
                    with self._lock:
                        if token == self._token:
                            self._status = str(exc)
                    self._notify()

            self._wake.wait(timeout=wait_seconds)
            self._wake.clear()

