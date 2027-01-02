# <img src="docs/logo.svg" width="32" height="32" align="top" alt="Entity Tracker HUD Sigil" /> Entity Tracker HUD (`entity-tracker-hud`)

[![Latest Release](https://img.shields.io/github/v/release/diononline-un/entity-tracker-hud?label=release&color=ff334b)](https://github.com/diononline-un/entity-tracker-hud/releases/latest)
[![Platform](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%2010%2F11-18181c)](https://github.com/diononline-un/entity-tracker-hud/releases/latest)
[![Engine](https://img.shields.io/badge/engine-Native%20Rust%20(Zero%20Deps)-ff334b)](rust/README.md)
[![License: MIT](https://img.shields.io/badge/license-MIT-232328)](LICENSE)

Click-through, single-binary **Native Rust** desktop HUD suite (automatic Dead by Daylight match tracker companion, NightLight alternative, Windows & Linux HUD) for **Dead by Daylight** on **Linux (Wayland & X11)** and **Windows 10/11**, built around the [Entity Tracker](https://app.entity-tracker.com) Seamless Tiling design system (`DESIGN.md` v1.21).

![Entity Tracker Desktop HUD Suite](docs/callout-preview.png)

Every overlay and the `656 × 736` Obsidian Settings window render with **pixel-identical vector precision** across Linux and Windows using pure Rust (`tiny-skia` + `cosmic-text`) — **no Python, no GTK4, no Cairo, no Qt, no tkinter, and no C GUI or `libdbus` dependencies**.

---

## Simple End-User Install

### Windows 10 / 11 (1-Click Installer)

1. Download and double-click **[`EntityTrackerHUD-x64.msi`](https://github.com/diononline-un/entity-tracker-hud/releases/latest/download/EntityTrackerHUD-x64.msi)** from [GitHub Releases](https://github.com/diononline-un/entity-tracker-hud/releases/latest) ([`SHA256SUMS.txt`](https://github.com/diononline-un/entity-tracker-hud/releases/latest/download/SHA256SUMS.txt)).
   - Per-user installer — **no admin rights, no Python, no runtime libraries needed**.
   - On Windows SmartScreen for this open-source build, click **More info → Run anyway** once.
2. Keep Dead by Daylight in **Borderless Windowed** mode (default) and launch **Entity Tracker HUD** from the Start Menu or Desktop shortcut.
3. Click the **System Tray** icon (or press **`F8`** anytime) to open/hide Settings, toggle overlays, check for 1-click updates, or quit cleanly. Launching a second time focuses your running Settings window instead of stacking duplicates.
4. *(Optional)* Portable single-file archive [`entity-tracker-hud-windows-x64.zip`](https://github.com/diononline-un/entity-tracker-hud/releases/latest/download/entity-tracker-hud-windows-x64.zip) is also available. Enable **OBS WebSocket v5** (`Tools → WebSocket Server Settings`, port `4455`) if you want automatic audio-triggered recording on Windows.

### Linux (Arch / CachyOS / Ubuntu / Debian / Fedora / openSUSE / SteamOS)

One command — downloads the prebuilt SHA-256-verified single binary (~6 MB), creates your Start Menu entry + Clairvoyance icon, and never touches your existing `config.toml`:

```bash
curl -fsSL https://raw.githubusercontent.com/diononline-un/entity-tracker-hud/main/scripts/install-linux.sh | bash
```

> **Linux input device access:** Pass `--setup-input` (or click **"Grant input access"** directly inside Settings) to install the passive `udev` `uaccess` rule for immediate keyboard, mouse, and controller reads without logging out. Run `entity-tracker-hud --doctor` anytime for a health check.

---

## Built-In Quality-of-Life

- **Single-Instance Lock (Linux & Windows):** Launching the app twice never stacks duplicate overlays — it wakes and raises your running Settings window cleanly (`flock` + `SIGUSR1` on Linux, Named Mutex + Win32 wake message on Windows).
- **Native System Tray (Linux & Windows):** Clairvoyance eye icon in your tray (`StatusNotifierItem` over pure-Rust D-Bus on Linux, `Shell_NotifyIconW` on Windows) — left-click toggles Settings; right-click toggles overlays, checks for updates, or quits cleanly.
- **1-Click SHA-256 Auto-Updater:** Checks GitHub Releases asynchronously, downloads only from the HTTPS GitHub allowlist, verifies `SHA256SUMS.txt`, atomically swaps the binary (or launches the Windows `.msi` upgrade), and restarts cleanly.

---

## Seven Modular HUD Overlays

Every element can be toggled independently, positioned on a live **16:9 drag-and-drop monitor canvas** (with 9 magnetic snap anchors; hold `Shift` for free placement), and scaled globally (`Master scale`) or individually. Press **`F8`** from anywhere (configurable across `F1–F12`) to toggle Settings.

| HUD Element | Purpose | Controls / Data Source |
|---|---|---|
| **1. Input Overlay (KBM · Xbox · PlayStation)** | Keyboard + mouse compass (`1–5`, `WASD`, `Q/E/R/F`, `SHIFT/CTRL/ALT/SPACE`, `M1–M5`, scroll) or minimalistic **Xbox** / **PlayStation** controller layouts with analog sticks & triggers | Passive `evdev` (Linux) / Win32 Raw Input `WM_INPUT` + `XInput` (Windows) |
| **2. Moonwalk Rhythm Coach** | Real-time Survivor moonwalk cadence indicator (`A ↔ D` hold-time bar & `NOW!` switch flash for KBM; rear-hemisphere stick arc for Controller) with configurable target rhythm (`115–220 ms`), live/best flip streak, and optional auto-hide | 100% passive keyboard/controller input stream |
| **3. Recent Form Strip** | Live match outcomes (`website`, `cvd` colour-blind, or `mono` palette) with **All / Survivor / Killer** role filter, cut-corner losses, and day dividers | `GET /api/v1/matches` (`et_…` token in OS keyring) |
| **4. Mix-and-Match Home Stats Board** | Freely combine any subset of **7 Entity Tracker Home widgets**: Overall streak, Survivor streak + escape%, Killer streak + win%, Today's Session, **Recent Survivor** strip, **Recent Killer** strip, and **Top Killer Matchups** | `GET /api/v1/stats` (`read:stats`) + match-derived fallback (`read:matches`) |
| **5. Chase Stopwatch** | Split-tenth chase timer with session summary (`# · avg · best`) and recent chase chips | Global `F1` Start/Stop · `F2` Cancel · `F3` Reset (rebindable across `F1–F12`) |
| **6. Automatic Trial Recorder & Bookmarks** | Silence-gated local trial recording (`prelobby` or `loadscreen` start → post-scoreboard unload stop), `>10m` amber cue, short-clip auto-discard, **`F7` Highlight Bookmarks**, and **`.meta.json` Auto-Clip Tagging** (OCR map + Entity Tracker API result) | `F4` manual override · `F7` bookmark · PipeWire + `gpu-screen-recorder` (Linux) / WASAPI + OBS-WebSocket v5 (Windows). Optional personal `dbd-post-save.sh` / `dbd-drive-upload.service` hooks are auto-detected if present on Linux. |
| **7. Comp Clock Callout Maps** | Vector `1–12` o'clock schematics for **all 22 Realms, 46 Maps & 59 Comp/Custom Variants** (incl. 2-floor indoor maps, Main Building, Killer Shack window/pallet sides, live **API Map Escape%/Win% badge**, and 1-click **Sync catalog**) | Automatic **3-Shot Spawn OCR** (`+0.7s / +1.8s / +3.0s`) + **Numpad Blind-Grid** + `F5` Type-to-Filter + `F6` Display Mode |

---

## In-Game Map Selection (Zero Focus Steal)

1. **Automatic 3-Shot Spawn Detection:** When the silent match loading screen (`< -62 dBFS` for `≥ 6 s`) transitions into trial audio (`> -55 dBFS`), the HUD crops the bottom-left map banner three times (`+0.7 s`, `+1.8 s`, `+3.0 s`) and fuzzy-matches English and German map/realm titles locally (`grim`/`import` + `tesseract` on Linux; native in-process WinRT `Windows.Media.Ocr` on Windows). When post-trial unload silence returns you to the lobby, the card collapses back to `CALLOUTS · Waiting · F5`.
2. **Numpad Blind-Grid (NumLock-independent hardware scancodes):**

```text
┌─────────────────┬─────────────────┬─────────────────┐
│  KP 7           │  KP 8           │  KP 9           │
│  ◀ Prev Realm   │  Re-Scan OCR    │  Next Realm ▶   │
├─────────────────┼─────────────────┼─────────────────┤
│  KP 4           │  KP 5           │  KP 6           │
│  ◀ Prev Map     │  180° Flip      │  Next Map ▶     │
├─────────────────┼─────────────────┼─────────────────┤
│  KP 1           │  KP 2           │  KP 3           │
│  ◀ Prev Variant │  Lobby Idle     │  Next Variant ▶ │
├─────────────────┴─────────────────┼─────────────────┤
│  KP 0                             │  KP . / Enter   │
│  Hide / Show Map in Match         │  Filter Picker  │
└───────────────────────────────────┴─────────────────┘
```

3. **Tenkeyless Fallback (`F5` Type-to-Filter):** Opens a 4-second inline filter drawer (`A–Z` fuzzy search across map names, German aliases, and realms; `1–5` selects immediately; `Esc` cancels).

---

## Cross-Platform Native Rust Architecture

| Subsystem | Shared Rust Core (`rust/crates/`) | Linux Native Host | Windows 10/11 Native Host |
|---|---|---|---|
| **Vector & UI Rendering** | `et-render` + `et-settings` (`tiny-skia` + `cosmic-text`, `0 px` DESIGN.md v1.21) | Shared premultiplied BGRA surfaces (zero GTK/Cairo/Pango) | Shared premultiplied BGRA surfaces → `UpdateLayeredWindow` |
| **Window Surface** | `et-core::position` (9 anchors + normalized `0..1` ratios) | `smithay-client-toolkit` `zwlr_layer_shell_v1` + `x11rb` fallback | `WS_EX_LAYERED \| WS_EX_TRANSPARENT \| WS_EX_TOPMOST \| WS_EX_NOACTIVATE` |
| **Single-Instance & Tray** | Unified `PlatformEvent` routing | `flock` + `SIGUSR1` + pure-Rust `ksni`/`zbus` tray (zero `libdbus`) | Win32 Named Mutex + `Shell_NotifyIconW` + Clairvoyance `HICON` |
| **Global Input** | `et-core::{state, chase, moonwalk, map_callout}` | Passive `/dev/input/event*` (`evdev`, no `EVIOCGRAB`) | Passive Win32 Raw Input `WM_INPUT` (`RIDEV_INPUTSINK`) + `XInput` |
| **Audio Silence Gate** | `et-core::recorder::AutoRecordEngine` | PipeWire `parec --monitor-stream` | WASAPI `IAudioMeterInformation::GetPeakValue` |
| **Spawn Banner OCR** | `et-core::map_callout::match_ocr_banner()` | `grim` / `import` crop → `tesseract --psm 6` | GDI crop → native in-process WinRT `Windows.Media.Ocr` |
| **Trial Recording** | `et-core::{recorder, bookmarks, obs_recorder}` | Local `gpu-screen-recorder` (optional `dbd-post-save.sh` / queue hook) | Pure-Rust RFC 6455 OBS-WebSocket v5 (`127.0.0.1:4455`) |

---

## Anti-Cheat & Security Posture

Dead by Daylight runs under **Easy Anti-Cheat (EAC)**. `entity-tracker-hud` is engineered strictly as an external passive desktop utility:

- **No process or memory access:** Never opens handles to `DeadByDaylight`, reads process memory, injects DLLs, hooks DXGI/Vulkan swapchains, or decrypts `DeadByDaylight.log`.
- **No synthetic input or device grabs:** Reads input passively without `EVIOCGRAB` or `WH_KEYBOARD_LL` hooks.
- **Secret hygiene:** Personal Entity Tracker API tokens (`et_…`, read-only `read:matches` + optional `read:stats`) live exclusively in the OS keyring (`secret-tool`/`libsecret` or Windows Credential Manager) or `ENTITY_TRACKER_TOKEN` — never written to `config.toml`.
- **Verified updates:** The in-app updater only downloads over HTTPS from GitHub's release hosts and verifies `SHA256SUMS.txt` before replacing any file.

Entity Tracker HUD is an independent project and is not affiliated with or endorsed by Behaviour Interactive or Easy Anti-Cheat. It operates strictly on passive OS surfaces (no process access, memory reads, DLL injection, or log decryption).

---

## CLI & Development

```bash
# Launch normally (opens HUD + Settings; press F8 anytime to toggle Settings)
entity-tracker-hud

# Start HUD minimized to System Tray (ideal for autostart)
entity-tracker-hud --no-settings

# Preview all 7 overlays with scripted demo state (no game required)
entity-tracker-hud --demo --moonwalk --map --chase --history --stats --recording

# Diagnostics (monitors, input access, OCR, PipeWire/WASAPI, recorder hook)
entity-tracker-hud --doctor

# Build & run full Rust workspace tests from source
cd rust && cargo test --workspace && cargo build --release -p et-hud
```

Coding agents and contributors: read **[`AGENTS.md`](AGENTS.md)** before modifying domain logic, design tokens, or `maps_callouts.json`.

## License

Released under the [MIT License](LICENSE). Companion for [Entity Tracker — Automatic Dead by Daylight Match Tracker](https://app.entity-tracker.com) ([Compare trackers](https://app.entity-tracker.com/compare)) — not affiliated with Behaviour Interactive.
