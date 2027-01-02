#!/usr/bin/env bash
set -euo pipefail

# If accidentally invoked with `sudo ./install.sh`, re-exec as the real desktop user
# so ~/.local/share/applications and ~/.config are never written into /root.
if [[ "${EUID:-$(id -u)}" -eq 0 && -n "${SUDO_USER:-}" && "${SUDO_USER}" != "root" ]]; then
    echo "[entity-tracker-hud] Detected sudo — re-running as user '${SUDO_USER}' so your Start Menu entry goes into your home directory."
    exec sudo -u "$SUDO_USER" -H bash "$0" "$@"
fi

ROOT="$(cd "$(dirname "$0")" && pwd)"
BIN="$HOME/.local/bin/entity-tracker-hud"
LEGACY_BIN="$HOME/.local/bin/dbd-input-overlay"
APPS_DIR="$HOME/.local/share/applications"
DESKTOP="$APPS_DIR/entity-tracker-hud.desktop"
LEGACY_DESKTOP="$APPS_DIR/dbd-input-overlay.desktop"
HICOLOR_ROOT="$HOME/.local/share/icons/hicolor"
ICON_SVG_DIR="$HICOLOR_ROOT/scalable/apps"
ICON_PNG_DIR="$HICOLOR_ROOT/256x256/apps"
PIXMAPS_DIR="$HOME/.local/share/pixmaps"
CFG_NEW="$HOME/.config/entity-tracker-hud"
CFG_OLD="$HOME/.config/dbd-input-overlay"
SYSTEMD_DIR="$HOME/.config/systemd/user"

MODE="install"
SKIP_DEPS=0

for arg in "$@"; do
    case "$arg" in
        --repair-entry|--desktop-only)
            MODE="repair-entry"
            SKIP_DEPS=1
            ;;
        --setup-input)
            MODE="setup-input"
            SKIP_DEPS=1
            ;;
        --check)
            MODE="check"
            SKIP_DEPS=1
            ;;
        --no-deps)
            SKIP_DEPS=1
            ;;
        -h|--help)
            cat <<EOF
Usage: ./install.sh [OPTIONS]

Options:
  (default)         Self-healing dependency check/install, input udev rule, desktop entry & cache refresh
  --setup-input     Install passive udev uaccess rule for immediate keyboard, mouse & controller access
  --repair-entry    Only create/repair Start Menu .desktop entry, icons & caches (no sudo)
  --check           Verify dependencies, input access, and Start Menu entry without changing packages
  --no-deps         Skip system package installation; still configures Python & Start Menu entry
EOF
            exit 0
            ;;
    esac
done

_log()  { printf '[entity-tracker-hud] %s\n' "$*"; }
_warn() { printf '[entity-tracker-hud] WARNING: %s\n' "$*" >&2; }

_py_has_core() {
    local py="$1"
    [[ -n "$py" && -x "$py" ]] || return 1
    "$py" -c "import cairo, evdev, gi; gi.require_version('Gtk', '4.0')" >/dev/null 2>&1
}

_py_has_gtk4() {
    local py="$1"
    [[ -n "$py" && -x "$py" ]] || return 1
    "$py" -c "import gi; gi.require_version('Gtk', '4.0'); from gi.repository import Gtk" >/dev/null 2>&1
}

_find_working_python() {
    local cand
    for cand in \
        "$ROOT/.venv/bin/python3" \
        "/usr/bin/python3" \
        "$(command -v python3 2>/dev/null || true)" \
        "/usr/local/bin/python3"
    do
        if _py_has_core "$cand"; then
            echo "$cand"
            return 0
        fi
    done
    return 1
}

_find_gtk_python() {
    local cand
    for cand in "/usr/bin/python3" "$(command -v python3 2>/dev/null || true)" "/usr/local/bin/python3"; do
        if _py_has_gtk4 "$cand"; then
            echo "$cand"
            return 0
        fi
    done
    return 1
}

_run_as_root() {
    if [[ "${EUID:-$(id -u)}" -eq 0 ]]; then
        "$@"
    elif command -v sudo >/dev/null 2>&1; then
        sudo "$@"
    elif command -v doas >/dev/null 2>&1; then
        doas "$@"
    else
        return 1
    fi
}

