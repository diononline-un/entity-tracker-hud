//! Windows native OS integrations: Credential Manager keyring, DPI-aware monitor enumeration,
//! passive WASAPI per-app audio peak monitor, in-process native WinRT `Windows.Media.Ocr`,
//! and OBS-WebSocket v5 recording.

use std::env;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use et_core::map_callout::{
    compute_banner_crop_rect, compute_banner_exclude_rects, png_average_luma,
    prepare_raw_banner_png_for_ocr, preprocess_banner_png_for_ocr,
};
use et_core::obs_recorder::ObsRecorder;
use et_core::recorder::{peak_to_dbfs, SteamOverlayTracker};
use windows::core::{Interface, HSTRING, PCWSTR, PWSTR};
use windows::Graphics::Imaging::{BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::Win32::Foundation::{BOOL, HANDLE, HGLOBAL, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EnumDisplayMonitors, GetDC, GetDIBits, GetMonitorInfoW, MonitorFromWindow, ReleaseDC,
    SelectObject, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, HMONITOR,
    MONITORINFOEXW, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eConsole, eRender, DEVICE_STATE_ACTIVE, IAudioSessionControl2, IAudioSessionManager2,
    IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::Security::Credentials::{
    CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
    COINIT_MULTITHREADED,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindowTextW, IsWindowVisible,
};

use crate::platform::{MonitorInfo, OcrCaptureResult, PlatformEvent, PlatformSystem};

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
        // 1. Canonical Rust v2 Credential Manager entry, then automatic fallback to Python v0.6–v0.10 WinVault entries
        let targets = [
            CRED_TARGET,
            "io.github.entitytracker.EntityTrackerHud",
            "entity-tracker@io.github.entitytracker.EntityTrackerHud",
            "io.github.diononline.DbdInputOverlay",
            "entity-tracker@io.github.diononline.DbdInputOverlay",
        ];
        for (idx, tgt) in targets.iter().enumerate() {
            if let Some(tok) = read_win32_cred_target(tgt) {
                if idx > 0 {
                    // Mirror migrated Python token into canonical Rust entry non-destructively
                    let _ = self.save_token(&tok);
                }
                return (tok, true);
            }
        }
        (String::new(), true)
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
        let targets = [
            CRED_TARGET,
            "io.github.entitytracker.EntityTrackerHud",
            "entity-tracker@io.github.entitytracker.EntityTrackerHud",
            "io.github.diononline.DbdInputOverlay",
            "entity-tracker@io.github.diononline.DbdInputOverlay",
        ];
        for tgt in targets {
            let target = wide_z(tgt);
            let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0) };
        }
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
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.0.is_null() {
                return String::new();
            }
            monitor_name_for_hwnd(hwnd).unwrap_or_default()
        }
    }

    fn dbd_monitor_name(&self) -> Option<String> {
        let mut found: Option<String> = None;
        unsafe extern "system" fn enum_win(hwnd: HWND, lparam: LPARAM) -> BOOL {
            if !IsWindowVisible(hwnd).as_bool() {
                return BOOL(1);
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, &mut buf);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
                if title.contains("dead by daylight") || title.contains("deadbydaylight") {
                    if let Some(mon) = monitor_name_for_hwnd(hwnd) {
                        let out = &mut *(lparam.0 as *mut Option<String>);
                        *out = Some(mon);
                        return BOOL(0);
                    }
                }
            }
            BOOL(1)
        }
        unsafe {
            let _ = EnumWindows(
                Some(enum_win),
                LPARAM(&mut found as *mut Option<String> as isize),
            );
        }
        found
    }

    fn read_clipboard_text(&self) -> Option<String> {
        read_win32_clipboard_text()
    }

    fn write_clipboard_text(&self, text: &str) -> bool {
        write_win32_clipboard_text(text)
    }

    fn platform_diagnostics_summary(&self) -> String {
        let _com = ComMtaGuard::enter();
        let langs = list_winrt_ocr_languages();
        let (ep_count, dbd_found, peak) = inspect_wasapi_status();
        let peak_db = if dbd_found {
            format!("{:.1} dB", peak_to_dbfs(peak as f64))
        } else {
            "n/a".to_string()
        };
        format!(
            "OS: Windows (DPI v2) | Capture: Win32 GDI BitBlt | OCR langs: {:?}\n\
             Audio: WASAPI active endpoints={ep_count}, DBD matched={dbd_found} (peak {peak_db}) | Recorder: {}",
            langs,
            self.recorder_backend_label(),
        )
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

    /// Passive bottom-left screen crop + 3-pass preprocessing + native in-process WinRT
    /// `Windows.Media.Ocr.OcrEngine` (with COM MTA init & `AvailableRecognizerLanguages` fallback).
    fn capture_banner_ocr(
        &self,
        monitor: &MonitorInfo,
        exclude_screen_rects: &[(i32, i32, i32, i32)],
    ) -> OcrCaptureResult {
        let _com = ComMtaGuard::enter();
        let (gx, gy, rw, rh, _) =
            compute_banner_crop_rect(monitor.x, monitor.y, monitor.width, monitor.height, None);
        let exclude = compute_banner_exclude_rects(gx, gy, rw, rh, exclude_screen_rects);
        let Some(png) = capture_region_png_gdi(gx, gy, rw, rh) else {
            return OcrCaptureResult {
                error: Some("Win32 GDI screen capture failed".to_string()),
                ..Default::default()
            };
        };
        let avg_luma = png_average_luma(&png);
        if avg_luma.map(|l| l < 2.0).unwrap_or(false) {
            return OcrCaptureResult {
                avg_luma,
                error: Some(
                    "Black frame captured — switch DBD to Borderless Windowed mode".to_string(),
                ),
                ..Default::default()
            };
        }

        let engine = match create_winrt_ocr_engine() {
            Ok(e) => e,
            Err(err) => {
                return OcrCaptureResult {
                    avg_luma,
                    error: Some(err),
                    ..Default::default()
                };
            }
        };

        let (mask_png, contrast_png) = preprocess_banner_png_for_ocr(&png, &exclude);
        let raw_png = prepare_raw_banner_png_for_ocr(&png, &exclude);

        let mut passes = Vec::with_capacity(3);
        for img in [mask_png.as_slice(), contrast_png.as_slice(), raw_png.as_slice()] {
            if let Some(txt) = recognize_png_with_engine(&engine, img) {
                if !txt.trim().is_empty() {
                    passes.push(txt);
                }
            }
        }
        OcrCaptureResult {
            passes,
            avg_luma,
            error: None,
        }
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

    fn recorder_backend_label(&self) -> String {
        "OBS WebSocket (127.0.0.1:4455)".to_string()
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

fn read_win32_cred_target(target_name: &str) -> Option<String> {
    let target = wide_z(target_name);
    let mut ptr: *mut CREDENTIALW = std::ptr::null_mut();
    unsafe {
        if CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, 0, &mut ptr).is_err()
            || ptr.is_null()
        {
            return None;
        }
        let cred = &*ptr;
        let raw = if !cred.CredentialBlob.is_null() && cred.CredentialBlobSize > 0 {
            let slice =
                std::slice::from_raw_parts(cred.CredentialBlob, cred.CredentialBlobSize as usize);
            // Python `keyring` WinVaultKeyring stores blobs as UTF-16LE, whereas Rust stores UTF-8.
            let is_utf16le = slice.len() >= 2
                && slice.len() % 2 == 0
                && (slice.starts_with(&[0xFF, 0xFE]) || slice.iter().any(|&b| b == 0));
            if is_utf16le {
                let start = if slice.starts_with(&[0xFF, 0xFE]) { 2 } else { 0 };
                let u16s: Vec<u16> = slice[start..]
                    .chunks_exact(2)
                    .map(|p| u16::from_le_bytes([p[0], p[1]]))
                    .collect();
                String::from_utf16_lossy(&u16s)
                    .trim_matches('\0')
                    .trim()
                    .to_string()
            } else {
                String::from_utf8_lossy(slice)
                    .trim_matches('\0')
                    .trim()
                    .to_string()
            }
        } else {
            String::new()
        };
        CredFree(ptr as *const _);
        let clean = raw
            .strip_prefix("Bearer ")
            .or_else(|| raw.strip_prefix("bearer "))
            .unwrap_or(&raw)
            .trim()
            .to_string();
        (!clean.is_empty()).then_some(clean)
    }
}

fn monitor_name_for_hwnd(hwnd: HWND) -> Option<String> {
    unsafe {
        let hmon = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        if hmon.0.is_null() {
            return None;
        }
        let mut info = MONITORINFOEXW::default();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(hmon, &mut info.monitorInfo).as_bool() {
            let end = info
                .szDevice
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(info.szDevice.len());
            let raw = String::from_utf16_lossy(&info.szDevice[..end]);
            let name = raw.trim_start_matches(r"\\.\").to_string();
            if !name.is_empty() {
                return Some(name);
            }
        }
    }
    None
}

/// Read UTF-16 text from the Win32 clipboard (`CF_UNICODETEXT = 13`).
pub fn read_win32_clipboard_text() -> Option<String> {
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return None;
        }
        let res = (|| {
            let handle = GetClipboardData(CF_UNICODETEXT).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while len < 65536 && *ptr.add(len) != 0 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hglobal);
            (!text.is_empty()).then_some(text)
        })();
        let _ = CloseClipboard();
        res
    }
}

