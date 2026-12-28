//! Recording Highlight Bookmarks & Auto-Clip Sidecar Metadata (100% local & passive).
//!
//! Lets players press a hotkey (default `F7`) mid-trial to stamp an exact highlight
//! timestamp (with detected OCR map, active chase duration, and moonwalk streak), and
//! writes structured `.meta.json` sidecar files + optional descriptive clip filenames
//! once a recording finishes and/or syncs with the Entity Tracker API.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HighlightBookmark {
    pub offset_sec: f64,
    pub clock: String,
    pub wall_utc: String,
    pub map_name: Option<String>,
    pub chase_sec: Option<f64>,
    pub moonwalk_streak: u32,
    pub label: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ClipMetadataSidecar {
    pub version: &'static str,
    pub recording_file: String,
    pub started_utc: String,
    pub ended_utc: String,
    pub duration_sec: f64,
    pub map_name: Option<String>,
    pub api_match_id: Option<String>,
    pub api_role: Option<String>,
    pub api_result: Option<String>,
    pub api_kills: Option<i64>,
    pub api_killer_name: Option<String>,
    pub chase_count: usize,
    pub best_chase_sec: f64,
    pub best_moonwalk_streak: u32,
    pub bookmarks: Vec<HighlightBookmark>,
}

/// Convert arbitrary map/killer/role names into a safe ASCII filename slug (`Coal-Tower`).
pub fn sanitize_clip_slug(raw: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in raw.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if matches!(ch, ' ' | '-' | '_' | '/' | ':' | '.' | '\'') && !out.is_empty() && !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    while out.ends_with('-') {
        out.pop();
    }
    if out.len() > 42 {
        out.truncate(42);
        while out.ends_with('-') {
            out.pop();
        }
    }
    out
}

/// Build a descriptive, non-clobbering renamed path next to `video_path` (e.g.
/// `2026-12-28_22-14_Coal-Tower_Killer_4K.mp4`). Returns `None` if no extra tags exist.
pub fn build_tagged_clip_path(
    video_path: &Path,
    map_name: Option<&str>,
    role: Option<&str>,
    result: Option<&str>,
    kills: Option<i64>,
) -> Option<PathBuf> {
    let parent = video_path.parent()?;
    let stem = video_path.file_stem()?.to_string_lossy();
    let ext = video_path.extension()?.to_string_lossy();

    let mut tags: Vec<String> = Vec::new();
    if let Some(m) = map_name {
        let slug = sanitize_clip_slug(m);
        if !slug.is_empty() && !stem.to_lowercase().contains(&slug.to_lowercase()) {
            tags.push(slug);
        }
    }
    if let Some(r) = role {
        let r_slug = match r.trim().to_lowercase().as_str() {
            "killer" => "Killer",
            "survivor" => "Survivor",
            _ => "",
        };
        if !r_slug.is_empty() {
            tags.push(r_slug.to_string());
        }
    }
    if let Some(k) = kills.filter(|&k| k >= 0 && k <= 8) {
        if role.map(|r| r.eq_ignore_ascii_case("killer")).unwrap_or(false) {
            tags.push(format!("{k}K"));
        }
    } else if let Some(res) = result {
        let res_slug = match res.trim().to_lowercase().as_str() {
            "win" => "Win",
            "draw" => "Draw",
            "loss" => "Loss",
            _ => "",
        };
        if !res_slug.is_empty() {
            tags.push(res_slug.to_string());
        }
    }

    if tags.is_empty() {
        return None;
    }

    let base_name = format!("{stem}_{}", tags.join("_"));
    let mut candidate = parent.join(format!("{base_name}.{ext}"));
    let mut n = 2u32;
    while candidate.exists() && candidate != video_path {
        candidate = parent.join(format!("{base_name}_{n}.{ext}"));
        n += 1;
    }
    if candidate == video_path {
        None
    } else {
        Some(candidate)
    }
}

