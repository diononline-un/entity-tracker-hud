from __future__ import annotations

import hashlib
import json
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

from .chase import F_KEYS

DuelPhase = Literal["idle", "armed", "chasing", "downed"]
HealthState = Literal["healthy", "injured", "dying", "unknown"]

MIN_DUEL_CHASE_MS = 300


def format_duel_ms(ms: int) -> str:
    total_ms = max(0, int(ms))
    minutes, rem = divmod(total_ms, 60_000)
    secs, millis = divmod(rem, 1000)
    tenths = millis // 100
    return f"{minutes:02d}:{secs:02d}.{tenths}"


def hash_proof_file(path: Path) -> str:
    """Compute a deterministic SHA-256 digest of a locally recorded proof clip."""
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


@dataclass(frozen=True)
class DuelRoundRecord:
    round_index: int
    role: str
    chase_ms: int
    start_trigger: str  # "hotkey" | "auto_hit"
    end_trigger: str    # "hotkey" | "auto_down"
    killer_name: str
    map_slug: str
    started_at_epoch: float
    ended_at_epoch: float
    clip_offset_start_s: float | None = None
    clip_offset_end_s: float | None = None
    synced: bool = False
    sync_error: str = ""


@dataclass(frozen=True)
class DuelSnapshot:
    phase: DuelPhase = "idle"
    role: str = "survivor"
    sync_code: str = ""
    elapsed_ms: int = 0
    last_chase_ms: int = 0
    rounds: tuple[DuelRoundRecord, ...] = ()
    status_text: str = ""


# Empirically calibrated on 1920x1080 Dead by Daylight Patch 10.3.0 gameplay
# footage (DBD_2026-12-27_17-16-59.mp4, 100% HUD scale):
# - Slot 1 portrait crimson ring (healthy=0.000 even over red locker, injured=0.114..0.200)
# - Slot 1 horizontal bleed-out bar right of portrait (healthy/injured=0.000, dying=0.051..0.169)
# - Slot 1 bright white crawling survivor silhouette (healthy/injured=0.000..0.001, dying=0.014..0.015)
SLOT1_PORTRAIT_RING_ROI: tuple[float, float, float, float] = (0.040, 0.440, 0.082, 0.515)
SLOT1_BLEED_BAR_ROI: tuple[float, float, float, float] = (0.086, 0.495, 0.145, 0.512)


def vivid_crimson_ratio(rgb_bytes: bytes | bytearray | memoryview) -> float:
    """Fraction of pixels matching DbD's vivid crimson HUD red (rejects dark red lockers)."""
    total = len(rgb_bytes) // 3
    if total <= 0:
        return 0.0
    hits = 0
    for i in range(0, total * 3, 3):
        r = rgb_bytes[i]
        g = rgb_bytes[i + 1]
        b = rgb_bytes[i + 2]
        if r >= 135 and (r - (g if g >= b else b)) >= 65 and r * 10 > g * 18 and r * 10 > b * 18:
            hits += 1
    return hits / total


def bright_white_ratio(rgb_bytes: bytes | bytearray | memoryview) -> float:
    """Fraction of crisp white HUD icon pixels (e.g. downed crawling survivor silhouette)."""
    total = len(rgb_bytes) // 3
    if total <= 0:
        return 0.0
    hits = 0
    for i in range(0, total * 3, 3):
        if rgb_bytes[i] >= 200 and rgb_bytes[i + 1] >= 200 and rgb_bytes[i + 2] >= 200:
            hits += 1
    return hits / total


def mean_luma(rgb_bytes: bytes | bytearray | memoryview) -> float:
    """Normalized [0, 1] mean luminance of an RGB byte buffer."""
    total = len(rgb_bytes) // 3
    if total <= 0:
        return 0.0
    acc = 0.0
    for i in range(0, total * 3, 3):
        acc += 0.299 * rgb_bytes[i] + 0.587 * rgb_bytes[i + 1] + 0.114 * rgb_bytes[i + 2]
    return acc / (total * 255.0)