_aur_helper() {
    if command -v paru >/dev/null 2>&1; then
        echo "paru"
    elif command -v yay >/dev/null 2>&1; then
        echo "yay"
    else
        echo ""
    fi
}

_install_pacman_pkg_list() {
    # Install required packages cleanly; fall back to DB sync (-Sy) + individual install + AUR helper
    local required_pkgs=("$@")
    if _run_as_root pacman -S --needed --noconfirm "${required_pkgs[@]}" >/dev/null 2>&1; then
        return 0
    fi
    _warn "Batch pacman install failed (possibly stale package DB or partial mirror). Retrying with DB sync & per-package fallback..."
    _run_as_root pacman -Sy --noconfirm >/dev/null 2>&1 || true
    local pkg aur
    aur="$(_aur_helper)"
    for pkg in "${required_pkgs[@]}"; do
        if pacman -Qi "$pkg" >/dev/null 2>&1; then
            continue
        fi
        if _run_as_root pacman -S --needed --noconfirm "$pkg" >/dev/null 2>&1; then
            continue
        fi
        if [[ -n "$aur" ]]; then
            "$aur" -S --needed --noconfirm "$pkg" >/dev/null 2>&1 || _warn "Could not install package '$pkg' via pacman or $aur (will try Python fallback if applicable)."
        else
            _warn "Could not install package '$pkg' via pacman (will try fallback)."
        fi
    done
}

_install_pacman_optional() {
    local pkg aur
    aur="$(_aur_helper)"
    for pkg in "$@"; do
        if pacman -Qi "$pkg" >/dev/null 2>&1; then
            continue
        fi
        if _run_as_root pacman -S --needed --noconfirm "$pkg" >/dev/null 2>&1; then
            continue
        fi
        if [[ -n "$aur" ]]; then
            "$aur" -S --needed --noconfirm "$pkg" >/dev/null 2>&1 || true
        fi
    done
}

_install_apt_packages() {
    _run_as_root apt-get update -qq || true
    local core_pkgs=(gir1.2-gtk-4.0 python3-gi python3-gi-cairo python3-cairo python3-evdev)
    if ! _run_as_root apt-get install -y "${core_pkgs[@]}"; then
        local pkg
        for pkg in "${core_pkgs[@]}"; do
            _run_as_root apt-get install -y "$pkg" || _warn "apt-get could not install '$pkg' (trying fallback)."
        done
    fi
    local opt_pkgs=(
        libgtk4-layer-shell0
        gir1.2-gtk4layershell-1.0
        tesseract-ocr
        tesseract-ocr-eng
        tesseract-ocr-deu
        grim
        pulseaudio-utils
        xdotool
        libsecret-1-0
        desktop-file-utils
        hicolor-icon-theme
        python3-pil
        git
    )
    if ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 && ! command -v kwalletd5 >/dev/null 2>&1; then
        opt_pkgs+=(gnome-keyring)
    fi
    local pkg
    for pkg in "${opt_pkgs[@]}"; do
        _run_as_root apt-get install -y "$pkg" >/dev/null 2>&1 || true
    done
}

_install_dnf_packages() {
    local core_pkgs=(gtk4 python3-gobject python3-cairo python3-evdev)
    if ! _run_as_root dnf install -y "${core_pkgs[@]}"; then
        local pkg
        for pkg in "${core_pkgs[@]}"; do
            _run_as_root dnf install -y "$pkg" || _warn "dnf could not install '$pkg' (trying fallback)."
        done
    fi
    local opt_pkgs=(
        gtk4-layer-shell
        tesseract
        tesseract-langpack-eng
        tesseract-langpack-deu
        grim
        pulseaudio-utils
        xdotool
        libsecret
        desktop-file-utils
        hicolor-icon-theme
        python3-pillow
        git
    )
    if ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 && ! command -v kwalletd5 >/dev/null 2>&1; then
        opt_pkgs+=(gnome-keyring)
    fi
    local pkg
    for pkg in "${opt_pkgs[@]}"; do
        _run_as_root dnf install -y "$pkg" >/dev/null 2>&1 || true
    done
}

