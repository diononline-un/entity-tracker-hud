#!/usr/bin/env bash
# Entity Tracker HUD (Native Rust) — 1-Line Zero-Dependency Linux Installer / Updater
#
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/main/scripts/install-linux.sh | bash
#
# Installs a single standalone native binary (~6 MB, zero Python/GTK/Cairo/Wayland-C/X11-C/libdbus deps):
#   1. Prefers the prebuilt SHA-256 verified Linux binary from GitHub Releases (~3 seconds, no compiler).
#   2. Automatically falls back to building from source (rust-v2 / main) if no Rust release is live yet
#      or when `--from-source` is passed.
#   3. Creates Start Menu entry + Clairvoyance SVG icon and preserves existing config.toml & upload hooks.
set -euo pipefail

if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && "${SUDO_USER}" != "root" ]]; then
    echo "[entity-tracker-hud] Detected sudo — re-running installer as user '${SUDO_USER}'."
    exec sudo -u "$SUDO_USER" -H bash "$0" "$@"
fi

REPO="${ET_HUD_REPO_SLUG:-diononline-un/entity-tracker-hud}"
REPO_URL="${ET_HUD_REPO:-https://github.com/${REPO}.git}"
BRANCH="${ET_HUD_BRANCH:-main}"
ASSET_NAME="entity-tracker-hud-linux-x86_64.tar.gz"
RELEASE_BASE="https://github.com/${REPO}/releases/latest/download"
SRC_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/entity-tracker-hud-rust-src"
BIN_DIR="$HOME/.local/bin"
BIN_PATH="$BIN_DIR/entity-tracker-hud"
LEGACY_BIN="$BIN_DIR/dbd-input-overlay"

FROM_SOURCE=0
SETUP_INPUT=0
RUN_DEMO=0
REPAIR_ONLY=0

for arg in "$@"; do
    case "$arg" in
        --from-source) FROM_SOURCE=1 ;;
        --setup-input) SETUP_INPUT=1 ;;
        --demo) RUN_DEMO=1 ;;
        --repair-entry|--desktop-only) REPAIR_ONLY=1 ;;
        --branch=*) BRANCH="${arg#--branch=}"; FROM_SOURCE=1 ;;
        -h|--help)
            cat <<EOF
Entity Tracker HUD (Native Rust) — Linux Installer

Usage:
  curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/main/scripts/install-linux.sh | bash
  ./scripts/install-linux.sh [OPTIONS]

Options:
  --from-source     Build native Rust binary from Git source instead of downloading prebuilt release
  --branch=<name>   Git branch to build from (implies --from-source; e.g. --branch=rust-v2)
  --setup-input     Also install passive udev read-access rule for keyboard/mouse/controller
  --repair-entry    Only recreate Start Menu .desktop entry & Clairvoyance icon
  --demo            Launch interactive demo preview after installation
EOF
            exit 0
            ;;
    esac
done

log()  { printf '\033[1;31m[entity-tracker-hud]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[entity-tracker-hud]\033[0m %s\n' "$*" >&2; }

if [[ "$REPAIR_ONLY" -eq 1 && -x "$BIN_PATH" ]]; then
    "$BIN_PATH" --install-desktop
    log "Start Menu entry & Clairvoyance icon refreshed."
    exit 0
fi

_fetch() {
    local url="$1"
    local out="$2"
    if command -v curl >/dev/null 2>&1; then
        curl -fLsS --retry 2 --connect-timeout 10 -o "$out" "$url"
    elif command -v wget >/dev/null 2>&1; then
        wget -q -O "$out" "$url"
    else
        warn "Neither curl nor wget is available."
        return 1
    fi
}

_is_elf_binary() {
    local path="$1"
    [[ -f "$path" ]] || return 1
    local magic
    magic="$(od -An -tx1 -N4 "$path" 2>/dev/null | tr -d ' \n' || true)"
    [[ "$magic" == "7f454c46" ]]
}

TMP_DIR="$(mktemp -d "${TMPDIR:-/tmp}/entity-tracker-hud-install.XXXXXX")"
chmod 700 "$TMP_DIR"
trap 'rm -rf "$TMP_DIR"' EXIT

