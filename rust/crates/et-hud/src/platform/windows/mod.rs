//! Windows platform entrypoint (DPI v2, passive Raw Input + XInput + WASAPI + native WinRT OCR + Win32 host).

pub mod input;
pub mod system;
pub mod win32_host;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use crate::cli::CliArgs;
use crate::platform::windows::system::WindowsSystem;
use crate::runtime::HudRuntime;

pub fn run_windows(args: &CliArgs) -> Result<(), String> {
    system::enable_per_monitor_dpi_v2();

    if args.doctor {
        system::run_doctor();
        return Ok(());
    }
    if args.list_devices {
        println!("Windows uses passive Raw Input (all keyboards/mice) and XInput (controllers).");
        return Ok(());
    }
    if args.setup_input {
        println!("Windows passive Raw Input requires no udev setup or elevation.");
        return Ok(());
    }
    if args.install_desktop {
        println!("Use the Windows MSI installer or create a Start Menu shortcut to entity-tracker-hud.exe.");
        return Ok(());
    }

    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let sys = Arc::new(WindowsSystem::new());
    let mut runtime = HudRuntime::new(args, sys, tx.clone());

    if !args.demo {
        input::spawn_xinput_poller(tx.clone(), Arc::clone(&stop));
        system::spawn_wasapi_audio_monitor(tx, Arc::clone(&stop));
    }

    let res = win32_host::run_win32_loop(&mut runtime, rx);
    stop.store(true, Ordering::Relaxed);
    res
}