_install_zypper_packages() {
    local core_pkgs=(gtk4 typelib-1_0-Gtk-4_0 python3-gobject python3-gobject-cairo python3-cairo python3-evdev)
    local pkg
    for pkg in "${core_pkgs[@]}"; do
        _run_as_root zypper --non-interactive install -y "$pkg" || _warn "zypper could not install '$pkg' (trying fallback)."
    done
    local opt_pkgs=(
        gtk4-layer-shell
        typelib-1_0-Gtk4LayerShell-1_0
        tesseract-ocr
        tesseract-ocr-traineddata-english
        tesseract-ocr-traineddata-german
        grim
        pulseaudio-utils
        xdotool
        libsecret-1-0
        desktop-file-utils
        hicolor-icon-theme
        python3-Pillow
        git
    )
    if ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 && ! command -v kwalletd5 >/dev/null 2>&1; then
        opt_pkgs+=(gnome-keyring)
    fi
    for pkg in "${opt_pkgs[@]}"; do
        _run_as_root zypper --non-interactive install -y "$pkg" >/dev/null 2>&1 || true
    done
}

_ensure_system_deps() {
    if command -v pacman >/dev/null 2>&1; then
        _log "Installing/verifying Arch / CachyOS packages via pacman..."
        _install_pacman_pkg_list gtk4 python-gobject python-cairo python-evdev
        _log "Installing optional Wayland layer-shell, audio, OCR (EN+DE) & desktop tools..."
        local pacman_opt=(
            gtk4-layer-shell
            grim
            libpulse
            xdotool
            tesseract
            tesseract-data-eng
            tesseract-data-deu
            libsecret
            desktop-file-utils
            hicolor-icon-theme
            python-pillow
            git
        )
        if ! command -v gnome-keyring-daemon >/dev/null 2>&1 && ! command -v kwalletd6 >/dev/null 2>&1 && ! command -v kwalletd5 >/dev/null 2>&1; then
            pacman_opt+=(gnome-keyring)
        fi
        _install_pacman_optional "${pacman_opt[@]}"
    elif command -v apt-get >/dev/null 2>&1; then
        _log "Installing/verifying Debian / Ubuntu packages via apt-get..."
        _install_apt_packages
    elif command -v dnf >/dev/null 2>&1; then
        _log "Installing/verifying Fedora packages via dnf..."
        _install_dnf_packages
    elif command -v zypper >/dev/null 2>&1; then
        _log "Installing/verifying openSUSE packages via zypper..."
        _install_zypper_packages
    else
        _warn "Unsupported package manager. Ensure GTK4, PyGObject, pycairo, python-evdev, and optional gtk4-layer-shell/tesseract/grim are installed."
    fi
}

_self_heal_python_venv() {
    # Fallback: if system Python has GTK4 (gi) but is missing evdev or pycairo,
    # create a --system-site-packages venv and pip-install only the missing modules.
    local base_py
    base_py="$(_find_gtk_python || true)"
    if [[ -z "$base_py" ]]; then
        return 1
    fi
    _log "Self-healing Python fallback: creating $ROOT/.venv (--system-site-packages) using $base_py..."
    "$base_py" -m venv --system-site-packages "$ROOT/.venv" >/dev/null 2>&1 || return 1
    local venv_py="$ROOT/.venv/bin/python3"
    local missing=()
    "$venv_py" -c "import evdev" >/dev/null 2>&1 || missing+=(evdev)
    "$venv_py" -c "import cairo" >/dev/null 2>&1 || missing+=(pycairo)
    if [[ "${#missing[@]}" -gt 0 ]]; then
        "$venv_py" -m pip install --quiet --upgrade "${missing[@]}" || return 1
    fi
    _py_has_core "$venv_py"
}

