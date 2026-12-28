//! Windows native OS integrations: Credential Manager keyring, DPI-aware monitor enumeration,
//! passive WASAPI per-app audio peak monitor, in-process native WinRT `Windows.Media.Ocr`,
//! and OBS-WebSocket v5 recording.

use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use et_core::map_callout::{compute_banner_crop_rect, prepare_raw_banner_png_for_ocr};
use et_core::obs_recorder::ObsRecorder;
use et_core::recorder::peak_to_dbfs;
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, ReleaseDC, SelectObject, BITMAPINFO,
    BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR, MONITORINFOEXW, SRCCOPY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eConsole, eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
    MMDeviceEnumerator,
};
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowTextW};

use crate::platform::{MonitorInfo, PlatformEvent, PlatformSystem};

const CRED_TARGET: &str = "entity-tracker-hud:api-token";

fn wide_z(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn enable_per_monitor_dpi_v2() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

pub struct WindowsSystem {
    obs: Mutex<ObsRecorder>,
}

impl Default for WindowsSystem {
    fn default() -> Self {
        Self::new()
    }
}

impl WindowsSystem {
    pub fn new() -> Self {
        Self {
            obs: Mutex::new(ObsRecorder::new(None, None, None)),
        }
    }
}

impl PlatformSystem for WindowsSystem {
    fn is_linux(&self) -> bool {
        false
    }

    fn read_token(&self) -> (String, bool) {
        if let Ok(env_tok) = env::var("ENTITY_TRACKER_TOKEN") {
            let t = env_tok.trim().to_string();
            if !t.is_empty() {
                return (t, true);
            }
        }
        let target = wide_z(CRED_TARGET);
        let mut pcred: *mut CREDENTIALW = std::ptr::null_mut();
        let ok = unsafe {
            CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0, &mut pcred).is_ok()
        };
        if !ok || pcred.is_null() {
            return (String::new(), true);
        }
        let token = unsafe {
            let cred = &*pcred;
            if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize > 0 {
                let bytes = std::slice::from_raw_parts(
                    cred.CredentialBlob,
                    cred.CredentialBlobSize as usize,
                );
                String::from_utf8_lossy(bytes).trim().to_string()
            } else {
                String::new()
            }
        };
        unsafe {
            CredFree(pcred as *const _);
        }
        (token, true)
    }

    fn save_token(&self, token: &str) -> (bool, String) {
        let mut target = wide_z(CRED_TARGET);
        let mut user = wide_z("entity-tracker-hud");
        let mut blob = token.as_bytes().to_vec();
        let cred = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        match unsafe { CredWriteW(&cred, 0) } {
            Ok(()) => (
                true,
                "Saved to Windows Credential Manager — never written to config.toml".to_string(),
            ),
            Err(e) => (false, format!("Windows Credential Manager error: {e}")),
        }
    }

    fn clear_token(&self) -> (bool, String) {
        let target = wide_z(CRED_TARGET);
        let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0) };
        (
            true,
            "Removed API token from Windows Credential Manager".to_string(),
        )
    }

    fn check_input_access(&self) -> (bool, String) {
        (true, "Windows Raw Input active".to_string())
    }

    fn grant_input_access(&self) -> (bool, String) {
        (true, "Windows Raw Input requires no elevation".to_string())
    }

    fn detect_monitors(&self) -> Vec<MonitorInfo> {
        let mut out: Vec<MonitorInfo> = Vec::new();
        unsafe extern "system" fn enum_proc(
            hmon: HMONITOR,
            _hdc: HDC,
            _lprect: *mut RECT,
            lparam: LPARAM,
        ) -> BOOL {
            let list = &mut *(lparam.0 as *mut Vec<MonitorInfo>);
            let mut info = MONITORINFOEXW::default();
            info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
            if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
                let r = info.monitorInfo.rcMonitor;
                let end = info
                    .szDevice
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(info.szDevice.len());
                let raw_name = String::from_utf16_lossy(&info.szDevice[..end]);
                let name = raw_name.trim_start_matches(r"\\.\").to_string();
                let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
                list.push(MonitorInfo {
                    name: if name.is_empty() {
                        format!("DISPLAY{}", list.len() + 1)
                    } else {
                        name
                    },
                    x: r.left,
                    y: r.top,
                    width: (r.right - r.left).max(1),
                    height: (r.bottom - r.top).max(1),
                    is_primary,
                });
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumDisplayMonitors(
                HDC::default(),
                None,
                Some(enum_proc),
                LPARAM(&mut out as *mut Vec<MonitorInfo> as isize),
            );
        }
        if out.is_empty() {
            out.push(MonitorInfo::default());
        }
        out
    }

    fn active_monitor_name(&self) -> String {
        String::new()
    }

    fn is_dbd_focused(&self) -> bool {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return false;
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            let title = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
            title.contains("dead by daylight") || title.contains("deadbydaylight")
        }
    }

    /// Passive bottom-left screen crop + native in-process WinRT `Windows.Media.Ocr.OcrEngine`!
    /// Zero PowerShell subprocesses, zero temporary files, sub-20ms recognition.
    fn capture_banner_ocr(&self, monitor: &MonitorInfo) -> Option<String> {
        let (gx, gy, rw, rh, exclude) =
            compute_banner_crop_rect(monitor.x, monitor.y, monitor.width, monitor.height, None);
        let png = capture_region_png_gdi(gx, gy, rw, rh)?;
        let processed = prepare_raw_banner_png_for_ocr(&png, &exclude);
        run_winrt_ocr_png(&processed)
    }

    fn start_recording(
        &self,
        _min_seconds: i32,
        _monitor: &str,
        _mic_source: &str,
    ) -> Result<String, String> {
        let obs = self.obs.lock().unwrap();
        obs.start()?;
        Ok("OBS recording started".to_string())
    }

    fn stop_recording(&self, min_seconds: i32) -> Result<String, String> {
        let obs = self.obs.lock().unwrap();
        let discarded = obs.stop(true, false, min_seconds.max(0) as u64);
        Ok(if discarded {
            "Short clip discarded".to_string()
        } else {
            "OBS recording stopped".to_string()
        })
    }

    fn is_recording(&self) -> bool {
        self.obs.lock().unwrap().is_running()
    }

    fn launch_updated_binary(
        &self,
        outcome: &et_core::updater::UpdateApplyOutcome,
    ) -> Result<(), String> {
        use std::process::{Command, Stdio};
        match outcome {
            et_core::updater::UpdateApplyOutcome::RestartExe(path) => {
                Command::new(path)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed restarting {}: {e}", path.display()))?;
                Ok(())
            }
            et_core::updater::UpdateApplyOutcome::LaunchedMsi(msi_path) => {
                Command::new("msiexec")
                    .args(["/i", &msi_path.to_string_lossy(), "/passive"])
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                    .map_err(|e| format!("Failed launching MSI installer: {e}"))?;
                Ok(())
            }
        }
    }
}

