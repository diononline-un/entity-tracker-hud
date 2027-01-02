from __future__ import annotations

import io
import json
import os
import shutil
import subprocess
import tempfile
from pathlib import Path


def _matches_dbd(text: str) -> bool:
    low = text.lower()
    return "381210" in low or "deadbydaylight" in low or "dead by daylight" in low


def active_output_name() -> str:
    """Detect the focused display connector across niri, KDE KWin, Hyprland, and Sway."""
    if os.environ.get("NIRI_SOCKET") and shutil.which("niri"):
        try:
            res = subprocess.run(
                ["niri", "msg", "-j", "focused-output"],
                capture_output=True,
                text=True,
                timeout=0.5,
            )
            if res.returncode == 0 and res.stdout.strip():
                data = json.loads(res.stdout)
                if isinstance(data, dict) and data.get("name"):
                    return str(data["name"]).strip()
        except (OSError, subprocess.TimeoutExpired, ValueError):
            pass

    for command in ("qdbus6", "qdbus"):
        if not shutil.which(command):
            continue
        try:
            res = subprocess.run(
                [command, "org.kde.KWin", "/KWin", "org.kde.KWin.activeOutputName"],
                capture_output=True,
                text=True,
                timeout=0.6,
            )
            if res.returncode == 0 and res.stdout.strip():
                return res.stdout.strip()
        except (OSError, subprocess.TimeoutExpired):
            continue

    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") and shutil.which("hyprctl"):
        try:
            res = subprocess.run(
                ["hyprctl", "monitors", "-j"],
                capture_output=True,
                text=True,
                timeout=0.5,
            )
            if res.returncode == 0 and res.stdout.strip():
                monitors = json.loads(res.stdout)
                if isinstance(monitors, list):
                    for mon in monitors:
                        if isinstance(mon, dict) and mon.get("focused") and mon.get("name"):
                            return str(mon["name"]).strip()
        except (OSError, subprocess.TimeoutExpired, ValueError):
            pass

    if os.environ.get("SWAYSOCK") and shutil.which("swaymsg"):
        try:
            res = subprocess.run(
                ["swaymsg", "-t", "get_outputs", "-r"],
                capture_output=True,
                text=True,
                timeout=0.5,
            )
            if res.returncode == 0 and res.stdout.strip():
                outputs = json.loads(res.stdout)
                if isinstance(outputs, list):
                    for out in outputs:
                        if isinstance(out, dict) and out.get("focused") and out.get("name"):
                            return str(out["name"]).strip()
        except (OSError, subprocess.TimeoutExpired, ValueError):
            pass

    return ""


def _find_focused_sway_node(node: dict) -> dict | None:
    if node.get("focused") and node.get("type") in ("con", "floating_con"):
        return node
    for child in (node.get("nodes") or ()) + (node.get("floating_nodes") or ()):
        if isinstance(child, dict):
            found = _find_focused_sway_node(child)
            if found is not None:
                return found
    return None


def is_dbd_focused() -> bool:
    """Check if Dead by Daylight is focused on niri, Hyprland, Sway, or X11 (fallback True)."""
    if os.environ.get("NIRI_SOCKET") and shutil.which("niri"):
        try:
            res = subprocess.run(
                ["niri", "msg", "-j", "focused-window"],
                capture_output=True,
                text=True,
                timeout=0.4,
            )
            if res.returncode == 0 and res.stdout.strip():
                win = json.loads(res.stdout)
                if not win:
                    return False
                app_id = str(win.get("app_id") or "")
                title = str(win.get("title") or "")
                return _matches_dbd(app_id) or _matches_dbd(title)
        except (OSError, subprocess.TimeoutExpired, ValueError):
            return True

    if os.environ.get("HYPRLAND_INSTANCE_SIGNATURE") and shutil.which("hyprctl"):
        try:
            res = subprocess.run(
                ["hyprctl", "activewindow", "-j"],
                capture_output=True,
                text=True,
                timeout=0.4,
            )
            if res.returncode == 0 and res.stdout.strip():
                win = json.loads(res.stdout)
                if not isinstance(win, dict) or not win:
                    return False
                combined = " ".join(
                    str(win.get(k) or "") for k in ("class", "initialClass", "title", "initialTitle")
                )
                return _matches_dbd(combined) if combined.strip() else False
        except (OSError, subprocess.TimeoutExpired, ValueError):
            return True

    if os.environ.get("SWAYSOCK") and shutil.which("swaymsg"):
        try:
            res = subprocess.run(
                ["swaymsg", "-t", "get_tree", "-r"],
                capture_output=True,
                text=True,
                timeout=0.5,
            )
            if res.returncode == 0 and res.stdout.strip():
                tree = json.loads(res.stdout)
                if isinstance(tree, dict):
                    focused = _find_focused_sway_node(tree)
                    if focused is None:
                        return False
                    props = focused.get("window_properties") or {}
                    combined = " ".join(
                        (
                            str(focused.get("app_id") or ""),
                            str(focused.get("name") or ""),
                            str(props.get("class") or ""),
                            str(props.get("title") or ""),
                        )
                    )
                    return _matches_dbd(combined)
        except (OSError, subprocess.TimeoutExpired, ValueError):
            return True

    if os.environ.get("DISPLAY") and not os.environ.get("WAYLAND_DISPLAY") and shutil.which("xdotool"):
        try:
            res = subprocess.run(
                ["xdotool", "getactivewindow", "getwindowname"],
                capture_output=True,
                text=True,
                timeout=0.4,
            )
            if res.returncode == 0:
                return _matches_dbd(res.stdout)
        except (OSError, subprocess.TimeoutExpired):
            return True

    return True