_install_desktop_and_files() {
    chmod +x \
        "$ROOT/run.sh" \
        "$ROOT/install.sh" \
        "$ROOT/scripts/dbd-post-save.sh" \
        "$ROOT/scripts/dbd-upload-worker.sh" \
        "$ROOT/scripts/dbd-audio-inspect.py" \
        "$ROOT/scripts/setup-gdrive-wizard.sh" 2>/dev/null || true

    if [[ -f "$ROOT/scripts/install-linux.sh" ]]; then
        chmod +x "$ROOT/scripts/install-linux.sh" 2>/dev/null || true
    fi

    mkdir -p \
        "$(dirname "$BIN")" \
        "$APPS_DIR" \
        "$ICON_SVG_DIR" \
        "$ICON_PNG_DIR" \
        "$PIXMAPS_DIR" \
        "$CFG_NEW" \
        "$SYSTEMD_DIR" \
        "$HOME/Videos/DBD/recording" \
        "$HOME/Videos/DBD/queue"

    # Non-destructively migrate legacy ~/.config/dbd-input-overlay settings & upload.env
    if [[ -d "$CFG_OLD" ]]; then
        local fname
        for fname in config.toml upload.env; do
            if [[ -f "$CFG_OLD/$fname" && ! -f "$CFG_NEW/$fname" ]]; then
                cp -p "$CFG_OLD/$fname" "$CFG_NEW/$fname"
            fi
        done
    fi

    # Ensure hicolor index.theme exists so KDE/Noctalia/GNOME resolve custom user icons
    if [[ ! -f "$HICOLOR_ROOT/index.theme" ]]; then
        local sys_theme
        for sys_theme in /usr/share/icons/hicolor/index.theme /usr/local/share/icons/hicolor/index.theme; do
            if [[ -f "$sys_theme" ]]; then
                cp -f "$sys_theme" "$HICOLOR_ROOT/index.theme" 2>/dev/null || true
                break
            fi
        done
    fi

    if [[ -f "$ROOT/dbd_overlay/data/logo.svg" ]]; then
        cp -f "$ROOT/dbd_overlay/data/logo.svg" "$ICON_SVG_DIR/entity-tracker-hud.svg"
        cp -f "$ROOT/dbd_overlay/data/logo.svg" "$PIXMAPS_DIR/entity-tracker-hud.svg"
    fi
    if [[ -f "$ROOT/docs/logo.png" ]]; then
        cp -f "$ROOT/docs/logo.png" "$ICON_PNG_DIR/entity-tracker-hud.png"
        cp -f "$ROOT/docs/logo.png" "$PIXMAPS_DIR/entity-tracker-hud.png"
    fi

    cat > "$BIN" <<EOF
#!/usr/bin/env bash
exec "$ROOT/run.sh" "\$@"
EOF
    chmod +x "$BIN"

    cat > "$LEGACY_BIN" <<EOF
#!/usr/bin/env bash
exec "$ROOT/run.sh" "\$@"
EOF
    chmod +x "$LEGACY_BIN"

    local icon_value="entity-tracker-hud"
    if [[ -f "$ICON_SVG_DIR/entity-tracker-hud.svg" ]]; then
        icon_value="$ICON_SVG_DIR/entity-tracker-hud.svg"
    fi

    rm -f "$LEGACY_DESKTOP"
    cat > "$DESKTOP" <<EOF
[Desktop Entry]
Version=1.0
Type=Application
Name=Entity Tracker HUD
GenericName=Dead by Daylight Overlay
Comment=Click-through Dead by Daylight HUD, Callout Maps, Chase Timer & Auto-Recorder
Exec="$BIN"
TryExec=$BIN
Icon=$icon_value
StartupWMClass=io.github.entitytracker.EntityTrackerHud
StartupNotify=true
Terminal=false
NoDisplay=false
Categories=Game;Utility;
Keywords=dbd;dead by daylight;overlay;hud;callout;map;entity tracker;
Actions=Stop;

[Desktop Action Stop]
Name=Quit Entity Tracker HUD
Exec=pkill -f "python[0-9.]* -m dbd_overlay"
EOF
    chmod 644 "$DESKTOP"

    if command -v desktop-file-validate >/dev/null 2>&1; then
        desktop-file-validate "$DESKTOP" >/dev/null 2>&1 || _warn "desktop-file-validate reported a warning on $DESKTOP"
    fi

    # Refresh Start Menu & icon caches across KDE Plasma 6 (CachyOS / Noctalia), GNOME, Rofi, Fuzzel
    if command -v update-desktop-database >/dev/null 2>&1; then
        update-desktop-database "$APPS_DIR" >/dev/null 2>&1 || true
    fi
    if command -v gtk-update-icon-cache >/dev/null 2>&1; then
        gtk-update-icon-cache -q -f -t "$HICOLOR_ROOT" >/dev/null 2>&1 || true
    fi
    if command -v kbuildsycoca6 >/dev/null 2>&1; then
        kbuildsycoca6 --noincremental >/dev/null 2>&1 || true
    elif command -v kbuildsycoca5 >/dev/null 2>&1; then
        kbuildsycoca5 --noincremental >/dev/null 2>&1 || true
    fi

    cat > "$SYSTEMD_DIR/dbd-drive-upload.service" <<EOF
[Unit]
Description=Upload queued DBD match recordings to Google Drive and delete after MD5 check
After=network-online.target

[Service]
Type=oneshot
ExecStart=$ROOT/scripts/dbd-upload-worker.sh
Nice=10
IOSchedulingClass=idle
EOF

    cat > "$SYSTEMD_DIR/dbd-drive-upload.path" <<EOF
[Unit]
Description=Watch DBD recording queue for finished matches

[Path]
DirectoryNotEmpty=%h/Videos/DBD/queue
MakeDirectory=true

[Install]
WantedBy=default.target
EOF

    cat > "$SYSTEMD_DIR/dbd-drive-upload.timer" <<EOF
[Unit]
Description=Retry queued DBD Google Drive uploads every 10 minutes

[Timer]
OnBootSec=2min
OnUnitActiveSec=10min

[Install]
WantedBy=timers.target
EOF

    systemctl --user daemon-reload >/dev/null 2>&1 || true
    systemctl --user enable --now dbd-drive-upload.path dbd-drive-upload.timer >/dev/null 2>&1 || true
}