BUILT_BIN=""

# 1. Check if extracted archive right next to this script already holds the ELF binary
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi
if [[ "$FROM_SOURCE" -eq 0 && -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/entity-tracker-hud" ]] && _is_elf_binary "$SCRIPT_DIR/entity-tracker-hud"; then
    BUILT_BIN="$SCRIPT_DIR/entity-tracker-hud"
    log "Using prebuilt native Rust binary from archive: $BUILT_BIN"
fi

# 2. Try fast SHA-256 verified prebuilt binary download from GitHub Releases
if [[ -z "$BUILT_BIN" && "$FROM_SOURCE" -eq 0 ]]; then
    log "Checking GitHub Releases for prebuilt native Rust binary..."
    if _fetch "${RELEASE_BASE}/${ASSET_NAME}" "$TMP_DIR/${ASSET_NAME}"; then
        if ! command -v sha256sum >/dev/null 2>&1; then
            warn "sha256sum is required to verify ${ASSET_NAME} — aborting!"
            exit 1
        fi
        if ! _fetch "${RELEASE_BASE}/SHA256SUMS.txt" "$TMP_DIR/SHA256SUMS.txt"; then
            warn "Could not download SHA256SUMS.txt for ${ASSET_NAME} — aborting!"
            exit 1
        fi
        EXPECTED="$(awk -v f="$ASSET_NAME" '{sub(/\r$/, "")} $2 == f || $2 == "*"f {print tolower($1); exit}' "$TMP_DIR/SHA256SUMS.txt")"
        if [[ ! "$EXPECTED" =~ ^[0-9a-f]{64}$ ]]; then
            warn "SHA256SUMS.txt is missing a valid checksum for ${ASSET_NAME} — aborting!"
            exit 1
        fi
        ACTUAL="$(sha256sum "$TMP_DIR/${ASSET_NAME}" | awk '{print tolower($1)}')"
        if [[ "$EXPECTED" != "$ACTUAL" ]]; then
            warn "SHA-256 mismatch for ${ASSET_NAME} (expected ${EXPECTED:0:12}..., got ${ACTUAL:0:12}...) — aborting!"
            exit 1
        fi
        log "Verified SHA-256 checksum."
        mkdir -p "$TMP_DIR/extracted"
        if tar --no-same-owner -xzf "$TMP_DIR/${ASSET_NAME}" -C "$TMP_DIR/extracted" 2>/dev/null; then
            CAND="$(find "$TMP_DIR/extracted" -maxdepth 3 -type f -name 'entity-tracker-hud' 2>/dev/null | head -n 1 || true)"
            if [[ -n "$CAND" ]] && _is_elf_binary "$CAND"; then
                BUILT_BIN="$CAND"
                log "Downloaded prebuilt native Rust binary (zero compiler needed!)."
            else
                warn "Latest GitHub Release does not contain the Native Rust binary yet — building from source..."
            fi
        fi
    else
        warn "Could not reach prebuilt release archive — building from source..."
    fi
fi

# 3. Source build fallback (minimal rustup, zero C GUI/Wayland/X11 system libs needed)
if [[ -z "$BUILT_BIN" ]]; then
    if [[ -f "$HOME/.cargo/env" ]]; then
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi
    export PATH="$HOME/.cargo/bin:$BIN_DIR:$PATH"

    if ! command -v git >/dev/null 2>&1; then
        warn "git is required for source fallback. Install git first (e.g. 'sudo pacman -S git' or 'sudo apt install git')."
        exit 1
    fi
    if ! command -v cargo >/dev/null 2>&1; then
        log "Rust toolchain not found — installing minimal rustup into ~/.cargo ..."
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
        # shellcheck disable=SC1091
        source "$HOME/.cargo/env"
    fi

    RUST_DIR=""
    if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/../rust/Cargo.toml" ]]; then
        RUST_DIR="$(cd "$SCRIPT_DIR/../rust" && pwd)"
    elif [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/Cargo.toml" ]]; then
        RUST_DIR="$SCRIPT_DIR"
    else
        mkdir -p "$(dirname "$SRC_DIR")"
        USE_BRANCH="$BRANCH"
        if [[ -d "$SRC_DIR/.git" ]]; then
            log "Updating source checkout ($USE_BRANCH) in $SRC_DIR ..."
            git -C "$SRC_DIR" fetch origin "$USE_BRANCH" --depth 1 || {
                USE_BRANCH="rust-v2"
                git -C "$SRC_DIR" fetch origin "$USE_BRANCH" --depth 1
            }
            git -C "$SRC_DIR" checkout -B "$USE_BRANCH" "origin/$USE_BRANCH"
        else
            log "Cloning $REPO_URL ($USE_BRANCH) into $SRC_DIR ..."
            rm -rf "$SRC_DIR"
            git clone --depth 1 --branch "$USE_BRANCH" "$REPO_URL" "$SRC_DIR"
        fi
        if [[ ! -f "$SRC_DIR/rust/Cargo.toml" && "$USE_BRANCH" != "rust-v2" ]]; then
            log "Rust workspace not on '$USE_BRANCH' yet — switching to 'rust-v2' ..."
            git -C "$SRC_DIR" fetch origin rust-v2 --depth 1
            git -C "$SRC_DIR" checkout -B rust-v2 origin/rust-v2
        fi
        RUST_DIR="$SRC_DIR/rust"
    fi

    log "Compiling stripped native Rust HUD (zero GTK/Python/X11/Wayland C deps) ..."
    cargo build --manifest-path "$RUST_DIR/Cargo.toml" --release -p et-hud
    BUILT_BIN="$RUST_DIR/target/release/entity-tracker-hud"
    if [[ ! -x "$BUILT_BIN" ]]; then
        warn "Build finished but binary not found at $BUILT_BIN"
        exit 1
    fi
fi

# 4. Atomically install single binary into ~/.local/bin (preserves all user configs & upload hooks)
mkdir -p "$BIN_DIR"
LOCK_FILE="${XDG_RUNTIME_DIR:-/tmp}/entity-tracker-hud.lock"
if [[ -f "$LOCK_FILE" ]]; then
    OLD_PID="$(tr -dc '0-9' < "$LOCK_FILE" || true)"
    if [[ -n "$OLD_PID" ]] && kill -0 "$OLD_PID" 2>/dev/null; then
        log "Stopping running entity-tracker-hud instance (PID $OLD_PID) before replacing binary..."
        kill -TERM "$OLD_PID" 2>/dev/null || true
        sleep 0.4
    fi
fi
if pgrep -x 'entity-tracker-' >/dev/null 2>&1; then
    pkill -x 'entity-tracker-' || true
    sleep 0.3
fi
install -m 755 "$BUILT_BIN" "$BIN_PATH.new"
mv -f "$BIN_PATH.new" "$BIN_PATH"
ln -sf "$BIN_PATH" "$LEGACY_BIN"
SIZE_HR="$(ls -lh "$BIN_PATH" | awk '{print $5}')"
log "Installed single standalone binary ($SIZE_HR): $BIN_PATH"

# 5. Create Start Menu .desktop entry + Clairvoyance SVG icon & refresh caches
log "Installing Start Menu entry & Clairvoyance icon..."
"$BIN_PATH" --install-desktop

if [[ "$SETUP_INPUT" -eq 1 ]]; then
    log "Requesting passive /dev/input read-access udev rule..."
    "$BIN_PATH" --setup-input || warn "Input udev setup skipped — you can click 'Grant input access' inside Settings anytime."
fi

# 6. Health check
echo ""
"$BIN_PATH" --doctor || true
echo ""

if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    warn "$BIN_DIR is not in your shell PATH yet. Add: export PATH=\"\$HOME/.local/bin:\$PATH\""
fi

log "Done! Launch 'Entity Tracker HUD' from your Start Menu or run: entity-tracker-hud"
log "Press F8 anytime for Settings · F5 Map Picker · F7 Highlight Bookmark · System Tray to toggle or quit."

if [[ "$RUN_DEMO" -eq 1 ]]; then
    exec "$BIN_PATH" --demo --moonwalk --map --stats --chase --recording
fi
