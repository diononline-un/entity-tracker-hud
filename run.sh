#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")" && pwd)"
cd "$ROOT"

LOCAL_LIB="$HOME/.local/opt/gtk4-layer-shell"
LAYER_LIB=""
if ldconfig -p 2>/dev/null | grep -q 'libgtk4-layer-shell\.so'; then
    LAYER_LIB="$(ldconfig -p 2>/dev/null | awk '/libgtk4-layer-shell\.so(\.0)?[[:space:]]/ { print $NF; exit }')"
elif [[ -d "$LOCAL_LIB/usr/lib" ]]; then
    export LD_LIBRARY_PATH="$LOCAL_LIB/usr/lib${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}"
    export GI_TYPELIB_PATH="$LOCAL_LIB/usr/lib/girepository-1.0${GI_TYPELIB_PATH:+:$GI_TYPELIB_PATH}"
    for cand in "$LOCAL_LIB/usr/lib/libgtk4-layer-shell.so.0" "$LOCAL_LIB/usr/lib/libgtk4-layer-shell.so"; do
        if [[ -f "$cand" ]]; then
            LAYER_LIB="$cand"
            break
        fi
    done
fi

if [[ -n "$LAYER_LIB" && -f "$LAYER_LIB" && -n "${WAYLAND_DISPLAY:-}" ]]; then
    case ":${LD_PRELOAD:-}:" in
        *":$LAYER_LIB:"*) ;;
        *) export LD_PRELOAD="$LAYER_LIB${LD_PRELOAD:+:$LD_PRELOAD}" ;;
    esac
fi

_py_ok() {
    local py="$1"
    [[ -n "$py" && -x "$py" ]] || return 1
    "$py" -c "import cairo, evdev, gi; gi.require_version('Gtk', '4.0')" >/dev/null 2>&1
}

PYTHON_BIN=""
if [[ -f "$ROOT/.python-exec" ]]; then
    SAVED_PY="$(head -n 1 "$ROOT/.python-exec" | tr -d '\r\n')"
    if _py_ok "$SAVED_PY"; then
        PYTHON_BIN="$SAVED_PY"
    fi
fi

if [[ -z "$PYTHON_BIN" ]]; then
    for cand in "$ROOT/.venv/bin/python3" "/usr/bin/python3" "$(command -v python3 2>/dev/null || true)"; do
        if _py_ok "$cand"; then
            PYTHON_BIN="$cand"
            break
        fi
    done
fi

if [[ -z "$PYTHON_BIN" ]]; then
    # Fallback even for --install-desktop or --version when GTK4 is not yet ready
    if [[ -x "/usr/bin/python3" ]]; then
        PYTHON_BIN="/usr/bin/python3"
    else
        PYTHON_BIN="$(command -v python3)"
    fi
fi

exec "$PYTHON_BIN" -m dbd_overlay "$@"