UDEV_RULE_PATH="/etc/udev/rules.d/99-entity-tracker-hud-input.rules"

_has_input_access() {
    local dev
    for dev in /dev/input/event*; do
        [[ -e "$dev" ]] || return 0
        if [[ -r "$dev" ]]; then
            return 0
        fi
    done
    return 1
}

_setup_input_udev_rule() {
    local tmp
    tmp="$(mktemp /tmp/entity-tracker-hud-udev.XXXXXX.rules)"
    cat > "$tmp" <<'EOF'
# Entity Tracker HUD — passive read-only desktop seat access for keyboard, mouse, and controllers
KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_KEYBOARD}=="1", TAG+="uaccess"
KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_MOUSE}=="1", TAG+="uaccess"
KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_KEY}=="1", TAG+="uaccess"
KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_JOYSTICK}=="1", TAG+="uaccess"
EOF
    chmod 644 "$tmp"
    local rc=0
    if _run_as_root sh -c 'install -m 644 "$1" "$2" && udevadm control --reload-rules && udevadm trigger --subsystem-match=input --action=change' _ "$tmp" "$UDEV_RULE_PATH"; then
        rc=0
    else
        rc=1
    fi
    rm -f "$tmp"
    return "$rc"
}

# ── Main flow ────────────────────────────────────────────────────────────────

if [[ "$MODE" == "setup-input" ]]; then
    if _setup_input_udev_rule; then
        _log "Installed passive input udev rule: $UDEV_RULE_PATH"
        if _has_input_access; then
            _log "OK: /dev/input/event* is readable right now (no logout or reboot needed)."
            exit 0
        fi
        _warn "Rule installed, but /dev/input/event* is still unreadable in this session."
        _warn "Run: sudo usermod -aG input \"\$USER\" (then log out & back in once)."
        exit 1
    else
        _warn "Could not install udev rule automatically."
        exit 1
    fi
fi

if [[ "$MODE" == "check" ]]; then
    PY_OK="$(_find_working_python || true)"
    STATUS=0
    if [[ -n "$PY_OK" ]]; then
        _log "OK: Python + GTK4 + Cairo + evdev -> $PY_OK"
    else
        _warn "MISSING: Python GTK4/Cairo/evdev stack"
        STATUS=1
    fi
    if [[ -f "$DESKTOP" && -x "$BIN" ]]; then
        _log "OK: Desktop entry -> $DESKTOP"
    else
        _warn "MISSING: Start Menu desktop entry ($DESKTOP)"
        STATUS=1
    fi
    if _has_input_access; then
        _log "OK: Passive input access (/dev/input/event* readable)"
    else
        _warn "BLOCKED: /dev/input/event* is not readable — run '$ROOT/install.sh --setup-input' or click 'Grant input access' in Settings"
        STATUS=1
    fi
    if ldconfig -p 2>/dev/null | grep -q 'libgtk4-layer-shell\.so' || [[ -d "$HOME/.local/opt/gtk4-layer-shell/usr/lib" ]]; then
        _log "OK: gtk4-layer-shell available"
    else
        _warn "OPTIONAL: gtk4-layer-shell not detected (will use GTK4/X11 fallback on Wayland)"
    fi
    if command -v tesseract >/dev/null 2>&1; then
        _log "OK: tesseract OCR -> $(command -v tesseract)"
    else
        _warn "OPTIONAL: tesseract not installed (needed for automatic map banner OCR)"
    fi
    exit "$STATUS"
