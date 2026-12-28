//! Linux platform entrypoint selecting native Wayland Layer-Shell or X11/XWayland fallback.

pub mod evdev_input;
pub mod system;
pub mod wayland_host;
pub mod x11_host;

use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;

use crate::cli::CliArgs;
use crate::platform::linux::system::LinuxSystem;
use crate::runtime::HudRuntime;

pub fn run_linux(args: &CliArgs) -> Result<(), String> {
    if args.list_devices {
        evdev_input::print_evdev_devices();
        return Ok(());
    }
    if args.doctor {
        system::run_doctor();
        return Ok(());
    }
    if args.setup_input {
        let (ok, msg) = evdev_input::grant_input_access_udev();
        println!("{msg}");
        return if ok { Ok(()) } else { Err(msg) };
    }
    if args.install_desktop {
        let path = system::install_desktop_entry()?;
        println!("Installed desktop entry: {}", path.display());
        return Ok(());
    }

    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let sys = Arc::new(LinuxSystem::new());
    let mut runtime = HudRuntime::new(args, sys, tx.clone());

    if !args.demo {
        evdev_input::spawn_evdev_reader(tx.clone(), Arc::clone(&stop));
        system::spawn_pipewire_audio_monitor(tx, Arc::clone(&stop));
    }

    let result = if env::var_os("WAYLAND_DISPLAY").is_some() {
        match wayland_host::run_wayland_loop(&mut runtime, &rx) {
            Ok(()) => Ok(()),
            Err(wl_err) => {
                if env::var_os("DISPLAY").is_some() {
                    eprintln!("Wayland Layer-Shell unavailable ({wl_err}) — falling back to X11/XWayland host");
                    x11_host::run_x11_loop(&mut runtime, &rx)
                } else {
                    Err(wl_err)
                }
            }
        }
    } else {
        x11_host::run_x11_loop(&mut runtime, &rx)
    };

    stop.store(true, Ordering::Relaxed);
    result
}
