//! Command-line argument parser with 1:1 parity to Python v0.10.0 (`dbd_overlay/cli.py`),
//! plus headless validation modes (`--parity-dump`, `--render-previews`).

use std::path::PathBuf;

use et_core::VERSION;

#[derive(Debug, Clone, Default)]
pub struct CliArgs {
    pub config_path: Option<PathBuf>,
    pub demo: bool,
    pub show_map: bool,
    pub show_chase: bool,
    pub show_history: bool,
    pub show_stats: bool,
    pub show_recording: bool,
    pub show_moonwalk: bool,
    pub no_settings: bool,
    pub quit_after: Option<f64>,
    pub input_mode: Option<String>,
    pub list_devices: bool,
    pub doctor: bool,
    pub setup_input: bool,
    pub install_desktop: bool,
    pub parity_dump: Option<PathBuf>,
    pub render_previews: Option<PathBuf>,
    pub show_help: bool,
    pub show_version: bool,
}

pub fn parse_args<I, S>(iter: I) -> Result<CliArgs, String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut args = CliArgs::default();
    let mut it = iter.into_iter().skip(1);
    while let Some(raw) = it.next() {
        let a = raw.as_ref();
        match a {
            "-h" | "--help" => args.show_help = true,
            "-V" | "--version" => args.show_version = true,
            "--demo" => args.demo = true,
            "--map" => args.show_map = true,
            "--chase" => args.show_chase = true,
            "--history" => args.show_history = true,
            "--stats" => args.show_stats = true,
            "--recording" => args.show_recording = true,
            "--moonwalk" => args.show_moonwalk = true,
            "--no-settings" => args.no_settings = true,
            "--list-devices" => args.list_devices = true,
            "--doctor" => args.doctor = true,
            "--setup-input" => args.setup_input = true,
            "--install-desktop" => args.install_desktop = true,
            "--config" => {
                let val = it.next().ok_or("--config requires a path")?;
                args.config_path = Some(PathBuf::from(val.as_ref()));
            }
            "--quit-after" => {
                let val = it.next().ok_or("--quit-after requires seconds")?;
                let secs: f64 = val
                    .as_ref()
                    .parse()
                    .map_err(|_| format!("Invalid --quit-after value: {}", val.as_ref()))?;
                args.quit_after = Some(secs.max(0.05));
            }
            "--input-mode" => {
                let val = it.next().ok_or("--input-mode requires kbm|xbox|playstation")?;
                let m = val.as_ref().trim().to_lowercase();
                if !matches!(m.as_str(), "kbm" | "xbox" | "playstation") {
                    return Err(format!("Unsupported --input-mode: {m}"));
                }
                args.input_mode = Some(m);
            }
            "--parity-dump" => {
                let val = it.next().ok_or("--parity-dump requires an output JSON path")?;
                args.parity_dump = Some(PathBuf::from(val.as_ref()));
            }
            "--render-previews" => {
                let val = it.next().ok_or("--render-previews requires an output directory")?;
                args.render_previews = Some(PathBuf::from(val.as_ref()));
            }
            other if other.starts_with("--quit-after=") => {
                let v = &other["--quit-after=".len()..];
                let secs: f64 = v
                    .parse()
                    .map_err(|_| format!("Invalid --quit-after value: {v}"))?;
                args.quit_after = Some(secs.max(0.05));
            }
            other if other.starts_with("--input-mode=") => {
                let m = other["--input-mode=".len()..].trim().to_lowercase();
                if !matches!(m.as_str(), "kbm" | "xbox" | "playstation") {
                    return Err(format!("Unsupported --input-mode: {m}"));
                }
                args.input_mode = Some(m);
            }
            other if other.starts_with("--config=") => {
                args.config_path = Some(PathBuf::from(&other["--config=".len()..]));
            }
            other if other.starts_with("--parity-dump=") => {
                args.parity_dump = Some(PathBuf::from(&other["--parity-dump=".len()..]));
            }
            other if other.starts_with("--render-previews=") => {
                args.render_previews = Some(PathBuf::from(&other["--render-previews=".len()..]));
            }
            unknown => {
                return Err(format!("Unknown argument: {unknown} (try --help)"));
            }
        }
    }
    Ok(args)
}

pub fn help_text() -> String {
    format!(
        "Entity Tracker HUD v{VERSION} (Native Rust)
Passive Dead by Daylight desktop HUD — 100% Easy Anti-Cheat safe.

USAGE:
  entity-tracker-hud [OPTIONS]

OPTIONS:
  --demo                       Simulate KBM/controller inputs, chases, recent form, moonwalk & map callouts
  --map                        Show Comp Clock Callout Map overlay on startup
  --chase                      Show Chase Stopwatch overlay on startup
  --history                    Show Recent Form strip overlay on startup
  --stats                      Show Home Stats & Streaks Board overlay on startup
  --recording                  Show Auto-Recorder badge overlay on startup
  --moonwalk                   Show passive Moonwalk Teacher / Rhythm Coach overlay on startup
  --input-mode <MODE>          Override input layout: kbm | xbox | playstation
  --no-settings                Start hidden without opening Settings window (press F8 anytime)
  --quit-after <SEC>           Exit cleanly after <SEC> seconds (smoke testing)
  --config <PATH>              Custom config.toml path
  --list-devices               Print detected Linux evdev input devices
  --doctor                     Run platform health check (display, input access, OCR, audio)
  --setup-input                Install Linux udev read-access rule (via pkexec)
  --install-desktop            Create desktop entry / launcher icon
  --parity-dump <JSON>         Write deterministic core state-machine dump for parity validation
  --render-previews <DIR>      Render all HUD overlays & Settings UI headlessly as PNGs
  -V, --version                Print version
  -h, --help                   Print this help message"
    )
}
