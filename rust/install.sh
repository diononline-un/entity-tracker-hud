#!/usr/bin/env bash
set -euo pipefail

# Entity Tracker HUD v2 (Native Rust) — Zero-Dependency Linux Installer
# Works both locally (`./rust/install.sh`) and via curl:
#   curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/rust-v2/rust/install.sh | bash
#
# Zero GTK4 / Python / Cairo / Pango / Wayland-C / X11-C runtime dependencies.

if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && "${SUDO_USER}" != "root" ]]; then
    echo "[entity-tracker-hud] Detected sudo — re-running as '${SUDO_USER}' so binary & desktop entry install into your home directory."
    exec sudo -u "$SUDO_USER" -H bash "$0" "$@"
fi

REPO_URL="${ET_HUD_REPO:-https://github.com/diononline-un/entity-tracker-hud.git}"
BRANCH="${ET_HUD_BRANCH:-rust-v2}"
SRC_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/entity-tracker-hud-rust-src"
BIN_DIR="$HOME/.local/bin"
BIN_PATH="$BIN_DIR/entity-tracker-hud"
SETUP_INPUT=0
RUN_DEMO=0

for arg in "$@"; do
    case "$arg" in
        --setup-input) SETUP_INPUT=1 ;;
        --demo) RUN_DEMO=1 ;;
        --branch=*) BRANCH="${arg#--branch=}" ;;
        -h|--help)
            cat <<EOF
Entity Tracker HUD (Native Rust) Installer

Usage:
  curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/rust-v2/rust/install.sh | bash
  ./rust/install.sh [--setup-input] [--demo] [--branch=rust-v2]

Options:
  --setup-input    Also install passive Linux udev read-access rule for keyboard/mouse/controller
  --demo           Launch a quick demo preview after installation
  --branch=<name>  Git branch to build from (default: rust-v2)
EOF
            exit 0
            ;;
    esac
done

log()  { printf '\033[1;31m[entity-tracker-hud]\033[0m %s\n' "$*"; }
warn() { printf '\033[1;33m[entity-tracker-hud]\033[0m %s\n' "$*" >&2; }

# 1. Locate or bootstrap Rust toolchain (minimal profile, zero system GUI libs needed)
if [[ -f "$HOME/.cargo/env" ]]; then
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
fi
export PATH="$HOME/.cargo/bin:$BIN_DIR:$PATH"

if ! command -v git >/dev/null 2>&1; then
    warn "git is required. Install git first (e.g. 'sudo pacman -S git' or 'sudo apt install git')."
    exit 1
fi

if ! command -v cargo >/dev/null 2>&1; then
    log "Rust toolchain not found — installing minimal rustup into ~/.cargo ..."
    curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    # shellcheck disable=SC1091
    source "$HOME/.cargo/env"
fi

# 2. Detect if running inside a local checkout or clone/update SRC_DIR
SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi

if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/Cargo.toml" ]]; then
    RUST_DIR="$SCRIPT_DIR"
    log "Building from local workspace: $RUST_DIR"
else
    mkdir -p "$(dirname "$SRC_DIR")"
    if [[ -d "$SRC_DIR/.git" ]]; then
        log "Updating source checkout ($BRANCH) in $SRC_DIR ..."
        git -C "$SRC_DIR" fetch origin "$BRANCH" --depth 1
        git -C "$SRC_DIR" checkout -B "$BRANCH" "origin/$BRANCH"
    else
        log "Cloning $REPO_URL ($BRANCH) into $SRC_DIR ..."
        rm -rf "$SRC_DIR"
        git clone --depth 1 --branch "$BRANCH" "$REPO_URL" "$SRC_DIR"
    fi
    RUST_DIR="$SRC_DIR/rust"
fi

# 3. Compile stripped native Rust binary (zero C GUI/Wayland/X11 deps!)
log "Compiling native Rust HUD (release, stripped) ..."
cargo build --manifest-path "$RUST_DIR/Cargo.toml" --release -p et-hud

BUILT_BIN="$RUST_DIR/target/release/entity-tracker-hud"
if [[ ! -x "$BUILT_BIN" ]]; then
    warn "Build finished but binary not found at $BUILT_BIN"
    exit 1
fi

# 4. Install single standalone binary into ~/.local/bin
mkdir -p "$BIN_DIR"
if pgrep -x entity-tracker-hud >/dev/null 2>&1; then
    log "Stopping running entity-tracker-hud instance before replacing binary ..."
    pkill -x entity-tracker-hud || true
    sleep 0.3
fi
install -m 755 "$BUILT_BIN" "$BIN_PATH"
SIZE_HR="$(ls -lh "$BIN_PATH" | awk '{print $5}')"
log "Installed single standalone binary ($SIZE_HR): $BIN_PATH"

# 5. Create Start Menu .desktop entry + Clairvoyance SVG icon
log "Installing Start Menu entry & Clairvoyance icon ..."
"$BIN_PATH" --install-desktop

if [[ "$SETUP_INPUT" -eq 1 ]]; then
    log "Requesting passive /dev/input read-access udev rule ..."
    "$BIN_PATH" --setup-input || warn "Input udev setup skipped — you can click 'Grant input access' inside Settings anytime."
fi

# 6. Health check
echo ""
"$BIN_PATH" --doctor || true
echo ""

if [[ ":$PATH:" != *":$BIN_DIR:"* ]]; then
    warn "$BIN_DIR is not in your shell PATH yet. Add: export PATH=\"\$HOME/.local/bin:\$PATH\""
fi

log "Done! Start with: entity-tracker-hud   (or test with: entity-tracker-hud --demo --moonwalk --map --stats)"
log "Press F8 anytime to toggle Settings (or F5 Map Picker · F7 Highlight Bookmark)."

if [[ "$RUN_DEMO" -eq 1 ]]; then
    exec "$BIN_PATH" --demo --moonwalk --map --stats --chase --recording
fi
