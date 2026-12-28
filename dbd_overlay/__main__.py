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
    if "--setup-input" in args:
        from dbd_overlay.platform_linux import grant_input_access_interactive

        ok, msg = grant_input_access_interactive(prefer_pkexec=not sys.stdin.isatty())
        print(f"entity-tracker-hud: {msg}")
        return 0 if ok else 1
    if "--doctor" in args:
        from dbd_overlay.platform_linux import run_linux_doctor

        checks = run_linux_doctor()
        all_core_ok = True
        for idx, (label, ok, detail) in enumerate(checks):
            tag = "OK  " if ok else "WARN"
            print(f"[{tag}] {label}: {detail}")
            if idx < 3 and not ok:
                all_core_ok = False
        return 0 if all_core_ok else 1
    from dbd_overlay.app import main as linux_main

    return linux_main(argv)


if __name__ == "__main__":
    raise SystemExit(run())
