from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import stat
import subprocess
import sys
import tarfile
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import zipfile
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path

from . import __version__

GITHUB_REPO = "diononline-un/entity-tracker-hud"
LATEST_RELEASE_API = f"https://api.github.com/repos/{GITHUB_REPO}/releases/latest"
RELEASES_PAGE_URL = f"https://github.com/{GITHUB_REPO}/releases/latest"

ALLOWED_DOWNLOAD_HOSTS = frozenset(
    {
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
        "codeload.github.com",
    }
)

_SEMVER_RE = re.compile(r"v?(\d+)(?:\.(\d+))?(?:\.(\d+))?")
_SHA_LINE_RE = re.compile(r"^([0-9a-fA-F]{64})\s+\*?(.+)$")
_SAFE_VER_RE = re.compile(r"[^0-9A-Za-z._-]")

MAX_UPDATE_BYTES = 150 * 1024 * 1024
MAX_ARCHIVE_UNCOMPRESSED_BYTES = 250 * 1024 * 1024
MAX_ARCHIVE_MEMBERS = 4096
MAX_API_BYTES = 4 * 1024 * 1024

ProgressCallback = Callable[[str, float], None]


@dataclass(frozen=True)
class UpdateInfo:
    current_version: str
    latest_version: str
    update_available: bool
    release_url: str
    release_name: str
    release_notes: str
    asset_name: str
    asset_url: str
    asset_size: int
    sha256_url: str
    published_at: str
    error: str = ""


def parse_version(raw: str) -> tuple[int, int, int]:
    """Parse a SemVer tag like 'v0.7.0' or '0.6.1' into a sortable (major, minor, patch) tuple."""
    m = _SEMVER_RE.search(str(raw or "").strip())
    if not m:
        return (0, 0, 0)
    return (int(m.group(1)), int(m.group(2) or 0), int(m.group(3) or 0))


def is_newer_version(latest: str, current: str = __version__) -> bool:
    return parse_version(latest) > parse_version(current)


def validate_release_url(url: str) -> str:
    """Enforce HTTPS and GitHub release asset host allowlist."""
    parsed = urllib.parse.urlparse(str(url or "").strip())
    if parsed.scheme != "https":
        raise ValueError(f"Refusing non-HTTPS update URL: {url}")
    host = (parsed.hostname or "").lower()
    if host not in ALLOWED_DOWNLOAD_HOSTS:
        raise ValueError(f"Refusing untrusted update host: {host}")
    return parsed.geturl()


def is_frozen_windows() -> bool:
    """Return True when running from the standalone PyInstaller/MSI Windows executable."""
    return bool(getattr(sys, "frozen", False) and sys.platform == "win32")


def select_platform_asset(
    assets: list[dict],
    *,
    platform: str | None = None,
    frozen_win: bool | None = None,
) -> tuple[dict | None, str]:
    """Pick the matching release package for Linux or Windows plus optional SHA256SUMS.txt URL."""
    plat = platform or sys.platform
    is_win = plat == "win32"
    use_msi = (
        is_frozen_windows()
        if (frozen_win is None and platform is None)
        else bool(frozen_win)
    )

    if is_win and use_msi:
        preferred = (
            "EntityTrackerHUD-x64.msi",
            "entity-tracker-hud-x64.msi",
            "entity-tracker-hud-windows-x64.zip",
            "dbd-input-overlay-windows-x64.zip",
        )
        fallback_suffixes = (".msi", ".zip")
    elif is_win:
        preferred = (
            "entity-tracker-hud-windows-x64.zip",
            "dbd-input-overlay-windows-x64.zip",
            "EntityTrackerHUD-x64.msi",
        )
        fallback_suffixes = (".zip", ".msi")
    else:
        preferred = (
            "entity-tracker-hud-linux-x86_64.tar.gz",
            "dbd-input-overlay-linux-x86_64.tar.gz",
        )
        fallback_suffixes = (".tar.gz",)

    by_name = {str(a.get("name") or ""): a for a in assets if isinstance(a, dict)}
    sha_asset = by_name.get("SHA256SUMS.txt")
    sha_url = str(sha_asset.get("browser_download_url") or "") if sha_asset else ""

    for name in preferred:
        if name in by_name:
            return by_name[name], sha_url

    for suffix in fallback_suffixes:
        for name, asset in by_name.items():
            if name.lower().endswith(suffix):
                return asset, sha_url

    return None, sha_url


