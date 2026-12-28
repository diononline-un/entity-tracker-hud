from __future__ import annotations

import sys


def run(argv: list[str] | None = None) -> int:
    if sys.platform == "win32":
        from dbd_overlay.win_app import main as win_main

        return win_main(argv)
    args = argv if argv is not None else sys.argv[1:]
    if "--install-desktop" in args:
        from dbd_overlay.platform_linux import install_desktop_entry

        ok, desktop_path = install_desktop_entry()
        if ok:
            print(f"Installed desktop entry: {desktop_path}")
            return 0
        return 1
    from dbd_overlay.app import main as linux_main

    return linux_main(argv)


if __name__ == "__main__":
    raise SystemExit(run())
