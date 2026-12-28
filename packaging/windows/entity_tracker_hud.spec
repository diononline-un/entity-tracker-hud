# -*- mode: python ; coding: utf-8 -*-
"""PyInstaller --onedir spec for Entity Tracker HUD (Windows x64)."""

from pathlib import Path
from PyInstaller.utils.hooks import collect_all, collect_submodules

ROOT = Path(SPECPATH).resolve().parent.parent

datas = [
    (str(ROOT / "dbd_overlay" / "data"), "dbd_overlay/data"),
]
binaries = []
hiddenimports = [
    "tkinter",
    "tkinter.ttk",
    "tkinter.colorchooser",
    "tkinter.messagebox",
    "mss",
    "mss.windows",
    "pycaw",
    "pycaw.pycaw",
    "psutil",
    "comtypes",
    "comtypes.client",
    "keyring",
    "keyring.backends",
    "keyring.backends.Windows",
    "win32timezone",
]

for pkg in ("cairo", "PIL", "winocr", "winsdk"):
    try:
        pkg_datas, pkg_bins, pkg_hidden = collect_all(pkg)
        datas += pkg_datas
        binaries += pkg_bins
        hiddenimports += pkg_hidden
    except Exception:
        pass

for pkg in ("keyring.backends", "pycaw", "comtypes"):
    try:
        hiddenimports += collect_submodules(pkg)
    except Exception:
        pass

a = Analysis(
    [str(ROOT / "packaging" / "windows" / "entry.py")],
    pathex=[str(ROOT)],
    binaries=binaries,
    datas=datas,
    hiddenimports=hiddenimports,
    hookspath=[],
    hooksconfig={},
    runtime_hooks=[],
    excludes=[
        "gi",
        "evdev",
        "pytest",
        "IPython",
        "matplotlib",
        "numpy",
        "scipy",
    ],
    noarchive=False,
    optimize=0,
)

pyz = PYZ(a.pure)

exe = EXE(
    pyz,
    a.scripts,
    [],
    exclude_binaries=True,
    name="EntityTrackerHUD",
    debug=False,
    bootloader_ignore_signals=False,
    strip=False,
    upx=False,
    console=False,
    disable_windowed_traceback=False,
    argv_emulation=False,
    target_arch=None,
    codesign_identity=None,
    entitlements_file=None,
    icon=str(ROOT / "dbd_overlay" / "data" / "icon.ico"),
)

coll = COLLECT(
    exe,
    a.binaries,
    a.datas,
    strip=False,
    upx=False,
    upx_exclude=[],
    name="EntityTrackerHUD",
)