def parse_sha256sums(text: str) -> dict[str, str]:
    """Parse standard GNU sha256sum output ('<hex>  <filename>')."""
    out: dict[str, str] = {}
    for line in str(text or "").splitlines():
        m = _SHA_LINE_RE.match(line.strip())
        if m:
            digest = m.group(1).lower()
            fname = Path(m.group(2).strip()).name
            out[fname] = digest
    return out


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as fh:
        for chunk in iter(lambda: fh.read(1 << 16), b""):
            h.update(chunk)
    return h.hexdigest().lower()


def _is_safe_asset_name(name: str) -> bool:
    clean = str(name or "")
    return bool(
        clean
        and clean not in (".", "..")
        and "/" not in clean
        and "\\" not in clean
        and Path(clean).name == clean
    )


def _http_get_bytes(
    url: str,
    *,
    timeout: float = 8.0,
    accept: str = "application/octet-stream",
    max_bytes: int = MAX_API_BYTES,
) -> bytes:
    safe_url = validate_release_url(url)
    req = urllib.request.Request(
        safe_url,
        headers={
            "Accept": accept,
            "User-Agent": f"entity-tracker-hud/{__version__}",
        },
    )
    with urllib.request.urlopen(req, timeout=timeout) as resp:
        validate_release_url(resp.geturl())
        data = resp.read(max_bytes + 1)
        if len(data) > max_bytes:
            raise ValueError(f"Response exceeded maximum size limit ({max_bytes} bytes)")
        return data


def check_for_update(
    *,
    current_version: str = __version__,
    api_url: str = LATEST_RELEASE_API,
    platform: str | None = None,
    timeout: float = 6.0,
) -> UpdateInfo:
    """Query GitHub Releases API and compare latest tag against installed version."""
    try:
        raw = _http_get_bytes(api_url, timeout=timeout, accept="application/vnd.github+json")
        data = json.loads(raw.decode("utf-8"))
    except (urllib.error.URLError, TimeoutError, ValueError, OSError) as exc:
        return UpdateInfo(
            current_version=current_version,
            latest_version=current_version,
            update_available=False,
            release_url=RELEASES_PAGE_URL,
            release_name="",
            release_notes="",
            asset_name="",
            asset_url="",
            asset_size=0,
            sha256_url="",
            published_at="",
            error=f"Update check failed: {exc}",
        )

    tag = str(data.get("tag_name") or "").strip()
    latest_ver = tag.lstrip("vV") or current_version
    assets = data.get("assets") if isinstance(data.get("assets"), list) else []
    chosen, sha_url = select_platform_asset(assets, platform=platform)
    notes_raw = str(data.get("body") or "").strip()
    first_lines = "\n".join(line for line in notes_raw.splitlines()[:4]).strip()

    return UpdateInfo(
        current_version=current_version,
        latest_version=latest_ver,
        update_available=is_newer_version(latest_ver, current_version),
        release_url=str(data.get("html_url") or RELEASES_PAGE_URL),
        release_name=str(data.get("name") or tag or f"v{latest_ver}"),
        release_notes=first_lines,
        asset_name=str(chosen.get("name") or "") if chosen else "",
        asset_url=str(chosen.get("browser_download_url") or "") if chosen else "",
        asset_size=int(chosen.get("size") or 0) if chosen else 0,
        sha256_url=sha_url,
        published_at=str(data.get("published_at") or ""),
    )