def _crop_png_with_cairo(png_bytes: bytes, x: int, y: int, w: int, h: int) -> bytes:
    try:
        import cairo

        src = cairo.ImageSurface.create_from_png(io.BytesIO(png_bytes))
        dst = cairo.ImageSurface(cairo.FORMAT_ARGB32, max(1, w), max(1, h))
        cr = cairo.Context(dst)
        cr.set_source_surface(src, -float(x), -float(y))
        cr.paint()
        out = io.BytesIO()
        dst.write_to_png(out)
        return out.getvalue()
    except Exception:
        return b""


def capture_banner_png(
    x: int,
    y: int,
    w: int,
    h: int,
    output_name: str = "",
) -> bytes:
    """Capture screen region (x, y, w, h) as PNG bytes across Wayland & X11 compositors."""
    w = max(16, int(w))
    h = max(16, int(h))
    x = int(x)
    y = int(y)

    # 1. Wayland wlroots / niri / Hyprland / Sway via grim
    if os.environ.get("WAYLAND_DISPLAY") and shutil.which("grim"):
        try:
            res = subprocess.run(
                ["grim", "-g", f"{x},{y} {w}x{h}", "-"],
                capture_output=True,
                timeout=1.5,
            )
            if res.returncode == 0 and res.stdout.startswith(b"\x89PNG"):
                return res.stdout
        except (OSError, subprocess.TimeoutExpired):
            pass

    # 2. Cross-platform mss (works on X11 / XWayland when root readable)
    if os.environ.get("DISPLAY"):
        try:
            import mss  # type: ignore[import-not-found]
            import mss.tools  # type: ignore[import-not-found]

            with mss.mss() as sct:
                shot = sct.grab({"left": x, "top": y, "width": w, "height": h})
                png = mss.tools.to_png(shot.rgb, shot.size)
                if png:
                    return png
        except Exception:
            pass

    # 3. ImageMagick `import` (X11)
    if os.environ.get("DISPLAY") and shutil.which("import"):
        try:
            sign_x = f"+{x}" if x >= 0 else str(x)
            sign_y = f"+{y}" if y >= 0 else str(y)
            res = subprocess.run(
                ["import", "-window", "root", "-crop", f"{w}x{h}{sign_x}{sign_y}", "+repage", "png:-"],
                capture_output=True,
                timeout=1.8,
            )
            if res.returncode == 0 and res.stdout.startswith(b"\x89PNG"):
                return res.stdout
        except (OSError, subprocess.TimeoutExpired):
            pass

    # 4. KDE Plasma Wayland fallback via spectacle fullscreen + Cairo in-memory crop
    if shutil.which("spectacle"):
        with tempfile.TemporaryDirectory(prefix="dbd-ocr-") as tmp:
            out_file = Path(tmp) / "shot.png"
            try:
                res = subprocess.run(
                    ["spectacle", "-b", "-n", "-f", "-o", str(out_file)],
                    capture_output=True,
                    timeout=2.5,
                )
                if res.returncode == 0 and out_file.is_file():
                    raw = out_file.read_bytes()
                    cropped = _crop_png_with_cairo(raw, x, y, w, h)
                    if cropped:
                        return cropped
            except (OSError, subprocess.TimeoutExpired):
                pass

    return b""


_TESS_LANG_CACHE: str | None = None