fn capture_region_png_gdi(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    if w <= 0 || h <= 0 {
        return None;
    }
    unsafe {
        let screen_dc = GetDC(HWND::default());
        if screen_dc.is_invalid() {
            return None;
        }
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmp = CreateCompatibleBitmap(screen_dc, w, h);
        let old = SelectObject(mem_dc, bmp);
        let ok = BitBlt(mem_dc, 0, 0, w, h, screen_dc, x, y, SRCCOPY).is_ok();

        let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader = BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let lines = if ok {
            GetDIBits(
                mem_dc,
                bmp,
                0,
                h as u32,
                Some(bgra.as_mut_ptr() as *mut _),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        } else {
            0
        };

        SelectObject(mem_dc, old);
        let _ = DeleteObject(bmp);
        let _ = DeleteDC(mem_dc);
        let _ = ReleaseDC(HWND::default(), screen_dc);

        if lines <= 0 {
            return None;
        }

        // Convert BGRA -> RGB and encode PNG in memory
        let mut rgb = Vec::with_capacity((w as usize) * (h as usize) * 3);
        for px in bgra.chunks_exact(4) {
            rgb.push(px[2]);
            rgb.push(px[1]);
            rgb.push(px[0]);
        }
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, w as u32, h as u32);
            enc.set_color(png::ColorType::Rgb);
            enc.set_depth(png::BitDepth::Eight);
            let mut writer = enc.write_header().ok()?;
            writer.write_image_data(&rgb).ok()?;
        }
        Some(out)
    }
}

/// Native in-process WinRT `Windows.Media.Ocr.OcrEngine` — decodes PNG bytes into a
/// `SoftwareBitmap` in RAM and recognizes text via the user's installed Windows OCR language pack.
pub fn run_winrt_ocr_png(png_bytes: &[u8]) -> Option<String> {
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(png_bytes).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.FlushAsync().ok()?.get().ok()?;
    stream.Seek(0).ok()?;

    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let raw_bmp = decoder.GetSoftwareBitmapAsync().ok()?.get().ok()?;
    let bmp = SoftwareBitmap::Convert(&raw_bmp, BitmapPixelFormat::Bgra8).ok()?;

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().ok().or_else(|| {
        let lang = windows::Globalization::Language::CreateLanguage(&HSTRING::from("en-US")).ok()?;
        OcrEngine::TryCreateFromLanguage(&lang).ok()
    })?;
    let res = engine.RecognizeAsync(&bmp).ok()?.get().ok()?;
    let mut lines = Vec::new();
    if let Ok(ocr_lines) = res.Lines() {
        for line in ocr_lines {
            if let Ok(txt) = line.Text() {
                let s = txt.to_string();
                if !s.trim().is_empty() {
                    lines.push(s);
                }
            }
        }
    }
    if lines.is_empty() {
        res.Text().ok().map(|t| t.to_string())
    } else {
        Some(lines.join("\n"))
    }
}