def _safe_extract_zip(archive: Path, dest: Path, *, max_bytes: int = MAX_ARCHIVE_UNCOMPRESSED_BYTES) -> None:
    dest_resolved = dest.resolve()
    total_written = 0
    with zipfile.ZipFile(archive, "r") as zf:
        members = zf.infolist()
        if len(members) > MAX_ARCHIVE_MEMBERS:
            raise ValueError(f"Update archive exceeds maximum member count ({MAX_ARCHIVE_MEMBERS})")
        for member in members:
            unix_mode = (member.external_attr >> 16) & 0o170000
            if unix_mode == stat.S_IFLNK:
                raise ValueError(f"Unsafe symlink in update archive blocked: {member.filename}")
            member_path = (dest / member.filename).resolve()
            if not str(member_path).startswith(str(dest_resolved) + os.sep) and member_path != dest_resolved:
                raise ValueError(f"Unsafe zip path traversal blocked: {member.filename}")
            if member.file_size < 0 or total_written + member.file_size > max_bytes:
                raise ValueError(f"Update archive exceeds maximum uncompressed size ({max_bytes} bytes)")
            if member.is_dir():
                member_path.mkdir(parents=True, exist_ok=True)
                continue
            member_path.parent.mkdir(parents=True, exist_ok=True)
            with zf.open(member, "r") as src_fh, member_path.open("wb") as out_fh:
                while True:
                    chunk = src_fh.read(1 << 16)
                    if not chunk:
                        break
                    total_written += len(chunk)
                    if total_written > max_bytes:
                        raise ValueError(f"Update archive exceeds maximum uncompressed size ({max_bytes} bytes)")
                    out_fh.write(chunk)


def _safe_extract_tar(archive: Path, dest: Path, *, max_bytes: int = MAX_ARCHIVE_UNCOMPRESSED_BYTES) -> None:
    dest_resolved = dest.resolve()
    total_written = 0
    with tarfile.open(archive, "r:*") as tf:
        for count, member in enumerate(tf, 1):
            if count > MAX_ARCHIVE_MEMBERS:
                raise ValueError(f"Update archive exceeds maximum member count ({MAX_ARCHIVE_MEMBERS})")
            if member.issym() or member.islnk():
                raise ValueError(f"Unsafe symlink in update archive blocked: {member.name}")
            if not (member.isfile() or member.isdir()):
                raise ValueError(f"Unsafe special file in update archive blocked: {member.name}")
            member_path = (dest / member.name).resolve()
            if not str(member_path).startswith(str(dest_resolved) + os.sep) and (
                not member.isdir() or member_path != dest_resolved
            ):
                raise ValueError(f"Unsafe tar path traversal blocked: {member.name}")
            if member.size < 0 or total_written + member.size > max_bytes:
                raise ValueError(f"Update archive exceeds maximum uncompressed size ({max_bytes} bytes)")
            if member.isdir():
                member_path.mkdir(parents=True, exist_ok=True)
                continue
            src_fh = tf.extractfile(member)
            if src_fh is None:
                continue
            member_path.parent.mkdir(parents=True, exist_ok=True)
            with src_fh, member_path.open("wb") as out_fh:
                while True:
                    chunk = src_fh.read(1 << 16)
                    if not chunk:
                        break
                    total_written += len(chunk)
                    if total_written > max_bytes:
                        raise ValueError(f"Update archive exceeds maximum uncompressed size ({max_bytes} bytes)")
                    out_fh.write(chunk)


def _locate_extracted_root(extract_dir: Path) -> Path:
    """Locate the directory inside the extracted archive that contains dbd_overlay/__init__.py."""
    if (extract_dir / "dbd_overlay" / "__init__.py").is_file():
        return extract_dir
    for child in sorted(extract_dir.iterdir()):
        if child.is_dir() and (child / "dbd_overlay" / "__init__.py").is_file():
            return child
    raise ValueError("Update archive does not contain dbd_overlay/__init__.py")


def install_root_dir() -> Path:
    """Return the installed Entity Tracker HUD root directory containing dbd_overlay/."""
    return Path(__file__).resolve().parent.parent


