#!/usr/bin/env bash
# Entity Tracker HUD — Self-Healing 1-Line Linux Installer / Updater
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/main/scripts/install-linux.sh | bash
set -euo pipefail

if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && "${SUDO_USER}" != "root" ]]; then
    echo "[entity-tracker-hud] Detected sudo — re-running installer as user '${SUDO_USER}'."
    exec sudo -u "$SUDO_USER" -H bash "$0" "$@"
fi

REPO="diononline-un/entity-tracker-hud"
INSTALL_DIR="${ENTITY_TRACKER_HUD_DIR:-$HOME/.local/share/entity-tracker-hud}"
ASSET_NAME="entity-tracker-hud-linux-x86_64.tar.gz"
RELEASE_BASE="https://github.com/${REPO}/releases/latest/download"

_log()  { printf '[entity-tracker-hud] %s\n' "$*"; }
_warn() { printf '[entity-tracker-hud] WARNING: %s\n' "$*" >&2; }

_fetch() {
    local url="$1"
    local out="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fLsS --retry 2 --connect-timeout 10 -o "$out" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$out" "$url"
    else
        _warn "Neither curl nor wget is available."
        return 1
    fi
}

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/entity-tracker-hud-install.XXXXXX")"
trap 'rm -rf "$TMP_DIR"' EXIT

SRC_ROOT=""

_log "Downloading latest Entity Tracker HUD release..."
if _fetch "${RELEASE_BASE}/${ASSET_NAME}" "$TMP_DIR/${ASSET_NAME}"; then
    if _fetch "${RELEASE_BASE}/SHA256SUMS.txt" "$TMP_DIR/SHA256SUMS.txt"; then
        if command -v sha256sum >/dev/null 2>&1; then
            EXPECTED="$(awk -v f="$ASSET_NAME" '$2 == f || $2 == "*"f {print tolower($1); exit}' "$TMP_DIR/SHA256SUMS.txt")"
            ACTUAL="$(sha256sum "$TMP_DIR/${ASSET_NAME}" | awk '{print tolower($1)}')"
            if [[ -n "$EXPECTED" && "$EXPECTED" != "$ACTUAL" ]]; then
                _warn "SHA-256 mismatch for ${ASSET_NAME} (expected ${EXPECTED:0:12}..., got ${ACTUAL:0:12}...)!"
                exit 1
            fi
            _log "Verified SHA-256 checksum."
        fi
    fi
    mkdir -p "$TMP_DIR/extracted"
    tar -xzf "$TMP_DIR/${ASSET_NAME}" -C "$TMP_DIR/extracted"
    if [[ -f "$TMP_DIR/extracted/dbd_overlay/__init__.py" ]]; then
        SRC_ROOT="$TMP_DIR/extracted"
    else
        for d in "$TMP_DIR/extracted"/*; do
            if [[ -d "$d" && -f "$d/dbd_overlay/__init__.py" ]]; then
                SRC_ROOT="$d"
                break
            fi
        done
    fi
else
    _warn "Release archive download failed; falling back to git clone from GitHub..."
    if command -v git >/dev/null 2>&1; then
        git clone --depth 1 "https://github.com/${REPO}.git" "$TMP_DIR/repo"
        SRC_ROOT="$TMP_DIR/repo"
    else
        _warn "git is not installed and release download failed."
        exit 1
    fi
fi

if [[ -z "$SRC_ROOT" || ! -f "$SRC_ROOT/dbd_overlay/__init__.py" ]]; then
    _warn "Could not locate valid Entity Tracker HUD package contents."
    exit 1
fi

_log "Installing files to $INSTALL_DIR (preserving user config & .venv)..."
mkdir -p "$INSTALL_DIR"

# Atomic-ish swap of dbd_overlay package without touching user config or .venv
rm -rf "$INSTALL_DIR/dbd_overlay.prev_backup"
if [[ -d "$INSTALL_DIR/dbd_overlay" ]]; then
    mv "$INSTALL_DIR/dbd_overlay" "$INSTALL_DIR/dbd_overlay.prev_backup"
fi
cp -a "$SRC_ROOT/dbd_overlay" "$INSTALL_DIR/dbd_overlay"
rm -rf "$INSTALL_DIR/dbd_overlay.prev_backup"

for dir_name in scripts docs; do
    if [[ -d "$SRC_ROOT/$dir_name" ]]; then
        mkdir -p "$INSTALL_DIR/$dir_name"
        cp -a "$SRC_ROOT/$dir_name/." "$INSTALL_DIR/$dir_name/"
    fi
done

for file_name in install.sh run.sh config.example.toml pyproject.toml README.md CHANGELOG.md LICENSE AGENTS.md CLAUDE.md; do
    if [[ -f "$SRC_ROOT/$file_name" ]]; then
        cp -f "$SRC_ROOT/$file_name" "$INSTALL_DIR/$file_name"
    fi
done

chmod +x "$INSTALL_DIR/install.sh" "$INSTALL_DIR/run.sh"

_log "Running self-healing dependency check & Start Menu setup..."
exec bash "$INSTALL_DIR/install.sh" "$@"