fi

if [[ "$MODE" == "repair-entry" ]]; then
    PY_FOUND="$(_find_working_python || true)"
    if [[ -n "$PY_FOUND" ]]; then
        printf '%s\n' "$PY_FOUND" > "$ROOT/.python-exec"
    fi
    _install_desktop_and_files
    _log "Start Menu entry repaired:"
    _log "  Launcher: $DESKTOP"
    _log "  Binary:   $BIN"
    exit 0
fi

# Full self-healing install:
WORKING_PY="$(_find_working_python || true)"

if [[ -z "$WORKING_PY" && "$SKIP_DEPS" -eq 0 ]]; then
    _ensure_system_deps
    WORKING_PY="$(_find_working_python || true)"
fi

if [[ -z "$WORKING_PY" ]]; then
    if _self_heal_python_venv; then
        WORKING_PY="$ROOT/.venv/bin/python3"
    fi
fi

# Even if system packages were already present, verify optional OCR/Wayland/audio packages on full install
if [[ -n "$WORKING_PY" && "$SKIP_DEPS" -eq 0 ]]; then
    if ! command -v tesseract >/dev/null 2>&1 || ! command -v pactl >/dev/null 2>&1 || ! ldconfig -p 2>/dev/null | grep -q 'libgtk4-layer-shell\.so'; then
        _ensure_system_deps || true
    fi
fi

if [[ -n "$WORKING_PY" ]]; then
    printf '%s\n' "$WORKING_PY" > "$ROOT/.python-exec"
fi

# ALWAYS install desktop entry, icons & caches so the app appears in Start Menu
_install_desktop_and_files

if [[ -z "$WORKING_PY" ]]; then
    _warn "Core Python/GTK4 dependencies could not be verified automatically."
    _warn "Your Start Menu entry was still created at: $DESKTOP"
    _warn "Install GTK4 + PyGObject + pycairo + python-evdev via your distro package manager, then re-run: $ROOT/install.sh --check"
    exit 1
fi

if ! ldconfig -p 2>/dev/null | grep -q 'libgtk4-layer-shell\.so' && [[ ! -d "$HOME/.local/opt/gtk4-layer-shell/usr/lib" ]]; then
    _warn "gtk4-layer-shell was not detected — Wayland compositors will fall back to XWayland/GTK4 mode."
fi

# Automatically enable passive keyboard/mouse/controller access via udev uaccess (zero reboot needed)
if [[ "$SKIP_DEPS" -eq 0 ]] && ! _has_input_access; then
    _log "Enabling passive keyboard, mouse & controller access (udev uaccess rule)..."
    if _setup_input_udev_rule && _has_input_access; then
        _log "OK: Passive input access enabled immediately (no logout or reboot needed)."
    else
        _warn "Could not activate /dev/input access automatically. Open Settings and click 'Grant input access', or run: $ROOT/install.sh --setup-input"
    fi
elif ! _has_input_access; then
    _log "Tip: Open Settings and click 'Grant input access' (or run '$ROOT/install.sh --setup-input') to enable keyboard, mouse & controller tracking."
fi

echo
_log "Successfully installed Entity Tracker HUD!"
_log "  Python:   $WORKING_PY"
_log "  CLI:      $BIN (alias: $LEGACY_BIN)"
_log "  Menu:     $DESKTOP"
_log "  Icon:     $ICON_SVG_DIR/entity-tracker-hud.svg"
echo
_log "Launch from your Application Menu ('Entity Tracker HUD') or run: $BIN"
if [[ ":$PATH:" != *":$HOME/.local/bin:"* ]]; then
    _log "Note: Add \$HOME/.local/bin to your PATH to run 'entity-tracker-hud' directly from any terminal."
fi