def apply_extracted_update(source_root: Path, target_root: Path) -> list[str]:
    """Copy verified release files from `source_root` into `target_root`, preserving user config & .venv."""
    if not (source_root / "dbd_overlay" / "__init__.py").is_file():
        raise ValueError("Extracted source root is missing dbd_overlay/__init__.py")

    updated: list[str] = []
    # 1. Replace dbd_overlay package cleanly via staged swap
    src_pkg = source_root / "dbd_overlay"
    dst_pkg = target_root / "dbd_overlay"
    backup_pkg = target_root / "dbd_overlay.prev_backup"
    if backup_pkg.exists():
        shutil.rmtree(backup_pkg, ignore_errors=True)
    if dst_pkg.exists():
        dst_pkg.rename(backup_pkg)
    try:
        shutil.copytree(src_pkg, dst_pkg)
        updated.append("dbd_overlay/")
    except Exception:
        if backup_pkg.exists() and not dst_pkg.exists():
            backup_pkg.rename(dst_pkg)
        raise
    else:
        shutil.rmtree(backup_pkg, ignore_errors=True)

    # 2. Update scripts/ and top-level launcher/docs files without touching .venv or user config
    src_scripts = source_root / "scripts"
    if src_scripts.is_dir():
        dst_scripts = target_root / "scripts"
        dst_scripts.mkdir(parents=True, exist_ok=True)
        for item in src_scripts.iterdir():
            if item.is_file():
                dst_item = dst_scripts / item.name
                shutil.copy2(item, dst_item)
                if sys.platform != "win32" and item.suffix in (".sh", ".py"):
                    dst_item.chmod(dst_item.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        updated.append("scripts/")

    for fname in ("install.sh", "run.sh", "config.example.toml", "pyproject.toml", "README.md", "CHANGELOG.md"):
        src_file = source_root / fname
        if src_file.is_file():
            dst_file = target_root / fname
            shutil.copy2(src_file, dst_file)
            if sys.platform != "win32" and fname.endswith(".sh"):
                dst_file.chmod(dst_file.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
            updated.append(fname)

    return updated


def download_and_apply_update(
    info: UpdateInfo,
    *,
    target_root: Path | None = None,
    on_progress: ProgressCallback | None = None,
    timeout: float = 30.0,
) -> tuple[bool, str]:
    """Download the GitHub Release asset, verify SHA-256, and install in-place (or launch MSI)."""
    if not info.asset_url or not info.asset_name:
        return False, "No matching platform download asset found in this GitHub Release."
    if not _is_safe_asset_name(info.asset_name):
        return False, f"Invalid update asset name: {info.asset_name}"
    if not info.sha256_url or not info.sha256_url.strip():
        return False, "Release is missing SHA256SUMS.txt; aborting update."

    def _prog(stage: str, pct: float) -> None:
        if on_progress is not None:
            on_progress(stage, max(0.0, min(1.0, pct)))

    is_msi = info.asset_name.lower().endswith(".msi")
    root = target_root or install_root_dir()
    if not is_msi and not os.access(root, os.W_OK):
        return False, f"Install directory is not writable ({root}). Download manually from GitHub Releases."

    try:
        safe_asset_url = validate_release_url(info.asset_url)
        with tempfile.TemporaryDirectory(prefix="et-hud-update-") as tmp_str:
            tmp = Path(tmp_str)
            archive_path = tmp / info.asset_name

            _prog(f"Downloading v{info.latest_version}…", 0.10)
            req = urllib.request.Request(
                safe_asset_url,
                headers={"User-Agent": f"entity-tracker-hud/{__version__}"},
            )
            downloaded = 0
            total = max(1, info.asset_size)
            with urllib.request.urlopen(req, timeout=timeout) as resp:
                validate_release_url(resp.geturl())
                hdr_len = int(resp.headers.get("Content-Length") or 0)
                if hdr_len > 0:
                    total = hdr_len
                with archive_path.open("wb") as out_fh:
                    while True:
                        chunk = resp.read(1 << 16)
                        if not chunk:
                            break
                        downloaded += len(chunk)
                        if downloaded > MAX_UPDATE_BYTES:
                            return False, "Update download exceeded maximum size limit."
                        out_fh.write(chunk)
                        _prog(
                            f"Downloading v{info.latest_version} ({downloaded // 1024} KB)…",
                            0.10 + 0.55 * min(1.0, downloaded / total),
                        )

            _prog("Verifying SHA-256 checksum…", 0.72)
            sums_raw = _http_get_bytes(info.sha256_url, timeout=10.0, accept="text/plain")
            sums = parse_sha256sums(sums_raw.decode("utf-8", errors="replace"))
            expected = sums.get(info.asset_name)
            if not expected:
                return (
                    False,
                    f"SHA256SUMS.txt does not contain a checksum for {info.asset_name}; aborting update.",
                )
            actual = sha256_file(archive_path)
            if actual != expected:
                return (
                    False,
                    f"SHA-256 mismatch for {info.asset_name} (expected {expected[:12]}…, got {actual[:12]}…).",
                )

            if is_msi:
                _prog(f"Launching MSI installer for v{info.latest_version}…", 0.90)
                safe_ver = _SAFE_VER_RE.sub("_", str(info.latest_version or "update"))
                msi_dir = Path(tempfile.mkdtemp(prefix="et-hud-msi-"))
                staged_msi = msi_dir / f"EntityTrackerHUD-{safe_ver}.msi"
                try:
                    shutil.copy2(archive_path, staged_msi)
                    if sys.platform == "win32":
                        subprocess.Popen(
                            ["msiexec", "/i", str(staged_msi), "/qb"],
                            creationflags=getattr(subprocess, "DETACHED_PROCESS", 0x00000008),
                        )
                except Exception:
                    shutil.rmtree(msi_dir, ignore_errors=True)
                    raise
                _prog(f"MSI installer launched for v{info.latest_version}", 1.0)
                return True, f"MSI installer launched for v{info.latest_version} — completing upgrade…"

            _prog("Extracting release archive…", 0.82)
            extract_dir = tmp / "extracted"
            extract_dir.mkdir(parents=True, exist_ok=True)
            if info.asset_name.lower().endswith(".zip"):
                _safe_extract_zip(archive_path, extract_dir)
            else:
                _safe_extract_tar(archive_path, extract_dir)

            src_root = _locate_extracted_root(extract_dir)
            _prog("Installing updated HUD files…", 0.92)
            apply_extracted_update(src_root, root)

            # On real Linux installs, keep Start Menu .desktop entry & caches fresh after every update
            if target_root is None and sys.platform != "win32":
                installer = root / "install.sh"
                if installer.is_file():
                    try:
                        subprocess.run(
                            ["bash", str(installer), "--repair-entry"],
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL,
                            timeout=6.0,
                        )
                    except (OSError, subprocess.TimeoutExpired):
                        pass

            _prog(f"Updated to v{info.latest_version} — restarting…", 1.0)
            return True, f"Updated to v{info.latest_version}"
    except Exception as exc:
        return False, f"Update failed: {exc}"


def relaunch_hud(extra_args: list[str] | None = None) -> bool:
    """Spawn a fresh Entity Tracker HUD process so the newly installed version takes over."""
    if is_frozen_windows():
        args = [sys.executable]
        cwd = str(Path(sys.executable).resolve().parent)
    else:
        args = [sys.executable, "-m", "dbd_overlay"]
        cwd = str(install_root_dir())
    if extra_args:
        args.extend(extra_args)
    try:
        kwargs: dict = {"cwd": cwd}
        if sys.platform == "win32":
            kwargs["creationflags"] = getattr(subprocess, "DETACHED_PROCESS", 0x00000008)
        else:
            kwargs["start_new_session"] = True
        subprocess.Popen(args, **kwargs)
        return True
    except OSError:
        return False