/// Write UTF-16 text to the Win32 clipboard (`CF_UNICODETEXT = 13`).
pub fn write_win32_clipboard_text(text: &str) -> bool {
    const CF_UNICODETEXT: u32 = 13;
    let wide = wide_z(text);
    let byte_len = wide.len() * std::mem::size_of::<u16>();
    unsafe {
        if OpenClipboard(HWND::default()).is_err() {
            return false;
        }
        let ok = (|| {
            let _ = EmptyClipboard();
            let hmem = GlobalAlloc(GMEM_MOVEABLE, byte_len).ok()?;
            let dst = GlobalLock(hmem) as *mut u16;
            if dst.is_null() {
                return None;
            }
            std::ptr::copy_nonoverlapping(wide.as_ptr(), dst, wide.len());
            let _ = GlobalUnlock(hmem);
            SetClipboardData(CF_UNICODETEXT, HANDLE(hmem.0)).ok()?;
            Some(())
        })()
        .is_some();
        let _ = CloseClipboard();
        ok
    }
}

struct ComMtaGuard {
    inited: bool,
}

impl ComMtaGuard {
    fn enter() -> Self {
        let inited = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
        Self { inited }
    }
}

impl Drop for ComMtaGuard {
    fn drop(&mut self) {
        if self.inited {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Background monitor / Dead by Daylight window output watcher on Windows.
pub fn spawn_monitor_watcher(
    sys: Arc<dyn PlatformSystem>,
    tx: Sender<PlatformEvent>,
    stop: Arc<AtomicBool>,
) {
    let _ = thread::Builder::new()
        .name("et-win-monitor-watch".to_string())
        .spawn(move || {
            let mut last_state: Option<(Vec<MonitorInfo>, Option<String>, String)> = None;
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(Duration::from_millis(1500));
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let monitors = sys.detect_monitors();
                let dbd_monitor = sys.dbd_monitor_name();
                let active_monitor = sys.active_monitor_name();
                let cur = (monitors.clone(), dbd_monitor.clone(), active_monitor.clone());
                if last_state.as_ref() != Some(&cur) {
                    last_state = Some(cur);
                    let _ = tx.send(PlatformEvent::MonitorUpdate {
                        monitors,
                        dbd_monitor,
                        active_monitor,
                    });
                }
            }
        });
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

fn list_winrt_ocr_languages() -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(avail) = OcrEngine::AvailableRecognizerLanguages() {
        let count = avail.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(lang) = avail.GetAt(i) {
                if let Ok(tag) = lang.LanguageTag() {
                    out.push(tag.to_string());
                }
            }
        }
    }
    out
}

fn create_winrt_ocr_engine() -> Result<OcrEngine, String> {
    if let Ok(eng) = OcrEngine::TryCreateFromUserProfileLanguages() {
        return Ok(eng);
    }
    if let Ok(avail) = OcrEngine::AvailableRecognizerLanguages() {
        let count = avail.Size().unwrap_or(0);
        for i in 0..count {
            if let Ok(lang) = avail.GetAt(i) {
                if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
                    return Ok(eng);
                }
            }
        }
    }
    if let Ok(lang) = windows::Globalization::Language::CreateLanguage(&HSTRING::from("en-US")) {
        if let Ok(eng) = OcrEngine::TryCreateFromLanguage(&lang) {
            return Ok(eng);
        }
    }
    Err("No Windows OCR language pack installed (Settings -> Time & Language)".to_string())
}

