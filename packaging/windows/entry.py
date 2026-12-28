"""PyInstaller GUI entrypoint for Entity Tracker HUD on Windows."""

from __future__ import annotations

import os
import sys


def _ensure_safe_stdio() -> None:
    """Prevent AttributeError on print/argparse when running under console=False / pythonw."""
    if sys.stdout is None:
        sys.stdout = open(os.devnull, "w", encoding="utf-8")
    if sys.stderr is None:
        sys.stderr = open(os.devnull, "w", encoding="utf-8")


def main() -> int:
    _ensure_safe_stdio()
    from dbd_overlay.__main__ import run

    return run()


if __name__ == "__main__":
    raise SystemExit(main())