class HealthStateDetector:
    """Passive, EAC-safe survivor health-state classifier from HUD icon RGB crops.

    Evaluates normalized RGB samples from the left-side Survivor HUD portrait
    status slot (`SLOT1_PORTRAIT_RING_ROI` + `SLOT1_BLEED_BAR_ROI`, never reads
    process memory). Uses 2-frame debounce (>= 180 ms) so transient visual
    effects (Red Stain, flashlight blinds, Bloodlust) do not trigger false chase
    starts or downs.
    """

    def __init__(self, debounce_sec: float = 0.18) -> None:
        self._debounce_sec = max(0.05, float(debounce_sec))
        self._stable: HealthState = "healthy"
        self._candidate: HealthState | None = None
        self._candidate_since: float = 0.0

    @property
    def state(self) -> HealthState:
        return self._stable

    @staticmethod
    def classify_crops(
        ring_rgb: bytes | bytearray | memoryview,
        bleed_bar_rgb: bytes | bytearray | memoryview,
    ) -> HealthState:
        """Classify raw RGB24 bytes from Slot 1 portrait ring & bleed-out bar crops."""
        ring_luma = mean_luma(ring_rgb)
        if ring_luma < 0.015:
            return "unknown"
        ring_red = vivid_crimson_ratio(ring_rgb)
        bleed_red = vivid_crimson_ratio(bleed_bar_rgb)
        ring_white = bright_white_ratio(ring_rgb)
        return HealthStateDetector.classify_rgb(
            (ring_luma, ring_luma, ring_luma),
            red_ratio=ring_red,
            dying_bar_ratio=bleed_red,
            crawl_white_ratio=ring_white,
        )

    @staticmethod
    def classify_rgb(
        mean_rgb: tuple[float, float, float],
        *,
        red_ratio: float = 0.0,
        dying_bar_ratio: float = 0.0,
        crawl_white_ratio: float = 0.0,
    ) -> HealthState:
        """Classify a HUD status sample into healthy / injured / dying / unknown.

        Thresholds calibrated against 1920x1080 Patch 10.3.0 DbD footage:
        - Dying (downed): crimson bleed-out bar under survivor name
          (`dying_bar_ratio >= 0.045`, real range `0.051..0.169`) confirmed by
          either the white crawling icon (`crawl_white_ratio >= 0.008`, real
          `0.014..0.015`) or strong bleed bar saturation (`>= 0.080`).
        - Injured: vivid crimson blood halo around portrait (`red_ratio >= 0.060`,
          real range `0.114..0.200`) with no bleed-out bar (`< 0.045`).
        - Healthy: neutral portrait without crimson halo (real `0.000`, even over
          a red locker background).
        """
        r, g, b = mean_rgb
        if r < 0.015 and g < 0.015 and b < 0.015 and red_ratio < 0.02 and dying_bar_ratio < 0.02:
            return "unknown"
        if dying_bar_ratio >= 0.045 and (crawl_white_ratio >= 0.008 or dying_bar_ratio >= 0.080):
            return "dying"
        if red_ratio >= 0.060:
            return "injured"
        return "healthy"

    def observe(
        self,
        raw_state: HealthState,
        *,
        now: float,
    ) -> tuple[HealthState, HealthState] | None:
        """Feed one classified observation; returns `(prev, next)` on debounced transition."""
        if raw_state == "unknown" or raw_state == self._stable:
            self._candidate = None
            return None
        if self._candidate != raw_state:
            self._candidate = raw_state
            self._candidate_since = now
            return None
        if (now - self._candidate_since) >= self._debounce_sec:
            prev = self._stable
            self._stable = raw_state
            self._candidate = None
            return (prev, raw_state)
        return None


