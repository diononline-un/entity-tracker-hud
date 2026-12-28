//! Entity Tracker HUD v2 — Native zero-dependency Rust standalone binary.
//!
//! Runs natively on Linux (Wayland `zwlr_layer_shell_v1` + X11/XWayland fallback, passive `evdev`,
//! PipeWire audio, OCR) and Windows 10/11 (Win32 `UpdateLayeredWindow`, passive Raw Input `WM_INPUT`,
//! XInput, WASAPI, in-process native WinRT `Windows.Media.Ocr`, OBS-WebSocket v5, System Tray).

#![cfg_attr(all(target_os = "windows", not(debug_assertions)), windows_subsystem = "windows")]

mod cli;
mod platform;
mod runtime;
mod validation;

use std::env;
use std::process::ExitCode;

use et_core::VERSION;

fn main() -> ExitCode {
    let args = match cli::parse_args(env::args()) {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::from(2);
        }
    };

    if args.show_help {
        println!("{}", cli::help_text());
        return ExitCode::SUCCESS;
    }
    if args.show_version {
        println!("entity-tracker-hud {VERSION} (native rust)");
        return ExitCode::SUCCESS;
    }

    if let Some(ref dump_path) = args.parity_dump {
        match validation::run_parity_dump(dump_path) {
            Ok(()) => {
                println!("Wrote parity dump: {}", dump_path.display());
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("parity-dump error: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    if let Some(ref preview_dir) = args.render_previews {
        match validation::run_render_previews(preview_dir) {
            Ok(sizes) => {
                for (name, (w, h)) in sizes {
                    println!("Rendered {name}.png ({w}x{h})");
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("render-previews error: {e}");
                return ExitCode::FAILURE;
            }
        }
    }

    #[cfg(target_os = "linux")]
    let res = platform::linux::run_linux(&args);

    #[cfg(target_os = "windows")]
    let res = platform::windows::run_windows(&args);

    #[cfg(not(any(target_os = "linux", target_os = "windows")))]
    let res: Result<(), String> = Err("Unsupported OS target".to_string());

    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}