/// Write a `<video_stem>.meta.json` sidecar file next to a completed recording.
pub fn write_sidecar_json(video_path: &Path, meta: &ClipMetadataSidecar) -> io::Result<PathBuf> {
    let parent = video_path.parent().unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(parent)?;
    let stem = video_path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "recording".to_string());
    let sidecar_path = parent.join(format!("{stem}.meta.json"));
    let body = serde_json::to_string_pretty(meta)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    fs::write(&sidecar_path, body)?;
    Ok(sidecar_path)
}

/// Append a single highlight bookmark line to `entity-tracker-bookmarks.jsonl` inside `video_dir`.
pub fn append_global_bookmark_log(video_dir: &Path, bm: &HighlightBookmark) -> io::Result<PathBuf> {
    fs::create_dir_all(video_dir)?;
    let log_path = video_dir.join("entity-tracker-bookmarks.jsonl");
    let line = serde_json::to_string(bm)
        .map_err(|e| io::Error::new(io::ErrorKind::Other, e.to_string()))?;
    let mut f = OpenOptions::new().create(true).append(true).open(&log_path)?;
    writeln!(f, "{line}")?;
    Ok(log_path)
}

/// Find the most recently modified `.mp4` / `.mkv` recording file inside `video_dir`
/// modified within `max_age_sec` of now.
pub fn find_latest_recording(video_dir: &Path, max_age_sec: u64) -> Option<PathBuf> {
    let entries = fs::read_dir(video_dir).ok()?;
    let now = std::time::SystemTime::now();
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "mp4" | "mkv" | "mov" | "webm") {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        let Ok(mtime) = meta.modified() else { continue };
        let age = now.duration_since(mtime).map(|d| d.as_secs()).unwrap_or(u64::MAX);
        if age > max_age_sec {
            continue;
        }
        if best.as_ref().map(|(t, _)| mtime > *t).unwrap_or(true) {
            best = Some((mtime, path));
        }
    }
    best.map(|(_, p)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slug_and_tagged_clip_paths_are_safe() {
        assert_eq!(sanitize_clip_slug("Coal Tower I"), "Coal-Tower-I");
        assert_eq!(sanitize_clip_slug("../Mother's Dwelling: A"), "Mother-s-Dwelling-A");

        let dir = std::env::temp_dir().join("et_bookmarks_test");
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let src = dir.join("2026-12-28_22-14.mp4");
        fs::write(&src, b"dummy").unwrap();

        let tagged = build_tagged_clip_path(
            &src,
            Some("Coal Tower"),
            Some("killer"),
            Some("win"),
            Some(4),
        )
        .unwrap();
        assert_eq!(
            tagged.file_name().unwrap().to_str().unwrap(),
            "2026-12-28_22-14_Coal-Tower_Killer_4K.mp4"
        );

        let bm = HighlightBookmark {
            offset_sec: 142.5,
            clock: "02:22".to_string(),
            wall_utc: "2026-12-28T22:16:00Z".to_string(),
            map_name: Some("Coal Tower".to_string()),
            chase_sec: Some(48.3),
            moonwalk_streak: 14,
            label: "Highlight".to_string(),
        };
        let log_path = append_global_bookmark_log(&dir, &bm).unwrap();
        assert!(fs::read_to_string(&log_path).unwrap().contains("Coal Tower"));

        let sidecar = ClipMetadataSidecar {
            version: "1.0",
            recording_file: "2026-12-28_22-14_Coal-Tower_Killer_4K.mp4".to_string(),
            started_utc: "2026-12-28T22:14:00Z".to_string(),
            ended_utc: "2026-12-28T22:24:00Z".to_string(),
            duration_sec: 600.0,
            map_name: Some("Coal Tower".to_string()),
            api_match_id: Some("m_99".to_string()),
            api_role: Some("killer".to_string()),
            api_result: Some("win".to_string()),
            api_kills: Some(4),
            api_killer_name: Some("The Blight".to_string()),
            chase_count: 5,
            best_chase_sec: 64.2,
            best_moonwalk_streak: 14,
            bookmarks: vec![bm],
        };
        let sp = write_sidecar_json(&tagged, &sidecar).unwrap();
        assert!(fs::read_to_string(&sp).unwrap().contains("The Blight"));

        let _ = fs::remove_dir_all(&dir);
    }
}