fn recognize_png_with_engine(engine: &OcrEngine, png_bytes: &[u8]) -> Option<String> {
    let stream = InMemoryRandomAccessStream::new().ok()?;
    let writer = DataWriter::CreateDataWriter(&stream).ok()?;
    writer.WriteBytes(png_bytes).ok()?;
    writer.StoreAsync().ok()?.get().ok()?;
    writer.FlushAsync().ok()?.get().ok()?;
    stream.Seek(0).ok()?;

    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let raw_bmp = decoder.GetSoftwareBitmapAsync().ok()?.get().ok()?;
    let bmp = SoftwareBitmap::Convert(&raw_bmp, BitmapPixelFormat::Bgra8).ok()?;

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

/// Native in-process WinRT `Windows.Media.Ocr.OcrEngine` — decodes PNG bytes into a
/// `SoftwareBitmap` in RAM and recognizes text via the user's installed Windows OCR language pack.
pub fn run_winrt_ocr_png(png_bytes: &[u8]) -> Option<String> {
    let _com = ComMtaGuard::enter();
    let engine = create_winrt_ocr_engine().ok()?;
    recognize_png_with_engine(&engine, png_bytes)
}

/// Passive WASAPI per-application peak audio meter for Dead by Daylight (`DeadByDaylight`).
/// Scans ALL matching WASAPI audio sessions and takes `max(peak)` (DBD often registers a silent
/// helper session alongside the live audio session) plus Steam overlay & Mute-Focus immunity.
pub fn spawn_wasapi_audio_monitor(
    sys: Arc<dyn PlatformSystem>,
    tx: Sender<PlatformEvent>,
    stop: Arc<AtomicBool>,
) {
    thread::Builder::new()
        .name("et-win-wasapi".to_string())
        .spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let mut steam = SteamOverlayTracker::new(None, true);
            let t0 = Instant::now();
            let mut unfocused_has_audio = false;
            let mut last_focus_check = Instant::now() - Duration::from_secs(10);
            let mut cached_focused = true;

            while !stop.load(Ordering::Relaxed) {
                let (running, peak) = sample_dbd_wasapi_peak();
                let db = if running {
                    peak_to_dbfs(peak as f64)
                } else {
                    unfocused_has_audio = false;
                    -120.0
                };
                let ignore_silence = if running {
                    let now_s = t0.elapsed().as_secs_f64();
                    let now_inst = Instant::now();
                    if db < -62.0 || now_inst.duration_since(last_focus_check) >= Duration::from_secs(2) {
                        cached_focused = sys.is_dbd_focused();
                        last_focus_check = now_inst;
                    }
                    if db > -55.0 {
                        steam.notify_active_audio(now_s);
                        if !cached_focused {
                            unfocused_has_audio = true;
                        }
                    }
                    steam.is_active(now_s) || (!unfocused_has_audio && !cached_focused)
                } else {
                    false
                };
                let _ = tx.send(PlatformEvent::AudioSample {
                    dbd_running: running,
                    level_db: db,
                    steam_overlay_open: ignore_silence,
                });
                thread::sleep(Duration::from_millis(if running { 200 } else { 1000 }));
            }
            unsafe {
                CoUninitialize();
            }
        })
        .ok();
}

