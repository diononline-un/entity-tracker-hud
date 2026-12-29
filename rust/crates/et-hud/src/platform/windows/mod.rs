//! Windows platform entrypoint (DPI v2, single-instance named mutex, passive Raw Input + XInput + WASAPI + native WinRT OCR + Win32 host).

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

    // Clean up leftover .exe.old from a previous in-app self-update if present.
    if let Ok(exe) = std::env::current_exe() {
        let old = exe.with_extension("exe.old");
        if old.is_file() {
            let _ = std::fs::remove_file(old);
        }
    }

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
        println!("Use the Windows MSI installer or create a Start Menu shortcut to EntityTrackerHUD.exe.");
        return Ok(());
    }

    // Enforce single running instance (prevents stacking duplicate overlays when launched twice).
    // If already running, wakes the existing instance's Settings window cleanly and exits 0.
    let _instance_mutex = if args.quit_after.is_none() {
        match win32_host::acquire_windows_single_instance() {
            Some(guard) => Some(guard),
            None => return Ok(()),
        }
    } else {
        None
    };

    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let sys = Arc::new(WindowsSystem::new());
    let mut runtime = HudRuntime::new(args, Arc::clone(&sys) as Arc<dyn crate::platform::PlatformSystem>, tx.clone());

    if !args.demo {
        input::spawn_xinput_poller(tx.clone(), Arc::clone(&stop));
        system::spawn_wasapi_audio_monitor(
            Arc::clone(&sys) as Arc<dyn crate::platform::PlatformSystem>,
            tx.clone(),
            Arc::clone(&stop),
        );
        system::spawn_monitor_watcher(
            Arc::clone(&sys) as Arc<dyn crate::platform::PlatformSystem>,
            tx,
            Arc::clone(&stop),
        );
    }

    let res = win32_host::run_win32_loop(&mut runtime, rx);
    stop.store(true, Ordering::Relaxed);
    let pending_restart = runtime.take_pending_restart();
    drop(_instance_mutex);
    if let Some(outcome) = pending_restart {
        use crate::platform::PlatformSystem;
        if let Err(err) = sys.launch_updated_binary(&outcome) {
            eprintln!("Failed launching updated app/installer: {err}");
        }
    }
    res
}
