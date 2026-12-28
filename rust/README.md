# Entity Tracker HUD v2 (Native Rust)

Zero-runtime-dependency, single-binary native Rust port of **Entity Tracker HUD** with 100% behavioral & visual parity to Python `v0.10.0`.

## Architecture

| Crate | Purpose |
|---|---|
| `crates/et-core` | OS-agnostic domain core: `config.toml` (100% compatible with `v0.10.0`), 9-anchor/free-ratio positioning, all 7 layout geometry builders, KBM + Xbox/PlayStation input state, Chase Stopwatch, silence-gated `AutoRecordEngine` + `SteamOverlayTracker`, Entity Tracker API client & Home Stats/Streaks engine, 59-variant canonical Comp Clock Callout catalog + EN/DE OCR banner matcher, pure-Rust RFC 6455 OBS-WebSocket v5 client, and SHA-256 verified GitHub updater. |
| `crates/et-render` | Shared pure-Rust 2D vector & grayscale-AA text renderer (`tiny-skia` + `cosmic-text`) implementing Entity Tracker `DESIGN.md` v1.21 (`0 px` Seamless Tiling) for all 6 HUD overlays and the shared 16:9 Live-Verschieber monitor canvas. |
| `crates/et-settings` | Pure-Rust headless `656 × 736` Obsidian 5-tab Settings UI (`Layout`, `Recording`, `Input & chase`, `Recent form`, `Callouts`) built directly on `et-render` — zero GTK, Qt, tkinter, or GPU dependencies. |
| `crates/et-hud` | Standalone `entity-tracker-hud` executable with native Linux (`smithay-client-toolkit` `zwlr_layer_shell_v1` + `x11rb` X11/XWayland fallback, passive `evdev`, PipeWire, OCR, GSR) and Windows 10/11 (Win32 `UpdateLayeredWindow`, passive Raw Input `WM_INPUT`, XInput, WASAPI, in-process native WinRT `Windows.Media.Ocr`, OBS-WS v5, System Tray) hosts. |

## Passive Easy Anti-Cheat Boundary

- **Linux:** Passive read-only `/dev/input/event*` via `evdev` (zero `EVIOCGRAB`), PipeWire audio level (`parec --monitor-stream`), bottom-left banner crop (`grim`/`import` + `tesseract`), `secret-tool` / `ENTITY_TRACKER_TOKEN`.
- **Windows:** Passive Win32 Raw Input `WM_INPUT` (`RIDEV_INPUTSINK`, zero `WH_KEYBOARD_LL`), passive `XInputGetState`, WASAPI `IAudioMeterInformation::GetPeakValue`, bottom-left GDI crop + native in-process WinRT `Windows.Media.Ocr`, Windows Credential Manager, loopback `ws://127.0.0.1:4455` OBS-WS v5.

## Build & Parity Validation

```bash
# Unit & headless render tests across all 4 crates
cargo test --workspace

# Stripped native release binary
cargo build --release -p et-hud

# Automated differential functional + side-by-side visual parity check vs Python v0.10.0
python3 tests/validate_parity_vs_python.py \
  --rust-bin target/release/entity-tracker-hud \
  --out-dir /tmp/et-parity
```
