#!/usr/bin/env bash
# Entity Tracker HUD (Native Rust) — Convenience wrapper forwarding to scripts/install-linux.sh
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/rust-v2/rust/install.sh | bash
set -euo pipefail

SCRIPT_DIR=""
if [[ -n "${BASH_SOURCE[0]:-}" && -f "${BASH_SOURCE[0]}" ]]; then
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
fi

if [[ -n "$SCRIPT_DIR" && -f "$SCRIPT_DIR/../scripts/install-linux.sh" ]]; then
    exec bash "$SCRIPT_DIR/../scripts/install-linux.sh" "$@"
fi

BRANCH="${ET_HUD_BRANCH:-rust-v2}"
URL="https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/${BRANCH}/scripts/install-linux.sh"
if command -v curl >/dev/null 2>&1; then
    exec bash <(curl -fsSL "$URL") "$@"
elif command -v wget >/dev/null 2>&1; then
    exec bash <(wget -qO- "$URL") "$@"
else
    echo "[entity-tracker-hud] ERROR: curl or wget is required." >&2
    exit 1
fi