def _detect_tesseract_lang() -> str:
    global _TESS_LANG_CACHE
    if _TESS_LANG_CACHE is not None:
        return _TESS_LANG_CACHE
    if shutil.which("tesseract") is None:
        _TESS_LANG_CACHE = "eng"
        return _TESS_LANG_CACHE
    try:
        res = subprocess.run(
            ["tesseract", "--list-langs"],
            capture_output=True,
            text=True,
            timeout=2.0,
        )
        langs = {ln.strip().lower() for ln in res.stdout.splitlines() if ln.strip()}
        if "deu" in langs and "eng" in langs:
            _TESS_LANG_CACHE = "deu+eng"
        elif "deu" in langs:
            _TESS_LANG_CACHE = "deu"
        else:
            _TESS_LANG_CACHE = "eng"
    except (OSError, subprocess.TimeoutExpired):
        _TESS_LANG_CACHE = "eng"
    return _TESS_LANG_CACHE


def ocr_png_bytes(png_bytes: bytes, *, psm: str = "11") -> str:
    """Pipe PNG bytes into tesseract stdin->stdout (English + German DBD banner)."""
    if not png_bytes or shutil.which("tesseract") is None:
        return ""
    lang = _detect_tesseract_lang()
    try:
        res = subprocess.run(
            ["tesseract", "stdin", "stdout", "--psm", psm, "-l", lang],
            input=png_bytes,
            capture_output=True,
            timeout=4.0,
        )
        if res.returncode == 0:
            return res.stdout.decode("utf-8", errors="replace").strip()
    except (OSError, subprocess.TimeoutExpired):
        pass
    return ""


def capture_and_ocr_banner(
    x: int,
    y: int,
    w: int,
    h: int,
    output_name: str = "",
    *,
    exclude_rects: tuple[tuple[int, int, int, int], ...] = (),
) -> str:
    from .map_callout import preprocess_banner_png_for_ocr

    png = capture_banner_png(x, y, w, h, output_name=output_name)
    if not png:
        return ""
    pass1_png, pass2_png = preprocess_banner_png_for_ocr(png, exclude_rects=exclude_rects)
    txt1 = ocr_png_bytes(pass1_png, psm="11") if pass1_png else ""
    if txt1:
        return txt1
    return ocr_png_bytes(pass2_png or png, psm="6")


def capture_and_match_banner(
    x: int,
    y: int,
    w: int,
    h: int,
    catalog,
    *,
    output_name: str = "",
    exclude_rects: tuple[tuple[int, int, int, int], ...] = (),
):
    """Capture lower-third region, run preprocessed bright-text OCR + fallback, and match map."""
    from .map_callout import match_ocr_banner, preprocess_banner_png_for_ocr

    png = capture_banner_png(x, y, w, h, output_name=output_name)
    if not png:
        return "", None
    pass1_png, pass2_png = preprocess_banner_png_for_ocr(png, exclude_rects=exclude_rects)

    best_raw = ""
    best_match = None
    for img_bytes, psm in ((pass1_png, "11"), (pass2_png, "6")):
        if not img_bytes:
            continue
        raw = ocr_png_bytes(img_bytes, psm=psm)
        if not raw:
            continue
        if not best_raw:
            best_raw = raw
        match = match_ocr_banner(raw, catalog)
        if match is not None:
            if not match.realm_only:
                return raw, match
            if best_match is None:
                best_raw = raw
                best_match = match
    return best_raw, best_match


