//! Linux platform entrypoint selecting native Wayland Layer-Shell or X11/XWayland fallback,
//! with single-instance `flock` guard (`SIGUSR1` wake) and pure-Rust StatusNotifierItem tray.

pub mod evdev_input;
pub mod system;
pub mod tray;
pub mod wayland_host;
pub mod x11_host;

use std::env;
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::io::AsRawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use crate::cli::CliArgs;
use crate::platform::linux::system::LinuxSystem;
use crate::platform::PlatformEvent;
use crate::runtime::HudRuntime;

static SIGUSR1_WAKE: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_sigusr1(_sig: libc::c_int) {
    SIGUSR1_WAKE.store(true, Ordering::Release);
}

struct LinuxInstanceLock {
    _file: File,
}

fn instance_lock_path() -> PathBuf {
    if let Some(xdg) = env::var_os("XDG_RUNTIME_DIR") {
        let p = PathBuf::from(xdg);
        if p.is_dir() {
            return p.join("entity-tracker-hud.lock");
        }
    }
    let uid = unsafe { libc::geteuid() };
    PathBuf::from(format!("/tmp/entity-tracker-hud-{uid}.lock"))
}

/// Acquire single-instance advisory `flock`. If already held, signals existing PID with `SIGUSR1`
/// so its Settings window opens cleanly instead of stacking duplicate overlays.
fn acquire_linux_single_instance() -> Option<LinuxInstanceLock> {
    let path = instance_lock_path();
    let Ok(mut file) = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
    else {
        return None;
    };

    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc != 0 {
        let mut pid_str = String::new();
        let _ = file.read_to_string(&mut pid_str);
        if let Ok(pid) = pid_str.trim().parse::<libc::pid_t>() {
            if pid > 1 {
                unsafe {
                    libc::kill(pid, libc::SIGUSR1);
                }
                println!(
                    "Entity Tracker HUD is already running (PID {pid}) — opened Settings window."
                );
            }
        }
        return None;
    }

    let _ = file.set_len(0);
    let _ = file.seek(SeekFrom::Start(0));
    let _ = write!(file, "{}\n", std::process::id());
    let _ = file.flush();

    unsafe {
        libc::signal(libc::SIGUSR1, handle_sigusr1 as *const () as libc::sighandler_t);
    }

    Some(LinuxInstanceLock { _file: file })
}

fn spawn_sigusr1_forwarder(tx: Sender<PlatformEvent>, stop: Arc<AtomicBool>) {
    let _ = thread::Builder::new()
        .name("et-sigusr1-wake".to_string())
        .spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                if SIGUSR1_WAKE.swap(false, Ordering::AcqRel) {
                    let _ = tx.send(PlatformEvent::ShowSettings);
                }
                thread::sleep(Duration::from_millis(120));
            }
        });
}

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

    // Enforce single running instance unless running short automated smoke test (`--quit-after`)
    let _instance_lock = if args.quit_after.is_none() {
        match acquire_linux_single_instance() {
            Some(lock) => Some(lock),
            None => return Ok(()),
        }
    } else {
        None
    };

    let (tx, rx) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let sys = Arc::new(LinuxSystem::new());
    let mut runtime = HudRuntime::new(args, Arc::clone(&sys) as Arc<dyn crate::platform::PlatformSystem>, tx.clone());

    let _tray_guard = if args.quit_after.is_none() {
        tray::spawn_linux_tray(tx.clone())
    } else {
        None
    };

    spawn_sigusr1_forwarder(tx.clone(), Arc::clone(&stop));

    if !args.demo {
        evdev_input::spawn_evdev_reader(tx.clone(), Arc::clone(&stop));
        system::spawn_pipewire_audio_monitor(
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
    let pending_restart = runtime.take_pending_restart();
    drop(_tray_guard);
    drop(_instance_lock);
    if let Some(outcome) = pending_restart {
        use crate::platform::PlatformSystem;
        if let Err(err) = sys.launch_updated_binary(&outcome) {
            eprintln!("Failed launching updated binary: {err}");
        }
    }
    result
}