class DuelState:
    """OS-agnostic 1v1 Chase Duel state machine (Shack-start -> Downed-end).

    Supports both:
    - Single-hotkey comp rhythm (F7 arm/start/stop, F8 cancel, Shift+F7 swap role)
    - Passive HealthStateDetector auto-start (healthy -> injured) & auto-stop (injured -> dying)
    - Auto-Record clip offset bookmarking relative to the active trial recording
    """

    def __init__(
        self,
        *,
        role: str = "survivor",
        sync_code: str = "",
        auto_detect: bool = True,
    ) -> None:
        self.role: str = role if role in ("survivor", "killer") else "survivor"
        self.sync_code: str = sync_code.strip().upper()
        self.auto_detect: bool = bool(auto_detect)
        self.killer_name: str = ""
        self.map_slug: str = ""
        self._phase: DuelPhase = "idle"
        self._started_mono: float | None = None
        self._started_epoch: float = 0.0
        self._clip_start_offset_s: float | None = None
        self._last_chase_ms: int = 0
        self._rounds: list[DuelRoundRecord] = []
        self._status_text: str = ""
        self._hotkey_sources: dict[str, set[str]] = {}
        self._mod_sources: dict[str, set[str]] = {}
        self.health_detector = HealthStateDetector()

    def handle_modifier(self, name: str, pressed: bool, source: str = "default") -> None:
        if pressed:
            self._mod_sources.setdefault(name, set()).add(source)
            return
        sources = self._mod_sources.get(name)
        if sources is None:
            return
        sources.discard(source)
        if not sources:
            self._mod_sources.pop(name, None)

    def arm(self) -> str:
        if self._phase == "chasing":
            return "chasing"
        self._phase = "armed"
        self._status_text = "Armed at Shack"
        return "armed"

    def swap_role(self) -> str:
        self.role = "killer" if self.role == "survivor" else "survivor"
        self._status_text = f"Role: {self.role.upper()}"
        return self.role

    def start_chase(
        self,
        *,
        now: float | None = None,
        epoch_now: float | None = None,
        trigger: str = "hotkey",
        recording_elapsed_s: float | None = None,
    ) -> str:
        ts = time.monotonic() if now is None else now
        self._phase = "chasing"
        self._started_mono = ts
        self._started_epoch = time.time() if epoch_now is None else epoch_now
        self._clip_start_offset_s = recording_elapsed_s
        self._start_trigger = trigger
        self._status_text = "CHASE LIVE"
        return "start"

    def finish_chase(
        self,
        *,
        now: float | None = None,
        epoch_now: float | None = None,
        trigger: str = "hotkey",
        recording_elapsed_s: float | None = None,
    ) -> DuelRoundRecord | None:
        if self._phase != "chasing" or self._started_mono is None:
            return None
        ts = time.monotonic() if now is None else now
        duration_ms = max(0, int(round((ts - self._started_mono) * 1000.0)))
        self._started_mono = None
        if duration_ms < MIN_DUEL_CHASE_MS:
            self._phase = "armed"
            self._status_text = "Too short — cancelled"
            return None
        end_epoch = time.time() if epoch_now is None else epoch_now
        rec = DuelRoundRecord(
            round_index=len(self._rounds) + 1,
            role=self.role,
            chase_ms=duration_ms,
            start_trigger=getattr(self, "_start_trigger", "hotkey"),
            end_trigger=trigger,
            killer_name=self.killer_name,
            map_slug=self.map_slug,
            started_at_epoch=self._started_epoch,
            ended_at_epoch=end_epoch,
            clip_offset_start_s=self._clip_start_offset_s,
            clip_offset_end_s=recording_elapsed_s,
        )
        self._rounds.insert(0, rec)
        self._last_chase_ms = duration_ms
        self._phase = "downed"
        self._status_text = f"DOWNED · {format_duel_ms(duration_ms)}"
        return rec

    def cancel(self) -> str | None:
        if self._phase == "idle":
            return None
        self._started_mono = None
        self._phase = "idle"
        self._status_text = "Cancelled"
        return "cancel"

    def observe_health_state(
        self,
        raw_state: HealthState,
        *,
        now: float,
        epoch_now: float | None = None,
        recording_elapsed_s: float | None = None,
    ) -> tuple[str, DuelRoundRecord | None] | None:
        """Process a passive HUD health-state sample for automatic 1v1 timing."""
        if not self.auto_detect:
            return None
        transition = self.health_detector.observe(raw_state, now=now)
        if transition is None:
            return None
        prev_state, next_state = transition
        if self._phase == "armed" and prev_state == "healthy" and next_state == "injured":
            self.start_chase(
                now=now,
                epoch_now=epoch_now,
                trigger="auto_hit",
                recording_elapsed_s=recording_elapsed_s,
            )
            return ("start", None)
        if self._phase == "chasing" and next_state == "dying":
            rec = self.finish_chase(
                now=now,
                epoch_now=epoch_now,
                trigger="auto_down",
                recording_elapsed_s=recording_elapsed_s,
            )
            if rec is not None:
                return ("downed", rec)
        return None

    def handle_hotkey(
        self,
        key: str,
        pressed: bool,
        source: str = "default",
        *,
        toggle_key: str = "F7",
        cancel_key: str = "F8",
        now: float | None = None,
        recording_elapsed_s: float | None = None,
    ) -> tuple[str, DuelRoundRecord | None] | None:
        if key not in F_KEYS:
            return None
        if not pressed:
            sources = self._hotkey_sources.get(key)
            if sources is not None:
                sources.discard(source)
                if not sources:
                    self._hotkey_sources.pop(key, None)
            return None

        sources = self._hotkey_sources.setdefault(key, set())
        was_down = bool(sources)
        sources.add(source)
        if was_down:
            return None

        has_ctrl_or_alt = any(
            m in self._mod_sources for m in ("CTRL_L", "CTRL_R", "ALT_L", "ALT_R", "META_L", "META_R")
        )
        if has_ctrl_or_alt:
            return None

        has_shift = "SHIFT_L" in self._mod_sources or "SHIFT_R" in self._mod_sources
        ts = time.monotonic() if now is None else now

        if key == toggle_key:
            if has_shift:
                self.swap_role()
                return ("swap_role", None)
            if self._phase in ("idle", "downed"):
                self.start_chase(now=ts, trigger="hotkey", recording_elapsed_s=recording_elapsed_s)
                return ("start", None)
            if self._phase == "armed":
                self.start_chase(now=ts, trigger="hotkey", recording_elapsed_s=recording_elapsed_s)
                return ("start", None)
            rec = self.finish_chase(now=ts, trigger="hotkey", recording_elapsed_s=recording_elapsed_s)
            return ("downed", rec) if rec is not None else ("cancel", None)

        if key == cancel_key:
            out = self.cancel()
            return (out, None) if out else None

        return None

    def snapshot(self, now: float | None = None) -> DuelSnapshot:
        ts = time.monotonic() if now is None else now
        elapsed_ms = (
            max(0, int(round((ts - self._started_mono) * 1000.0)))
            if self._phase == "chasing" and self._started_mono is not None
            else 0
        )
        return DuelSnapshot(
            phase=self._phase,
            role=self.role,
            sync_code=self.sync_code,
            elapsed_ms=elapsed_ms,
            last_chase_ms=self._last_chase_ms,
            rounds=tuple(self._rounds),
            status_text=self._status_text,
        )