def install_desktop_entry(app_root: Path | None = None, *, home: Path | None = None) -> tuple[bool, Path]:
    """Install/repair the Linux freedesktop .desktop launcher, icons & KDE/GNOME/Noctalia caches."""
    base_home = home or Path.home()
    root = (app_root or Path(__file__).resolve().parent.parent).resolve()

    bin_dir = base_home / ".local" / "bin"
    apps_dir = base_home / ".local" / "share" / "applications"
    icon_svg_dir = base_home / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps"
    icon_png_dir = base_home / ".local" / "share" / "icons" / "hicolor" / "256x256" / "apps"
    pixmaps_dir = base_home / ".local" / "share" / "pixmaps"
    for d in (bin_dir, apps_dir, icon_svg_dir, icon_png_dir, pixmaps_dir):
        d.mkdir(parents=True, exist_ok=True)

    # Ensure hicolor index.theme exists so launchers resolve custom icons reliably
    hicolor_root = base_home / ".local" / "share" / "icons" / "hicolor"
    index_theme = hicolor_root / "index.theme"
    if not index_theme.exists():
        for sys_theme in (
            Path("/usr/share/icons/hicolor/index.theme"),
            Path("/usr/local/share/icons/hicolor/index.theme"),
        ):
            if sys_theme.is_file():
                try:
                    shutil.copy2(sys_theme, index_theme)
                except OSError:
                    pass
                break

    svg_src = root / "dbd_overlay" / "data" / "logo.svg"
    if svg_src.is_file():
        shutil.copy2(svg_src, icon_svg_dir / "entity-tracker-hud.svg")
        shutil.copy2(svg_src, pixmaps_dir / "entity-tracker-hud.svg")
    png_src = root / "docs" / "logo.png"
    if png_src.is_file():
        shutil.copy2(png_src, icon_png_dir / "entity-tracker-hud.png")
        shutil.copy2(png_src, pixmaps_dir / "entity-tracker-hud.png")

    bin_path = bin_dir / "entity-tracker-hud"
    legacy_bin = bin_dir / "dbd-input-overlay"
    run_sh = root / "run.sh"
    if run_sh.is_file():
        wrapper = f'#!/usr/bin/env bash\nexec "{run_sh}" "$@"\n'
    else:
        import sys as _sys

        wrapper = f'#!/usr/bin/env bash\nexec "{_sys.executable}" -m dbd_overlay "$@"\n'
    for target in (bin_path, legacy_bin):
        target.write_text(wrapper, encoding="utf-8")
        target.chmod(0o755)

    legacy_desktop = apps_dir / "dbd-input-overlay.desktop"
    if legacy_desktop.exists():
        try:
            legacy_desktop.unlink()
        except OSError:
            pass

    desktop_path = apps_dir / "entity-tracker-hud.desktop"
    icon_value = (
        str(icon_svg_dir / "entity-tracker-hud.svg")
        if (icon_svg_dir / "entity-tracker-hud.svg").is_file()
        else "entity-tracker-hud"
    )
    desktop_content = (
        "[Desktop Entry]\n"
        "Version=1.0\n"
        "Type=Application\n"
        "Name=Entity Tracker HUD\n"
        "GenericName=Dead by Daylight Overlay\n"
        "Comment=Click-through Dead by Daylight HUD, Callout Maps, Chase Timer & Auto-Recorder\n"
        f'Exec="{bin_path}"\n'
        f"TryExec={bin_path}\n"
        f"Icon={icon_value}\n"
        "StartupWMClass=io.github.entitytracker.EntityTrackerHud\n"
        "StartupNotify=true\n"
        "Terminal=false\n"
        "NoDisplay=false\n"
        "Categories=Game;Utility;\n"
        "Keywords=dbd;dead by daylight;overlay;hud;callout;map;entity tracker;\n"
        "Actions=Stop;\n\n"
        "[Desktop Action Stop]\n"
        "Name=Quit Entity Tracker HUD\n"
        'Exec=pkill -f "python[0-9.]* -m dbd_overlay"\n'
    )
    desktop_path.write_text(desktop_content, encoding="utf-8")
    desktop_path.chmod(0o644)

    # Refresh desktop/icon caches across KDE Plasma 6 (CachyOS/Noctalia), GNOME, Rofi, Fuzzel, etc.
    for cmd in (
        ["update-desktop-database", str(apps_dir)],
        ["gtk-update-icon-cache", "-q", "-f", "-t", str(hicolor_root)],
        ["kbuildsycoca6", "--noincremental"],
        ["kbuildsycoca5", "--noincremental"],
    ):
        if shutil.which(cmd[0]):
            try:
                subprocess.run(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=5.0)
            except (OSError, subprocess.TimeoutExpired):
                pass

    return True, desktop_path


_SNI_XML = """
<node>
  <interface name="org.kde.StatusNotifierItem">
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
  </interface>
</node>
"""

_DBUSMENU_XML = """
<node>
  <interface name="com.canonical.dbusmenu">
    <property name="Version" type="u" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
  </interface>
</node>
"""


