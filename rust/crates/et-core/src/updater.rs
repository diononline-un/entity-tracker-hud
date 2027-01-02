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
                let raw_name = rest.trim();
                let raw_name = raw_name.strip_prefix('*').unwrap_or(raw_name);
                if !raw_name.is_empty()
                    && !raw_name.contains('/')
                    && !raw_name.contains('\\')
                    && !raw_name.contains(':')
                {
                    out.insert(raw_name.to_string(), hash.to_lowercase());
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

pub fn select_platform_asset(
    assets: &[Value],
    is_win: bool,
    prefer_msi: bool,
) -> (Option<&Value>, String) {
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
            Component::Normal(p) => {
                if p.to_string_lossy().contains(':') {
                    return Err(format!("Unsafe Windows ADS path blocked: {}", rel.display()));
                }
                clean.push(p);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(format!("Unsafe archive path traversal blocked: {}", rel.display()));
            }
        }
    }
    Ok(clean)
}

const MAX_ARCHIVE_UNCOMPRESSED_BYTES: u64 = 250 * 1024 * 1024;
const MAX_ARCHIVE_ENTRIES: usize = 4096;

pub fn safe_extract_zip(archive: &Path, dest: &Path) -> Result<(), String> {
    safe_extract_zip_with_limit(archive, dest, MAX_ARCHIVE_UNCOMPRESSED_BYTES)
}

pub fn safe_extract_zip_with_limit(
    archive: &Path,
    dest: &Path,
    max_bytes: u64,
) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("Failed opening zip: {e}"))?;
    let mut zf = zip::ZipArchive::new(file).map_err(|e| format!("Invalid zip archive: {e}"))?;
    if zf.len() > MAX_ARCHIVE_ENTRIES {
        return Err(format!(
            "Update archive exceeds maximum entry count ({MAX_ARCHIVE_ENTRIES})"
        ));
    }
    let mut total_written = 0u64;
    for i in 0..zf.len() {
        let entry = zf.by_index(i).map_err(|e| format!("Zip entry error: {e}"))?;
        if entry
            .unix_mode()
            .is_some_and(|m| (m & 0o170000) == 0o120000)
        {
            return Err("Unsafe symlink in update archive blocked".to_string());
        }
        let rel = Path::new(entry.name());
        let out_path = safe_join_member(dest, rel)?;
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("Dir create error: {e}"))?;
        } else {
            let remaining = max_bytes.saturating_sub(total_written);
            if entry.size() > remaining {
                return Err(format!(
                    "Update archive exceeds maximum uncompressed size ({max_bytes} bytes)"
                ));
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Parent dir error: {e}"))?;
            }
            let mut out = File::create(&out_path).map_err(|e| format!("File create error: {e}"))?;
            let mut limited = entry.take(remaining.saturating_add(1));
            let copied =
                io::copy(&mut limited, &mut out).map_err(|e| format!("Zip extract error: {e}"))?;
            total_written = total_written.saturating_add(copied);
            if total_written > max_bytes {
                let _ = fs::remove_file(&out_path);
                return Err(format!(
                    "Update archive exceeds maximum uncompressed size ({max_bytes} bytes)"
                ));
            }
        }
    }
    Ok(())
}

pub fn safe_extract_tar_gz(archive: &Path, dest: &Path) -> Result<(), String> {
    safe_extract_tar_gz_with_limit(archive, dest, MAX_ARCHIVE_UNCOMPRESSED_BYTES)
}