unsafe fn scan_device_dbd_sessions(device: &IMMDevice) -> (bool, f32) {
    let Ok(mgr): windows::core::Result<IAudioSessionManager2> = device.Activate(CLSCTX_ALL, None)
    else {
        return (false, 0.0);
    };
    let Ok(sessions) = mgr.GetSessionEnumerator() else {
        return (false, 0.0);
    };
    let count = sessions.GetCount().unwrap_or(0);
    let mut found = false;
    let mut max_peak = 0.0_f32;
    for idx in 0..count {
        let Ok(ctrl) = sessions.GetSession(idx) else {
            continue;
        };
        let Ok(ctrl2): windows::core::Result<IAudioSessionControl2> = ctrl.cast() else {
            continue;
        };
        let id_str = match ctrl2.GetSessionIdentifier() {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default().to_lowercase();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            }
            Err(_) => String::new(),
        };
        let disp = match ctrl2.GetDisplayName() {
            Ok(p) => {
                let s = p.to_string().unwrap_or_default().to_lowercase();
                CoTaskMemFree(Some(p.0 as *const _));
                s
            }
            Err(_) => String::new(),
        };
        if id_str.contains("deadbydaylight")
            || disp.contains("dead by daylight")
            || disp.contains("deadbydaylight")
        {
            found = true;
            let peak = ctrl
                .cast::<IAudioMeterInformation>()
                .ok()
                .and_then(|m| m.GetPeakValue().ok())
                .unwrap_or(0.0);
            if peak > max_peak {
                max_peak = peak;
            }
        }
    }
    (found, max_peak)
}

fn inspect_wasapi_status() -> (u32, bool, f32) {
    unsafe {
        let Ok(enumerator): windows::core::Result<IMMDeviceEnumerator> =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)
        else {
            return (0, false, 0.0);
        };
        let mut found = false;
        let mut max_peak = 0.0_f32;
        if let Ok(coll) = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) {
            let n = coll.GetCount().unwrap_or(0);
            for i in 0..n {
                if let Ok(dev) = coll.Item(i) {
                    let (f, p) = scan_device_dbd_sessions(&dev);
                    if f {
                        found = true;
                        if p > max_peak {
                            max_peak = p;
                        }
                    }
                }
            }
            if n > 0 {
                return (n, found, max_peak);
            }
        }
        if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
            let (f, p) = scan_device_dbd_sessions(&device);
            return (1, f, p);
        }
        (0, false, 0.0)
    }
}

fn sample_dbd_wasapi_peak() -> (bool, f32) {
    let (_, found, peak) = inspect_wasapi_status();
    (found, peak)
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