class LinuxTrayIcon:
    """Zero-dependency org.kde.StatusNotifierItem + dbusmenu System Tray icon over Gio.DBus.

    Works natively in KDE Plasma 6 (CachyOS / Noctalia), Waybar, Hyprpanel, and GNOME AppIndicator.
    """

    def __init__(
        self,
        *,
        on_open_settings,
        on_toggle_overlay,
        on_quit,
        get_toggles,
        get_settings_hotkey=None,
    ) -> None:
        self._on_open_settings = on_open_settings
        self._on_toggle_overlay = on_toggle_overlay
        self._on_quit = on_quit
        self._get_toggles = get_toggles
        self._get_settings_hotkey = get_settings_hotkey
        self._bus = None
        self._sni_reg_id = 0
        self._menu_reg_id = 0
        self._name_owner_id = 0
        self._revision = 1

    def start(self) -> bool:
        try:
            from gi.repository import Gio, GLib  # type: ignore[import-not-found]
        except Exception:
            return False
        try:
            bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        except Exception:
            return False
        self._bus = bus

        sni_info = Gio.DBusNodeInfo.new_for_xml(_SNI_XML)
        menu_info = Gio.DBusNodeInfo.new_for_xml(_DBUSMENU_XML)
        self._sni_reg_id = bus.register_object(
            "/StatusNotifierItem",
            sni_info.interfaces[0],
            self._on_sni_call,
            self._on_sni_get_prop,
            None,
        )
        self._menu_reg_id = bus.register_object(
            "/MenuBar",
            menu_info.interfaces[0],
            self._on_menu_call,
            self._on_menu_get_prop,
            None,
        )
        bus_name = f"org.kde.StatusNotifierItem-{os.getpid()}-1"
        self._name_owner_id = Gio.bus_own_name_on_connection(
            bus,
            bus_name,
            Gio.BusNameOwnerFlags.NONE,
            lambda _conn, name: self._register_watcher(name),
            None,
        )
        return True

    def _register_watcher(self, bus_name: str) -> None:
        if self._bus is None:
            return
        try:
            from gi.repository import Gio, GLib  # type: ignore[import-not-found]

            self._bus.call(
                "org.kde.StatusNotifierWatcher",
                "/StatusNotifierWatcher",
                "org.kde.StatusNotifierWatcher",
                "RegisterStatusNotifierItem",
                GLib.Variant("(s)", (bus_name,)),
                None,
                Gio.DBusCallFlags.NONE,
                2000,
                None,
                None,
            )
        except Exception:
            pass

    def notify_menu_changed(self) -> None:
        if self._bus is None or not self._menu_reg_id:
            return
        try:
            from gi.repository import GLib  # type: ignore[import-not-found]

            self._revision += 1
            self._bus.emit_signal(
                None,
                "/MenuBar",
                "com.canonical.dbusmenu",
                "LayoutUpdated",
                GLib.Variant("(ui)", (self._revision, 0)),
            )
        except Exception:
            pass

    def stop(self) -> None:
        try:
            from gi.repository import Gio  # type: ignore[import-not-found]

            if self._bus is not None:
                if self._sni_reg_id:
                    self._bus.unregister_object(self._sni_reg_id)
                    self._sni_reg_id = 0
                if self._menu_reg_id:
                    self._bus.unregister_object(self._menu_reg_id)
                    self._menu_reg_id = 0
            if self._name_owner_id:
                Gio.bus_unown_name(self._name_owner_id)
                self._name_owner_id = 0
        except Exception:
            pass

    def _icon_theme_path(self) -> str:
        local_icons = Path.home() / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps"
        if (local_icons / "entity-tracker-hud.svg").is_file():
            return str(local_icons)
        return str(Path(__file__).resolve().parent / "data")

    def _icon_name(self) -> str:
        local_icons = Path.home() / ".local" / "share" / "icons" / "hicolor" / "scalable" / "apps"
        if (local_icons / "entity-tracker-hud.svg").is_file():
            return "entity-tracker-hud"
        return "logo"

    def _on_sni_get_prop(self, _conn, _sender, _path, _iface, prop_name: str):
        from gi.repository import GLib  # type: ignore[import-not-found]

        if prop_name == "Category":
            return GLib.Variant("s", "ApplicationStatus")
        if prop_name == "Id":
            return GLib.Variant("s", "entity-tracker-hud")
        if prop_name == "Title":
            return GLib.Variant("s", "Entity Tracker HUD")
        if prop_name == "Status":
            return GLib.Variant("s", "Active")
        if prop_name == "IconName":
            return GLib.Variant("s", self._icon_name())
        if prop_name == "IconThemePath":
            return GLib.Variant("s", self._icon_theme_path())
        if prop_name == "ItemIsMenu":
            return GLib.Variant("b", False)
        if prop_name == "Menu":
            return GLib.Variant("o", "/MenuBar")
        if prop_name == "ToolTip":
            hk = (self._get_settings_hotkey() if self._get_settings_hotkey is not None else "F8") or "F8"
            return GLib.Variant(
                "(sa(iiay)ss)",
                (self._icon_name(), [], "Entity Tracker HUD", f"Click or press {hk} for Settings · Right-click for menu"),
            )
        return None

    def _on_sni_call(self, _conn, _sender, _path, _iface, method_name: str, _params, invocation):
        if method_name in ("Activate", "SecondaryActivate"):
            self._on_open_settings()
        invocation.return_value(None)

    def _menu_items(self) -> list[tuple[int, dict]]:
        toggles = self._get_toggles()
        hk = (self._get_settings_hotkey() if self._get_settings_hotkey is not None else "F8") or "F8"
        return [
            (1, {"label": f"Open Settings ({hk})", "enabled": True, "visible": True}),
            (2, {"type": "separator", "visible": True}),
            (3, {"label": "Input & Mouse HUD", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_input", True) else 0, "enabled": True, "visible": True}),
            (4, {"label": "Callout Map Overlay", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_map", False) else 0, "enabled": True, "visible": True}),
            (5, {"label": "Chase Timer", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_chase", False) else 0, "enabled": True, "visible": True}),
            (6, {"label": "Recent Form Strip", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_history", False) else 0, "enabled": True, "visible": True}),
            (10, {"label": "Home Stats Board", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_stats", False) else 0, "enabled": True, "visible": True}),
            (7, {"label": "Recording Badge", "toggle-type": "checkmark", "toggle-state": 1 if toggles.get("show_recording", False) else 0, "enabled": True, "visible": True}),
            (8, {"type": "separator", "visible": True}),
            (9, {"label": "Quit Entity Tracker HUD", "enabled": True, "visible": True}),
        ]

    @staticmethod
    def _props_to_variant_dict(props: dict):
        from gi.repository import GLib  # type: ignore[import-not-found]

        out = {}
        for k, v in props.items():
            if isinstance(v, bool):
                out[k] = GLib.Variant("b", v)
            elif isinstance(v, int):
                out[k] = GLib.Variant("i", v)
            else:
                out[k] = GLib.Variant("s", str(v))
        return out

    def _on_menu_get_prop(self, _conn, _sender, _path, _iface, prop_name: str):
        from gi.repository import GLib  # type: ignore[import-not-found]

        if prop_name == "Version":
            return GLib.Variant("u", 3)
        if prop_name == "Status":
            return GLib.Variant("s", "normal")
        if prop_name == "TextDirection":
            return GLib.Variant("s", "ltr")
        return None

    def _on_menu_call(self, _conn, _sender, _path, _iface, method_name: str, params, invocation):
        from gi.repository import GLib  # type: ignore[import-not-found]

        if method_name == "GetLayout":
            children = [
                GLib.Variant("(ia{sv}av)", (item_id, self._props_to_variant_dict(props), []))
                for item_id, props in self._menu_items()
            ]
            root_layout = (0, {"children-display": GLib.Variant("s", "submenu")}, children)
            invocation.return_value(GLib.Variant("(u(ia{sv}av))", (self._revision, root_layout)))
            return
        if method_name == "GetGroupProperties":
            ids = set(params.unpack()[0])
            res = [
                (item_id, self._props_to_variant_dict(props))
                for item_id, props in self._menu_items()
                if not ids or item_id in ids
            ]
            invocation.return_value(GLib.Variant("(a(ia{sv}))", (res,)))
            return
        if method_name == "GetProperty":
            item_id, name = params.unpack()
            for iid, props in self._menu_items():
                if iid == item_id and name in props:
                    v = self._props_to_variant_dict({name: props[name]})[name]
                    invocation.return_value(GLib.Variant("(v)", (v,)))
                    return
            invocation.return_value(GLib.Variant("(v)", (GLib.Variant("s", ""),)))
            return
        if method_name == "AboutToShow":
            invocation.return_value(GLib.Variant("(b)", (True,)))
            return
        if method_name == "Event":
            item_id, event_id, _data, _ts = params.unpack()
            if event_id == "clicked":
                self._dispatch_menu_click(int(item_id))
            invocation.return_value(None)
            return
        if method_name == "EventGroup":
            for item_id, event_id, _data, _ts in params.unpack()[0]:
                if event_id == "clicked":
                    self._dispatch_menu_click(int(item_id))
            invocation.return_value(GLib.Variant("(ai)", ([],)))
            return
        invocation.return_value(None)

    def _dispatch_menu_click(self, item_id: int) -> None:
        if item_id == 1:
            self._on_open_settings()
        elif item_id == 3:
            self._on_toggle_overlay("show_input")
        elif item_id == 4:
            self._on_toggle_overlay("show_map")
        elif item_id == 5:
            self._on_toggle_overlay("show_chase")
        elif item_id == 6:
            self._on_toggle_overlay("show_history")
        elif item_id == 10:
            self._on_toggle_overlay("show_stats")
        elif item_id == 7:
            self._on_toggle_overlay("show_recording")
        elif item_id == 9:
            self._on_quit()


INPUT_UDEV_RULE_PATH = Path("/etc/udev/rules.d/99-entity-tracker-hud-input.rules")
INPUT_UDEV_RULE_CONTENT = (
    "# Entity Tracker HUD — passive read-only desktop seat access for keyboard, mouse, and controllers\n"
    'KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_KEYBOARD}=="1", TAG+="uaccess"\n'
    'KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_MOUSE}=="1", TAG+="uaccess"\n'
    'KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_KEY}=="1", TAG+="uaccess"\n'
    'KERNEL=="event*", SUBSYSTEM=="input", ENV{ID_INPUT_JOYSTICK}=="1", TAG+="uaccess"\n'
)


def _user_in_input_group() -> bool:
    try:
        import grp

        gid = grp.getgrnam("input").gr_gid
        return gid in os.getgroups()
    except (ImportError, KeyError, OSError):
        return False


def check_input_access(dev_input_dir: Path | None = None) -> dict[str, object]:
    """Inspect whether passive /dev/input/event* reading is currently permitted."""
    root = dev_input_dir or Path("/dev/input")
    total_nodes = 0
    readable_nodes = 0
    if root.is_dir():
        try:
            for entry in sorted(root.iterdir()):
                if not entry.name.startswith("event"):
                    continue
                total_nodes += 1
                if os.access(entry, os.R_OK):
                    readable_nodes += 1
        except OSError:
            pass

    keyboards = 0
    pointers = 0
    gamepads = 0
    if dev_input_dir is None and readable_nodes > 0:
        try:
            from .devices import discover_devices

            sel, _inv = discover_devices()
            try:
                keyboards = len(sel.keyboards)
                pointers = len(sel.pointers)
                gamepads = len(sel.gamepads)
            finally:
                sel.close()
        except Exception:
            pass

    has_usable = (keyboards + pointers + gamepads) > 0 if dev_input_dir is None else readable_nodes > 0
    return {
        "has_access": bool(has_usable or (dev_input_dir is None and total_nodes == 0)),
        "total_nodes": total_nodes,
        "readable_nodes": readable_nodes,
        "keyboards": keyboards,
        "pointers": pointers,
        "gamepads": gamepads,
        "udev_rule_installed": INPUT_UDEV_RULE_PATH.is_file(),
        "in_input_group": _user_in_input_group(),
        "can_elevate": bool(
            shutil.which("pkexec")
            or shutil.which("sudo")
            or getattr(os, "geteuid", lambda: -1)() == 0
        ),
    }


def grant_input_access_interactive(*, prefer_pkexec: bool = True) -> tuple[bool, str]:
    """Install passive udev TAG+=\"uaccess\" rule & trigger udevadm for immediate access (no reboot)."""
    tmp_path: str | None = None
    try:
        with tempfile.NamedTemporaryFile(
            mode="w",
            encoding="utf-8",
            prefix="entity-tracker-hud-udev-",
            suffix=".rules",
            delete=False,
        ) as handle:
            handle.write(INPUT_UDEV_RULE_CONTENT)
            tmp_path = handle.name
        os.chmod(tmp_path, 0o644)

        shell_cmd = (
            'install -m 644 "$1" "$2" '
            "&& udevadm control --reload-rules "
            "&& udevadm trigger --subsystem-match=input --action=change"
        )
        args = ["sh", "-c", shell_cmd, "_", tmp_path, str(INPUT_UDEV_RULE_PATH)]

        if getattr(os, "geteuid", lambda: -1)() == 0:
            cmd = args
        elif prefer_pkexec and shutil.which("pkexec"):
            cmd = ["pkexec", *args]
        elif shutil.which("sudo"):
            cmd = ["sudo", *args]
        elif shutil.which("pkexec"):
            cmd = ["pkexec", *args]
        else:
            return False, "Neither pkexec nor sudo is available to install the udev rule."

        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=120.0)
        if proc.returncode != 0:
            err = (proc.stderr or proc.stdout or "").strip()
            if proc.returncode in (126, 127) or "dismissed" in err.lower() or "cancelled" in err.lower():
                return False, "Permission prompt was cancelled."
            return False, f"Failed to install udev rule: {err or f'exit {proc.returncode}'}"

        # Allow udevd/logind a brief moment to apply the new uaccess ACLs.
        import time

        deadline = time.monotonic() + 2.5
        status = check_input_access()
        while not status["has_access"] and time.monotonic() < deadline:
            time.sleep(0.15)
            status = check_input_access()

        if status["has_access"]:
            count = int(status["keyboards"]) + int(status["pointers"]) + int(status["gamepads"])
            return True, f"Input access granted ({count} input device{'s' if count != 1 else ''} ready)"
        return (
            False,
            "udev rule installed, but your session has no active seat ACL. "
            "Run `sudo usermod -aG input \"$USER\"` and log out once.",
        )
    except subprocess.TimeoutExpired:
        return False, "Timed out waiting for permission confirmation."
    except OSError as exc:
        return False, f"Could not run permission helper: {exc}"
    finally:
        if tmp_path:
            try:
                os.unlink(tmp_path)
            except OSError:
                pass


def check_secret_service_running() -> bool:
    """Return True if an org.freedesktop.secrets daemon (gnome-keyring / kwallet) owns the DBus name."""
    try:
        from gi.repository import Gio, GLib  # type: ignore[import-not-found]

        bus = Gio.bus_get_sync(Gio.BusType.SESSION, None)
        res = bus.call_sync(
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "NameHasOwner",
            GLib.Variant("(s)", ("org.freedesktop.secrets",)),
            None,
            Gio.DBusCallFlags.NONE,
            1000,
            None,
        )
        return bool(res.unpack()[0])
    except Exception:
        return False


def run_linux_doctor() -> list[tuple[str, bool, str]]:
    """Run passive self-diagnostics for Linux HUD dependencies & permissions."""
    checks: list[tuple[str, bool, str]] = []

    # 1. Core Python + GTK4 + Cairo + evdev
    try:
        import cairo  # noqa: F401
        import evdev  # noqa: F401
        import gi

        gi.require_version("Gtk", "4.0")
        from gi.repository import Gtk  # noqa: F401

        checks.append(("GTK4 + Cairo + evdev", True, "ready"))
    except Exception as exc:
        checks.append(("GTK4 + Cairo + evdev", False, str(exc)))

    # 2. gtk4-layer-shell
    layer_ok = False
    layer_detail = "not installed (Wayland falls back to X11/floating)"
    try:
        import ctypes

        for lib in ("libgtk4-layer-shell.so.0", "libgtk4-layer-shell.so"):
            try:
                ctypes.CDLL(lib, mode=ctypes.RTLD_GLOBAL)
                layer_ok = True
                layer_detail = f"loaded {lib}"
                break
            except OSError:
                continue
        if layer_ok:
            import gi

            gi.require_version("Gtk4LayerShell", "1.0")
            from gi.repository import Gtk4LayerShell  # noqa: F401
    except Exception as exc:
        layer_ok = False
        layer_detail = f"typelib unavailable ({exc})"
    checks.append(("Wayland gtk4-layer-shell", layer_ok, layer_detail))

    # 3. Passive /dev/input/event* access
    acc = check_input_access()
    if acc["has_access"]:
        checks.append(
            (
                "Input permissions (/dev/input)",
                True,
                f"OK ({acc['keyboards']} kb, {acc['pointers']} mouse, {acc['gamepads']} gamepad)",
            )
        )
    else:
        checks.append(
            (
                "Input permissions (/dev/input)",
                False,
                "blocked — click 'Grant input access' in Settings or run `entity-tracker-hud --setup-input`",
            )
        )

    # 4. Audio auto-detect (PipeWire/PulseAudio)
    has_audio = bool(shutil.which("pactl") and shutil.which("parec"))
    checks.append(
        (
            "Audio trigger (pactl + parec)",
            has_audio,
            "ready" if has_audio else "missing libpulse / pulseaudio-utils",
        )
    )

    # 5. Map banner OCR (screen capture + tesseract)
    cap_tool = next((t for t in ("grim", "spectacle", "import") if shutil.which(t)), "")
    has_tess = bool(shutil.which("tesseract"))
    ocr_ok = bool(cap_tool and has_tess)
    if ocr_ok:
        ocr_msg = f"{cap_tool} + tesseract"
    else:
        missing = []
        if not cap_tool:
            missing.append("grim (Wayland) or spectacle")
        if not has_tess:
            missing.append("tesseract")
        ocr_msg = f"missing {', '.join(missing)}"
    checks.append(("Map banner OCR", ocr_ok, ocr_msg))

    # 6. Keyring (libsecret + active daemon)
    from .history import has_keyring

    kr_lib = has_keyring()
    kr_daemon = check_secret_service_running() if kr_lib else False
    if kr_lib and kr_daemon:
        kr_msg = "libsecret + org.freedesktop.secrets active"
    elif kr_lib:
        kr_msg = "libsecret installed, but no keyring daemon running (install/start gnome-keyring or kwallet)"
    else:
        kr_msg = "libsecret not installed (fallback: ENTITY_TRACKER_TOKEN env var)"
    checks.append(("System keyring", kr_lib and kr_daemon, kr_msg))

    # 7. Recording backend
    has_gsr = bool(shutil.which("gpu-screen-recorder"))
    checks.append(
        (
            "Match recorder (gpu-screen-recorder)",
            has_gsr,
            "ready" if has_gsr else "optional — not installed",
        )
    )
    return checks

