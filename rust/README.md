# Entity Tracker HUD v2 (Native Rust)

Zero-runtime-dependency, single-binary native Rust implementation of **Entity Tracker HUD** with 100% behavioral & visual parity to Python `v0.10.0` plus Moonwalk Coach, Mix-and-Match Homepage Stats, API Map Badges, Highlight Bookmarks, System Tray, Single-Instance Lock, and 1-Click SHA-256 Auto-Updater.

## Architecture

| Crate | Purpose |
|---|---|
| `crates/et-core` | OS-agnostic domain core: `config.toml` (100% compatible with `v0.10.0`), 9-anchor/free-ratio positioning, all 7 overlay layout geometry builders (including 7-widget mix-and-match Home Stats), KBM + Xbox/PlayStation input state, Moonwalk Rhythm Coach, Chase Stopwatch, silence-gated `AutoRecordEngine` + `SteamOverlayTracker`, Highlight Bookmarks & `.meta.json` sidecars, Entity Tracker API client & insights engine, 59-variant Comp Clock Callout catalog + EN/DE OCR banner matcher, pure-Rust RFC 6455 OBS-WebSocket v5 client, and 1-click SHA-256 self-updater. |
| `crates/et-render` | Shared pure-Rust 2D vector & grayscale-AA text renderer (`tiny-skia` + `cosmic-text`) implementing Entity Tracker `DESIGN.md` v1.21 (`0 px` Seamless Tiling) for all 7 HUD overlays and the shared 16:9 Live-Verschieber monitor canvas. |
| `crates/et-settings` | Pure-Rust headless `656 × 736` Obsidian 5-tab Settings UI (`Layout`, `Recording`, `Input & chase`, `Recent form`, `Callouts`) built directly on `et-render` — zero GTK, Qt, tkinter, or GPU dependencies. |
| `crates/et-hud` | Standalone `entity-tracker-hud` executable with native Linux (`smithay-client-toolkit` `zwlr_layer_shell_v1` + `x11rb` X11/XWayland fallback, `flock` single-instance lock, pure-Rust `ksni`/`zbus` System Tray, passive `evdev`, PipeWire, OCR, `gpu-screen-recorder` with optional post-save hook) and Windows 10/11 (Win32 `UpdateLayeredWindow`, Named Mutex single-instance lock, `Shell_NotifyIconW` System Tray, passive Raw Input `WM_INPUT`, XInput, WASAPI, in-process native WinRT `Windows.Media.Ocr`, OBS-WS v5) hosts. |

## Build & Parity Validation

```bash
# Unit & headless render tests across all 4 crates
cargo test --workspace

# Stripped native release binary (verify zero GUI/libdbus C shared deps with ldd)
cargo build --release -p et-hud
ldd target/release/entity-tracker-hud

# Automated differential functional + side-by-side visual parity check vs Python v0.10.0
python3 tests/validate_parity_vs_python.py \
  --rust-bin target/release/entity-tracker-hud \
  --out-dir /tmp/et-parity
```
