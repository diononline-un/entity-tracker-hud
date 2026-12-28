//! GitHub Releases updater with HTTPS host allowlist, SHA-256 verification & zip-slip guard (1:1 parity with updater.py).

use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::VERSION;

pub const GITHUB_REPO: &str = "diononline-un/entity-tracker-hud";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/diononline-un/entity-tracker-hud/releases/latest";
pub const RELEASES_PAGE_URL: &str =
    "https://github.com/diononline-un/entity-tracker-hud/releases/latest";

pub const ALLOWED_DOWNLOAD_HOSTS: &[&str] = &[
    "api.github.com",
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "codeload.github.com",
];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_url: String,
    pub release_name: String,
    pub release_notes: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub sha256_url: String,
    pub published_at: String,
    pub error: String,
}

pub fn parse_version(raw: &str) -> (u32, u32, u32) {
    let trimmed = raw.trim();
    let start = trimmed
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(trimmed.len());
    let rest = &trimmed[start..];
    let mut nums = [0u32; 3];
    for (idx, part) in rest.split('.').take(3).enumerate() {
        let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
        nums[idx] = digits.parse::<u32>().unwrap_or(0);
    }
    (nums[0], nums[1], nums[2])
}

pub fn is_newer_version(latest: &str, current: &str) -> bool {
    parse_version(latest) > parse_version(current)
}

pub fn validate_release_url(url: &str) -> Result<String, String> {
    let trimmed = url.trim();
    let Some(rest) = trimmed.strip_prefix("https://") else {
        return Err(format!("Refusing non-HTTPS update URL: {url}"));
    };
    let host = rest
        .split(['/', ':', '?', '#'])
        .next()
        .unwrap_or("")
        .to_lowercase();
    if !ALLOWED_DOWNLOAD_HOSTS.contains(&host.as_str()) {
        return Err(format!("Refusing untrusted update host: {host}"));
    }
    Ok(trimmed.to_string())
}

pub fn parse_sha256sums(text: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    for line in text.lines() {
        let t = line.trim();
        let mut parts = t.splitn(2, char::is_whitespace);
        if let (Some(hash), Some(rest)) = (parts.next(), parts.next()) {
            if hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                let raw_name = rest.trim().trim_start_matches('*');
                if let Some(fname) = Path::new(raw_name).file_name().and_then(|s| s.to_str()) {
                    out.insert(fname.to_string(), hash.to_lowercase());
                }
            }
        }
    }
    out
}

pub fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("Failed opening file for sha256: {e}"))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = f
            .read(&mut buf)
            .map_err(|e| format!("Failed reading file for sha256: {e}"))?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{b:02x}")).collect())
}

pub fn select_platform_asset<'a>(
    assets: &'a [Value],
    is_win: bool,
    prefer_msi: bool,
) -> (Option<&'a Value>, String) {
    let preferred: &[&str] = if is_win && prefer_msi {
        &[
            "EntityTrackerHUD-x64.msi",
            "entity-tracker-hud-x64.msi",
            "entity-tracker-hud-windows-x64.zip",
            "dbd-input-overlay-windows-x64.zip",
        ]
    } else if is_win {
        &[
            "entity-tracker-hud-windows-x64.zip",
            "dbd-input-overlay-windows-x64.zip",
            "EntityTrackerHUD-x64.msi",
        ]
    } else {
        &[
            "entity-tracker-hud-linux-x86_64.tar.gz",
            "dbd-input-overlay-linux-x86_64.tar.gz",
        ]
    };
    let suffixes: &[&str] = if is_win && prefer_msi {
        &[".msi", ".zip"]
    } else if is_win {
        &[".zip", ".msi"]
    } else {
        &[".tar.gz"]
    };

    let mut by_name: HashMap<&str, &Value> = HashMap::new();
    for a in assets {
        if let Some(name) = a.get("name").and_then(|v| v.as_str()) {
            by_name.insert(name, a);
        }
    }
    let sha_url = by_name
        .get("SHA256SUMS.txt")
        .and_then(|v| v.get("browser_download_url"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    for &name in preferred {
        if let Some(&asset) = by_name.get(name) {
            return (Some(asset), sha_url);
        }
    }
    for &suf in suffixes {
        for (&name, &asset) in &by_name {
            if name.to_lowercase().ends_with(suf) {
                return (Some(asset), sha_url);
            }
        }
    }
    (None, sha_url)
}

pub fn safe_join_member(dest: &Path, rel: &Path) -> Result<PathBuf, String> {
    let mut clean = PathBuf::from(dest);
    for comp in rel.components() {
        match comp {
            Component::Normal(p) => clean.push(p),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe archive path traversal blocked: {}", rel.display()));
            }
        }
    }
    Ok(clean)
}

pub fn safe_extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("Failed opening zip: {e}"))?;
    let mut zf = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;
    for i in 0..zf.len() {
        let mut entry = zf.by_index(i).map_err(|e| format!("Zip entry error: {e}"))?;
        let rel = Path::new(entry.name());
        let out_path = safe_join_member(dest, rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("Dir create error: {e}"))?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Parent dir error: {e}"))?;
            }
            let mut out = File::create(&out_path).map_err(|e| format!("File create error: {e}"))?;
            io::copy(&mut entry, &mut out).map_err(|e| format!("Zip extract error: {e}"))?;
        }
    }
    Ok(())
}