pub fn safe_extract_tar_gz_with_limit(
    archive: &Path,
    dest: &Path,
    max_bytes: u64,
) -> Result<(), String> {
    let file = File::open(archive).map_err(|e| format!("Failed opening tar.gz: {e}"))?;
    let gz = flate2::read::GzDecoder::new(file);
    let mut tar_archive = tar::Archive::new(gz);
    let mut entry_count = 0usize;
    let mut total_written = 0u64;
    for entry_res in tar_archive
        .entries()
        .map_err(|e| format!("Invalid tar archive: {e}"))?
    {
        entry_count += 1;
        if entry_count > MAX_ARCHIVE_ENTRIES {
            return Err(format!(
                "Update archive exceeds maximum entry count ({MAX_ARCHIVE_ENTRIES})"
            ));
        }
        let entry = entry_res.map_err(|e| format!("Tar entry error: {e}"))?;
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
            let entry_size = entry.header().size().unwrap_or(u64::MAX);
            let remaining = max_bytes.saturating_sub(total_written);
            if entry_size > remaining {
                return Err(format!(
                    "Update archive exceeds maximum uncompressed size ({max_bytes} bytes)"
                ));
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent).map_err(|e| format!("Parent dir error: {e}"))?;
            }
            let mut out = File::create(&out_path).map_err(|e| format!("File create error: {e}"))?;
            let mut limited = entry.take(remaining.saturating_add(1));
            let copied =
                io::copy(&mut limited, &mut out).map_err(|e| format!("Tar extract error: {e}"))?;
            total_written = total_written.saturating_add(copied);
            if total_written > max_bytes {
                let _ = fs::remove_file(&out_path);
                return Err(format!(
                    "Update archive exceeds maximum uncompressed size ({max_bytes} bytes)"
                ));
            }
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
    let (chosen, sha_url) = select_platform_asset(
        assets,
        cfg!(windows),
        cfg!(windows) && current_exe_prefers_msi(),
    );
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

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateApplyOutcome {
    /// Binary was atomically replaced in-place; host should spawn `PathBuf` and exit cleanly.
    RestartExe(PathBuf),
    /// Signed/verified Windows MSI was downloaded; host should launch `msiexec /i <path> /passive` and exit.
    LaunchedMsi(PathBuf),
}

pub fn is_msi_install_path(exe_path: &Path) -> bool {
    let low = exe_path.to_string_lossy().to_lowercase().replace('/', "\\");
    low.contains("\\programs\\entitytrackerhud")
        || low.contains("\\program files\\entitytrackerhud")
        || low.contains("\\program files (x86)\\entitytrackerhud")
}

fn current_exe_prefers_msi() -> bool {
    std::env::current_exe()
        .map(|p| is_msi_install_path(&p))
        .unwrap_or(true)
}

const MAX_UPDATE_BYTES: u64 = 150 * 1024 * 1024;

fn random_hex_16() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    #[cfg(unix)]
    {
        File::open("/dev/urandom")
            .and_then(|mut f| f.read_exact(&mut bytes))
            .map_err(|e| format!("Failed reading OS entropy: {e}"))?;
    }
    #[cfg(not(unix))]
    {
        use std::collections::hash_map::RandomState;
        use std::hash::{BuildHasher, Hasher};
        for chunk in bytes.chunks_mut(8) {
            let v = RandomState::new().build_hasher().finish().to_ne_bytes();
            chunk.copy_from_slice(&v[..chunk.len()]);
        }
    }
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn create_dir_0700(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(path)
}

fn create_secure_temp_dir(prefix: &str) -> Result<PathBuf, String> {
    let base = std::env::temp_dir();
    for _ in 0..16 {
        let candidate = base.join(format!("{prefix}-{}", random_hex_16()?));
        match create_dir_0700(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Failed creating update temp dir: {e}")),
        }
    }
    Err("Failed creating unique update temp dir".to_string())
}

fn download_https_to_file(url: &str, dest: &Path) -> Result<(), String> {
    let safe_url = validate_release_url(url)?;
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(90))
        .redirects(5)
        .build();
    let resp = agent
        .get(&safe_url)
        .set("User-Agent", &format!("entity-tracker-hud/{VERSION}"))
        .call()
        .map_err(|e| format!("Download failed: {e}"))?;
    validate_release_url(resp.get_url())?;

    let mut reader = resp.into_reader().take(MAX_UPDATE_BYTES + 1);
    let mut out = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(dest)
        .map_err(|e| format!("Failed creating download file: {e}"))?;
    let written = io::copy(&mut reader, &mut out).map_err(|e| format!("Download write error: {e}"))?;
    if written > MAX_UPDATE_BYTES {
        let _ = fs::remove_file(dest);
        return Err("Update download exceeded maximum size limit".to_string());
    }
    Ok(())
}

pub fn find_binary_in_dir(root: &Path, candidates: &[&str]) -> Option<PathBuf> {
    let entries = fs::read_dir(root).ok()?;
    let mut subdirs = Vec::new();
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file() {
            if let Some(name) = p.file_name().and_then(|s| s.to_str()) {
                if candidates.iter().any(|c| c.eq_ignore_ascii_case(name)) {
                    return Some(p);
                }
            }
        } else if p.is_dir() {
            subdirs.push(p);
        }
    }
    for d in subdirs {
        if let Some(found) = find_binary_in_dir(&d, candidates) {
            return Some(found);
        }
    }
    None
}