def sync_duel_round(
    api_url: str,
    record: DuelRoundRecord,
    *,
    sync_code: str = "",
    api_token: str = "",
    clip_sha256: str = "",
    timeout: float = 6.0,
) -> tuple[bool, str]:
    """Push a finished 1v1 round to Entity Tracker `/api/duels/hud-sync`."""
    base = api_url.rstrip("/")
    if not base:
        return (False, "Missing API URL")
    if not sync_code and not api_token:
        return (False, "Set a 1v1 Sync Code or Entity Tracker token")

    payload = {
        "syncCode": sync_code.strip().upper() or None,
        "role": record.role,
        "chaseMs": record.chase_ms,
        "startTrigger": record.start_trigger,
        "endTrigger": record.end_trigger,
        "killerName": record.killer_name or None,
        "mapSlug": record.map_slug or None,
        "clipOffsetStartS": record.clip_offset_start_s,
        "clipOffsetEndS": record.clip_offset_end_s,
        "clipSha256": clip_sha256 or None,
    }
    body = json.dumps(payload).encode("utf-8")
    headers = {
        "Content-Type": "application/json",
        "User-Agent": "EntityTrackerHUD/1v1",
    }
    if api_token:
        headers["Authorization"] = f"Bearer {api_token.strip()}"

    req = urllib.request.Request(
        f"{base}/api/duels/hud-sync",
        data=body,
        headers=headers,
        method="POST",
    )
    try:
        with urllib.request.urlopen(req, timeout=timeout) as resp:
            raw = resp.read().decode("utf-8", errors="replace")
            if 200 <= resp.status < 300:
                return (True, raw)
            return (False, f"HTTP {resp.status}")
    except urllib.error.HTTPError as exc:
        return (False, f"HTTP {exc.code}")
    except (urllib.error.URLError, TimeoutError, OSError) as exc:
        return (False, str(exc))