pub fn safe_extract_tar_gz(archive: &Path, dest: &Path) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("Failed opening tar.gz: {e}"))?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar_archive = tar::Archive::new(gz);
    for entry_res in tar_archive
        .entries()
        .map_err(|e| format!("Invalid tar archive: {e}"))?
    {
        let mut entry = entry_res.map_err(|e| format!("Tar entry error: {e}"))?;
        let etype = entry.header().entry_type();
        if etype.is_symlink() || etype.is_hard_link() {
            return Err("Unsafe symlink in update archive blocked".to_string());
        }
        let rel = entry
            .path()
            .map_err(|e| format!("Invalid tar path: {e}"))?
            .into_owned();
        let out_path = safe_join_member(dest, &rel)?;
        if etype.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("Dir create error: {e}"))?;
        } else if etype.is_file() {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Parent dir error: {e}"))?;
            }
            let mut out = File::create(&out_path).map_err(|e| format!("File create error: {e}"))?;
            io::copy(&mut entry, &mut out).map_err(|e| format!("Tar extract error: {e}"))?;
        }
    }
    Ok(())
}

pub fn check_for_update(current_version: &str) -> UpdateInfo {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(6))
        .build();
    let resp = agent
        .get(LATEST_RELEASE_API)
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", &format!("entity-tracker-hud/{VERSION}"))
        .call();

    let data: Value = match resp {
        Ok(r) => match r.into_json() {
            Ok(v) => v,
            Err(e) => {
                return UpdateInfo {
                    current_version: current_version.to_string(),
                    latest_version: current_version.to_string(),
                    update_available: false,
                    release_url: RELEASES_PAGE_URL.to_string(),
                    release_name: String::new(),
                    release_notes: String::new(),
                    asset_name: String::new(),
                    asset_url: String::new(),
                    asset_size: 0,
                    sha256_url: String::new(),
                    published_at: String::new(),
                    error: format!("Update check failed: {e}"),
                };
            }
        },
        Err(e) => {
            return UpdateInfo {
                current_version: current_version.to_string(),
                latest_version: current_version.to_string(),
                update_available: false,
                release_url: RELEASES_PAGE_URL.to_string(),
                release_name: String::new(),
                release_notes: String::new(),
                asset_name: String::new(),
                asset_url: String::new(),
                asset_size: 0,
                sha256_url: String::new(),
                published_at: String::new(),
                error: format!("Update check failed: {e}"),
            };
        }
    };

    let tag = data
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let latest_ver = tag.trim_start_matches(['v', 'V']);
    let latest_ver = if latest_ver.is_empty() {
        current_version
    } else {
        latest_ver
    };
    let assets = data
        .get("assets")
        .and_then(|v| v.as_array())
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let (chosen, sha_url) = select_platform_asset(assets, cfg!(windows), cfg!(windows));
    let notes_raw = data.get("body").and_then(|v| v.as_str()).unwrap_or("");
    let notes = notes_raw.lines().take(4).collect::<Vec<_>>().join("\n");

    UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_ver.to_string(),
        update_available: is_newer_version(latest_ver, current_version),
        release_url: data
            .get("html_url")
            .and_then(|v| v.as_str())
            .unwrap_or(RELEASES_PAGE_URL)
            .to_string(),
        release_name: data
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or(tag)
            .to_string(),
        release_notes: notes,
        asset_name: chosen
            .and_then(|c| c.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        asset_url: chosen
            .and_then(|c| c.get("browser_download_url"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        asset_size: chosen
            .and_then(|c| c.get("size"))
            .and_then(|v| v.as_u64())
            .unwrap_or(0),
        sha256_url: sha_url,
        published_at: data
            .get("published_at")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        error: String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_allowlist_and_sha_parsing_match_python() {
        assert_eq!(parse_version("v0.10.0"), (0, 10, 0));
        assert!(is_newer_version("0.10.0", "0.9.0"));
        assert!(!is_newer_version("0.10.0", "0.10.0"));
        assert!(validate_release_url("https://github.com/diononline-un/entity-tracker-hud/releases/latest").is_ok());
        assert!(validate_release_url("http://github.com/x").is_err());
        assert!(validate_release_url("https://evil.example.com/a.zip").is_err());
        assert!(safe_join_member(Path::new("/tmp/x"), Path::new("../../etc/passwd")).is_err());
    }
}
