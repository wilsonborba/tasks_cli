//! Self-update check and SHA-256 verified atomic binary replacement for Linux and macOS.

use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::core::{error::CliError, settings};

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub version: String,
    pub tag: String,
    pub asset_name: String,
    pub archive_url: String,
    pub checksums_url: String,
}

pub fn current_target_triple() -> Result<&'static str, CliError> {
    match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => Ok("x86_64-unknown-linux-gnu"),
        ("linux", "aarch64") => Ok("aarch64-unknown-linux-gnu"),
        ("macos", "x86_64") => Ok("x86_64-apple-darwin"),
        ("macos", "aarch64") => Ok("aarch64-apple-darwin"),
        ("android", "aarch64") => Ok("aarch64-linux-android"),
        ("android", "x86_64") => Ok("x86_64-linux-android"),
        (os, arch) => Err(CliError::usage(
            "unsupported_platform",
            format!("Self-update is not supported on {os}/{arch}."),
        )),
    }
}

pub fn check_latest_release() -> Result<ReleaseInfo, CliError> {
    let target = current_target_triple()?;
    let client = Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(format!("tks/{}", settings::VERSION))
        .build()
        .map_err(|e| CliError::network("http_init_failed", e.to_string()))?;
    let api_url = format!(
        "https://api.github.com/repos/{}/releases/latest",
        settings::GITHUB_REPO
    );
    let resp = client
        .get(&api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| CliError::network("update_check_failed", e.to_string()))?;
    let status = resp.status().as_u16();
    if status == 404 {
        return Err(CliError::not_found(
            "no_release_published",
            "No published stable release exists yet.",
        ));
    }
    if !(200..300).contains(&status) {
        return Err(CliError::network(
            "update_check_failed",
            format!("GitHub Releases returned HTTP {status}."),
        ));
    }
    let val: Value = resp
        .json()
        .map_err(|e| CliError::network("invalid_release_json", e.to_string()))?;
    let tag = val["tag_name"]
        .as_str()
        .ok_or_else(|| CliError::network("invalid_release_json", "Missing tag_name."))?
        .to_owned();
    let version = tag.trim_start_matches('v').to_owned();
    let asset_name = format!("tks-v{version}-{target}.tar.gz");
    let base = format!(
        "https://github.com/{}/releases/download/{tag}",
        settings::GITHUB_REPO
    );
    Ok(ReleaseInfo {
        version,
        tag,
        asset_name: asset_name.clone(),
        archive_url: format!("{base}/{asset_name}"),
        checksums_url: format!("{base}/SHA256SUMS"),
    })
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let parse = |s: &str| -> Option<(u64, u64, u64)> {
        let mut parts = s.trim_start_matches('v').split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        let patch = parts.next()?.split(['-', '+']).next()?.parse().ok()?;
        Some((major, minor, patch))
    };
    match (parse(candidate), parse(current)) {
        (Some(a), Some(b)) => a > b,
        _ => candidate != current,
    }
}

pub fn perform_self_update(check_only: bool) -> Result<Value, CliError> {
    let release = check_latest_release()?;
    let update_available = is_newer(&release.version, settings::VERSION);
    if check_only || !update_available {
        return Ok(json!({
            "current_version": settings::VERSION,
            "latest_version": release.version,
            "update_available": update_available,
            "updated": false,
        }));
    }

    let current_exe = env::current_exe().map_err(|e| {
        CliError::network(
            "current_exe_unknown",
            format!("Cannot resolve current executable path: {e}"),
        )
    })?;
    let install_dir = current_exe.parent().ok_or_else(|| {
        CliError::network("install_dir_unknown", "Cannot determine installation directory.")
    })?;

    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .redirect(Policy::limited(5))
        .user_agent(format!("tks/{}", settings::VERSION))
        .build()
        .map_err(|e| CliError::network("http_init_failed", e.to_string()))?;

    let sums_text = client
        .get(&release.checksums_url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .and_then(reqwest::blocking::Response::text)
        .map_err(|e| CliError::network("checksums_download_failed", e.to_string()))?;
    let expected_hash = sums_text
        .lines()
        .filter_map(|line| {
            let mut parts = line.split_whitespace();
            let h = parts.next()?;
            let name = parts.next()?;
            (name == release.asset_name).then(|| h.to_ascii_lowercase())
        })
        .next()
        .ok_or_else(|| {
            CliError::network(
                "checksum_missing",
                format!("SHA256SUMS has no entry for {}.", release.asset_name),
            )
        })?;

    let archive_bytes = client
        .get(&release.archive_url)
        .send()
        .and_then(reqwest::blocking::Response::error_for_status)
        .and_then(reqwest::blocking::Response::bytes)
        .map_err(|e| CliError::network("archive_download_failed", e.to_string()))?;

    let actual_hash = format!("{:x}", Sha256::digest(&archive_bytes));
    if actual_hash != expected_hash {
        return Err(CliError::network(
            "checksum_mismatch",
            format!(
                "Downloaded archive SHA-256 mismatch: expected {expected_hash}, got {actual_hash}."
            ),
        ));
    }

    let stage_dir = stage_temp_dir(install_dir)?;
    let archive_path = stage_dir.join(&release.asset_name);
    fs::write(&archive_path, &archive_bytes)
        .map_err(|e| CliError::network("stage_write_failed", e.to_string()))?;

    let status = Command::new("tar")
        .args(["-xzf"])
        .arg(&archive_path)
        .arg("-C")
        .arg(&stage_dir)
        .status()
        .map_err(|e| CliError::network("extract_failed", format!("tar failed: {e}")))?;
    if !status.success() {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(CliError::network("extract_failed", "Failed to extract release archive."));
    }

    let extracted = stage_dir.join(settings::BINARY_NAME);
    let verify = Command::new(&extracted).arg("--version").output();
    let verified = verify.as_ref().is_ok_and(|o| o.status.success());
    if !verified {
        let _ = fs::remove_dir_all(&stage_dir);
        return Err(CliError::network(
            "binary_verify_failed",
            "Downloaded binary failed startup verification. Existing installation left unchanged.",
        ));
    }

    let backup = install_dir.join(format!(".{}.new.{}", settings::BINARY_NAME, std::process::id()));
    fs::copy(&extracted, &backup)
        .map_err(|e| CliError::network("install_copy_failed", e.to_string()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&backup, fs::Permissions::from_mode(0o755));
    }
    fs::rename(&backup, &current_exe)
        .map_err(|e| CliError::network("install_replace_failed", e.to_string()))?;
    let _ = fs::remove_dir_all(&stage_dir);

    Ok(json!({
        "current_version": settings::VERSION,
        "latest_version": release.version,
        "sha256": actual_hash,
        "installed_path": current_exe.display().to_string(),
        "update_available": true,
        "updated": true,
    }))
}

fn stage_temp_dir(install_dir: &Path) -> Result<PathBuf, CliError> {
    let dir = install_dir.join(format!(".tks-update-{}", std::process::id()));
    fs::create_dir_all(&dir).map_err(|e| {
        CliError::network(
            "stage_dir_failed",
            format!("Cannot create temporary update directory in '{}': {e}", install_dir.display()),
        )
    })?;
    Ok(dir)
}