pub fn apply_downloaded_update_asset(
    asset_path: &Path,
    asset_name: &str,
    expected_sha256: Option<&str>,
    current_exe: &Path,
    is_windows: bool,
) -> Result<UpdateApplyOutcome, String> {
    if fs::symlink_metadata(asset_path)
        .map_err(|e| format!("Failed inspecting update asset: {e}"))?
        .file_type()
        .is_symlink()
    {
        return Err("Refusing symlinked update asset".to_string());
    }
    let Some(raw_exp) = expected_sha256 else {
        return Err(format!(
            "Missing SHA-256 checksum for {asset_name}; aborting update"
        ));
    };
    let exp = raw_exp.trim();
    if exp.len() != 64 || !exp.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!(
            "Invalid SHA-256 checksum for {asset_name}; aborting update"
        ));
    }
    let actual = sha256_file(asset_path)?;
    if !actual.eq_ignore_ascii_case(exp) {
        return Err(format!(
            "SHA-256 verification failed for {asset_name} (expected {exp}, got {actual})"
        ));
    }

    let low = asset_name.to_lowercase();
    if is_windows && low.ends_with(".msi") {
        return Ok(UpdateApplyOutcome::LaunchedMsi(asset_path.to_path_buf()));
    }

    let parent_tmp = asset_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("extracted");
    if let Ok(meta) = fs::symlink_metadata(&parent_tmp) {
        if meta.file_type().is_symlink() {
            return Err("Refusing symlinked extract directory".to_string());
        }
        fs::remove_dir_all(&parent_tmp)
            .map_err(|e| format!("Failed cleaning extract dir: {e}"))?;
    }
    create_dir_0700(&parent_tmp).map_err(|e| format!("Failed creating extract dir: {e}"))?;

    let found_bin = if low.ends_with(".tar.gz") {
        safe_extract_tar_gz(asset_path, &parent_tmp)?;
        find_binary_in_dir(&parent_tmp, &["entity-tracker-hud"])
            .ok_or_else(|| "Archive missing entity-tracker-hud binary".to_string())?
    } else if low.ends_with(".zip") {
        safe_extract_zip(asset_path, &parent_tmp)?;
        let cands: &[&str] = if is_windows {
            &["EntityTrackerHUD.exe", "entity-tracker-hud.exe"]
        } else {
            &["entity-tracker-hud", "EntityTrackerHUD.exe"]
        };
        find_binary_in_dir(&parent_tmp, cands)
            .ok_or_else(|| "ZIP archive missing EntityTrackerHUD executable".to_string())?
    } else {
        return Err(format!("Unsupported update asset format: {asset_name}"));
    };

    let exe_dir = current_exe
        .parent()
        .ok_or_else(|| "Cannot resolve executable directory".to_string())?;
    let exe_name = current_exe
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("entity-tracker-hud");
    let staged = exe_dir.join(format!(".{exe_name}.new"));
    fs::copy(&found_bin, &staged)
        .map_err(|e| format!("Failed staging updated binary next to {}: {e}", current_exe.display()))?;

    #[cfg(unix)]
    if !is_windows {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&staged, fs::Permissions::from_mode(0o755));
    }

    if is_windows {
        let backup = current_exe.with_extension("exe.old");
        let _ = fs::remove_file(&backup);
        if current_exe.exists() {
            fs::rename(current_exe, &backup)
                .map_err(|e| format!("Failed moving running exe aside: {e}"))?;
        }
        if let Err(e) = fs::rename(&staged, current_exe) {
            let _ = fs::rename(&backup, current_exe);
            let _ = fs::remove_file(&staged);
            return Err(format!("Failed swapping updated executable: {e}"));
        }
    } else {
        fs::rename(&staged, current_exe)
            .map_err(|e| format!("Failed atomically replacing binary: {e}"))?;
    }

    let _ = fs::remove_dir_all(&parent_tmp);
    Ok(UpdateApplyOutcome::RestartExe(current_exe.to_path_buf()))
}