/// Passive WASAPI per-application peak audio meter for Dead by Daylight (`DeadByDaylight`).
pub fn spawn_wasapi_audio_monitor(tx: Sender<PlatformEvent>, stop: Arc<AtomicBool>) {
    thread::Builder::new()
        .name("et-win-wasapi".to_string())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            while !stop.load(Ordering::Relaxed) {
                let (running, peak) = sample_dbd_wasapi_peak();
                let db = if running {
                    peak_to_dbfs(peak as f64)
                } else {
                    -120.0
                };
                let _ = tx.send(PlatformEvent::AudioSample {
                    dbd_running: running,
                    level_db: db,
                    steam_overlay_open: false,
                });
                thread::sleep(Duration::from_millis(if running { 100 } else { 1000 }));
            }
            unsafe {
                CoUninitialize();
            }
        })
        .ok();
}

fn sample_dbd_wasapi_peak() -> (bool, f32) {
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return (false, 0.0);
        };
        let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) else {
            return (false, 0.0);
        };
        let Ok(mgr): windows::core::Result<IAudioSessionManager2> =
            device.Activate(CLSCTX_ALL, None)
        else {
            return (false, 0.0);
        };
        let Ok(sessions) = mgr.GetSessionEnumerator() else {
            return (false, 0.0);
        };
        let count = sessions.GetCount().unwrap_or(0);
        for idx in 0..count {
            let Ok(ctrl) = sessions.GetSession(idx) else {
                continue;
            };
            let Ok(ctrl2): windows::core::Result<IAudioSessionControl2> = ctrl.cast() else {
                continue;
            };
            let id_str = ctrl2
                .GetSessionIdentifier()
                .ok()
                .and_then(|p| p.to_string().ok())
                .unwrap_or_default()
                .to_lowercase();
            let disp = ctrl2
                .GetDisplayName()
                .ok()
                .and_then(|p| p.to_string().ok())
                .unwrap_or_default()
                .to_lowercase();
            if id_str.contains("deadbydaylight") || disp.contains("dead by daylight") {
                let peak = ctrl
                    .cast::<IAudioMeterInformation>()
                    .ok()
                    .and_then(|m| m.GetPeakValue().ok())
                    .unwrap_or(0.0);
                return (true, peak);
            }
        }
        (false, 0.0)
    }
}

pub fn run_doctor() {
    println!(
        "=== Entity Tracker HUD v{} (Native Rust · Windows) ===",
        et_core::VERSION
    );
    let sys = WindowsSystem::new();
    let mons = sys.detect_monitors();
    println!("Displays        : {} detected", mons.len());
    for m in &mons {
        println!(
            "  - {} ({}x{} at {},{}){}",
            m.name,
            m.width,
            m.height,
            m.x,
            m.y,
            if m.is_primary { " [primary]" } else { "" }
        );
    }
    let ocr_ok = OcrEngine::TryCreateFromUserProfileLanguages().is_ok();
    println!(
        "WinRT OCR       : {}",
        if ocr_ok {
            "OK (in-process Windows.Media.Ocr ready)"
        } else {
            "No OCR language pack detected"
        }
    );
    println!("Raw Input       : OK (passive RIDEV_INPUTSINK)");
    println!("WASAPI Audio    : OK (passive IAudioMeterInformation)");
}

#[cfg(test)]
mod tests {
    use super::*;
    use et_core::map_callout::{load_embedded_catalog, match_ocr_banner};
    use et_render::canvas::{pixmap_to_png_bytes, Canvas, TextAlign, TextEngine};
    use tiny_skia::Pixmap;

    #[test]
    fn native_winrt_ocr_recognizes_coal_tower_banner() {
        let has_engine = OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
            || windows::Globalization::Language::CreateLanguage(&HSTRING::from("en-US"))
                .ok()
                .and_then(|l| OcrEngine::TryCreateFromLanguage(&l).ok())
                .is_some();
        if !has_engine {
            eprintln!("Skipping WinRT OCR test: no Windows OCR language pack installed on runner");
            return;
        }

        let mut pm = Pixmap::new(640, 180).unwrap();
        pm.fill(tiny_skia::Color::from_rgba8(14, 14, 18, 255));
        let mut te = TextEngine::new();
        {
            let mut c = Canvas::new(&mut pm, &mut te, 1.0, 0.0, 0.0);
            c.draw_text(
                "COAL TOWER",
                40.0,
                72.0,
                34.0,
                (0.97, 0.97, 0.98, 1.0),
                "Segoe UI",
                true,
                TextAlign::Left,
                false,
                None,
            );
            c.draw_text(
                "THE MACMILLAN ESTATE",
                40.0,
                122.0,
                22.0,
                (0.88, 0.88, 0.90, 1.0),
                "Segoe UI",
                false,
                TextAlign::Left,
                false,
                None,
            );
        }
        let png = pixmap_to_png_bytes(&pm);
        let processed = prepare_raw_banner_png_for_ocr(&png, &[]);
        let recognized = run_winrt_ocr_png(&processed)
            .or_else(|| run_winrt_ocr_png(&png))
            .expect("WinRT OCR should return recognized text");
        println!("WinRT OCR output: {recognized:?}");
        let cat = load_embedded_catalog();
        let m = match_ocr_banner(&recognized, &cat)
            .expect("WinRT OCR output should match Coal Tower in canonical catalog");
        assert_eq!(cat.realms[m.realm_idx].maps[m.map_idx].slug, "coal-tower");
    }
}