pub fn download_and_apply_update(
    info: &UpdateInfo,
    current_exe: &Path,
) -> Result<UpdateApplyOutcome, String> {
    if info.asset_url.trim().is_empty() || info.asset_name.trim().is_empty() {
        return Err("No downloadable release asset found for this platform".to_string());
    }
    if info.sha256_url.trim().is_empty() {
        return Err("Release is missing SHA256SUMS.txt; aborting update".to_string());
    }
    let asset_file = Path::new(&info.asset_name);
    if asset_file.components().count() != 1
        || !matches!(asset_file.components().next(), Some(Component::Normal(_)))
    {
        return Err(format!("Invalid update asset name: {}", info.asset_name));
    }
    let work_dir = create_secure_temp_dir("et-hud-update")?;

    let asset_path = work_dir.join(&info.asset_name);
    let res = (|| -> Result<UpdateApplyOutcome, String> {
        download_https_to_file(&info.asset_url, &asset_path)?;
        let sums_path = work_dir.join("SHA256SUMS.txt");
        download_https_to_file(&info.sha256_url, &sums_path)?;
        let txt = fs::read_to_string(&sums_path)
            .map_err(|e| format!("Failed reading SHA256SUMS.txt: {e}"))?;
        let map = parse_sha256sums(&txt);
        let Some(expected_sha) = map.get(&info.asset_name) else {
            return Err(format!(
                "SHA256SUMS.txt does not contain checksum for {}",
                info.asset_name
            ));
        };
        apply_downloaded_update_asset(
            &asset_path,
            &info.asset_name,
            Some(expected_sha.as_str()),
            current_exe,
            cfg!(windows),
        )
    })();
    if !matches!(res, Ok(UpdateApplyOutcome::LaunchedMsi(_))) {
        let _ = fs::remove_dir_all(&work_dir);
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn semver_allowlist_and_sha_parsing_match_python() {
        assert_eq!(parse_version("v0.10.0"), (0, 10, 0));
        assert!(is_newer_version("0.10.0", "0.9.0"));
        assert!(!is_newer_version("0.10.0", "0.10.0"));
        assert!(validate_release_url(
            "https://github.com/diononline-un/entity-tracker-hud/releases/latest"
        )
        .is_ok());
        assert!(validate_release_url("http://github.com/x").is_err());
        assert!(validate_release_url("https://evil.example.com/a.zip").is_err());
        assert!(safe_join_member(Path::new("/tmp/x"), Path::new("../../etc/passwd")).is_err());
        assert!(is_msi_install_path(Path::new(
            r"C:\Users\Alex\AppData\Local\Programs\EntityTrackerHUD\EntityTrackerHUD.exe"
        )));
        assert!(!is_msi_install_path(Path::new(
            r"C:\Tools\Portable\EntityTrackerHUD.exe"
        )));
    }

    #[test]
    fn tar_gz_self_replace_verifies_sha256_and_replaces_atomically() {
        let base = std::env::temp_dir().join(format!("et-upd-test-tar-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let current_exe = base.join("entity-tracker-hud");
        fs::write(&current_exe, b"old-binary-v1").unwrap();

        let archive_path = base.join("entity-tracker-hud-linux-x86_64.tar.gz");
        {
            let f = File::create(&archive_path).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut builder = tar::Builder::new(gz);
            let payload = b"new-binary-v2";
            let mut hdr = tar::Header::new_gnu();
            hdr.set_size(payload.len() as u64);
            hdr.set_mode(0o755);
            hdr.set_cksum();
            builder
                .append_data(&mut hdr, "entity-tracker-hud/entity-tracker-hud", &payload[..])
                .unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }

        let good_sha = sha256_file(&archive_path).unwrap();
        // Wrong checksum must fail closed without touching binary
        let bad = apply_downloaded_update_asset(
            &archive_path,
            "entity-tracker-hud-linux-x86_64.tar.gz",
            Some(&"0".repeat(64)),
            &current_exe,
            false,
        );
        assert!(bad.is_err());
        assert_eq!(fs::read(&current_exe).unwrap(), b"old-binary-v1");

        // Good checksum atomically replaces binary
        let ok = apply_downloaded_update_asset(
            &archive_path,
            "entity-tracker-hud-linux-x86_64.tar.gz",
            Some(&good_sha),
            &current_exe,
            false,
        )
        .unwrap();
        assert_eq!(ok, UpdateApplyOutcome::RestartExe(current_exe.clone()));
        assert_eq!(fs::read(&current_exe).unwrap(), b"new-binary-v2");
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn updater_fails_closed_on_missing_or_invalid_sha256_and_uses_0700_dir() {
        let work_dir = create_secure_temp_dir("et-upd-test-sec").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&work_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }
        let fake_asset = work_dir.join("entity-tracker-hud-linux-x86_64.tar.gz");
        let current_exe = work_dir.join("entity-tracker-hud");
        fs::write(&fake_asset, b"not-a-tar").unwrap();
        fs::write(&current_exe, b"orig").unwrap();

        assert!(apply_downloaded_update_asset(
            &fake_asset,
            "entity-tracker-hud-linux-x86_64.tar.gz",
            None,
            &current_exe,
            false
        )
        .is_err());
        assert!(apply_downloaded_update_asset(
            &fake_asset,
            "entity-tracker-hud-linux-x86_64.tar.gz",
            Some("not-a-sha"),
            &current_exe,
            false
        )
        .is_err());

        #[cfg(unix)]
        {
            let link_path = work_dir.join("symlink-asset.tar.gz");
            std::os::unix::fs::symlink(&fake_asset, &link_path).unwrap();
            let sha = sha256_file(&fake_asset).unwrap();
            assert!(apply_downloaded_update_asset(
                &link_path,
                "entity-tracker-hud-linux-x86_64.tar.gz",
                Some(&sha),
                &current_exe,
                false
            )
            .is_err());
        }

        let info = UpdateInfo {
            current_version: "1.0.0".to_string(),
            latest_version: "1.1.0".to_string(),
            update_available: true,
            release_url: String::new(),
            release_name: String::new(),
            release_notes: String::new(),
            asset_name: "entity-tracker-hud-linux-x86_64.tar.gz".to_string(),
            asset_url: "https://github.com/diononline-un/entity-tracker-hud/releases/download/v1.1.0/a.tar.gz".to_string(),
            asset_size: 10,
            sha256_url: String::new(),
            published_at: String::new(),
            error: String::new(),
        };
        assert!(download_and_apply_update(&info, &current_exe).is_err());
        assert_eq!(fs::read(&current_exe).unwrap(), b"orig");
        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn windows_zip_swap_moves_old_exe_aside() {
        let base = std::env::temp_dir().join(format!("et-upd-test-zip-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let current_exe = base.join("EntityTrackerHUD.exe");
        fs::write(&current_exe, b"old-win-exe").unwrap();

        let zip_path = base.join("entity-tracker-hud-windows-x64.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("EntityTrackerHUD/EntityTrackerHUD.exe", opts)
                .unwrap();
            zw.write_all(b"new-win-exe-v2").unwrap();
            zw.finish().unwrap();
        }

        let sha = sha256_file(&zip_path).unwrap();
        let ok = apply_downloaded_update_asset(
            &zip_path,
            "entity-tracker-hud-windows-x64.zip",
            Some(&sha),
            &current_exe,
            true,
        )
        .unwrap();
        assert_eq!(ok, UpdateApplyOutcome::RestartExe(current_exe.clone()));
        assert_eq!(fs::read(&current_exe).unwrap(), b"new-win-exe-v2");
        assert_eq!(
            fs::read(current_exe.with_extension("exe.old")).unwrap(),
            b"old-win-exe"
        );
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn extractors_reject_oversized_archives() {
        let work_dir = create_secure_temp_dir("et-upd-test-bomb").unwrap();
        let out_zip = work_dir.join("out_zip");
        let out_tar = work_dir.join("out_tar");

        let zip_path = work_dir.join("bomb.zip");
        {
            let f = File::create(&zip_path).unwrap();
            let mut zw = zip::ZipWriter::new(f);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("big.bin", opts).unwrap();
            zw.write_all(&vec![0u8; 4096]).unwrap();
            zw.finish().unwrap();
        }
        let zip_err = safe_extract_zip_with_limit(&zip_path, &out_zip, 1024).unwrap_err();
        assert!(zip_err.contains("maximum uncompressed size"), "{zip_err}");

        let tar_path = work_dir.join("bomb.tar.gz");
        {
            let f = File::create(&tar_path).unwrap();
            let gz = flate2::write::GzEncoder::new(f, flate2::Compression::default());
            let mut builder = tar::Builder::new(gz);
            let payload = vec![0u8; 4096];
            let mut hdr = tar::Header::new_gnu();
            hdr.set_size(payload.len() as u64);
            hdr.set_mode(0o644);
            hdr.set_cksum();
            builder.append_data(&mut hdr, "big.bin", &payload[..]).unwrap();
            builder.into_inner().unwrap().finish().unwrap();
        }
        let tar_err = safe_extract_tar_gz_with_limit(&tar_path, &out_tar, 1024).unwrap_err();
        assert!(tar_err.contains("maximum uncompressed size"), "{tar_err}");

        let _ = fs::remove_dir_all(&work_dir);
    }

    #[test]
    fn updater_blocks_ads_and_strict_parses_sha256sums() {
        let base = Path::new("/tmp/et-upd-ads");
        assert!(safe_join_member(base, Path::new("foo:bar.exe")).is_err());
        let sums = format!(
            "{}  *entity-tracker-hud-linux.tar.gz\n{}  sub/evil.tar.gz\n",
            "a".repeat(64),
            "b".repeat(64)
        );
        let parsed = parse_sha256sums(&sums);
        assert!(parsed.contains_key("entity-tracker-hud-linux.tar.gz"));
        assert!(!parsed.contains_key("evil.tar.gz"));
    }
}
