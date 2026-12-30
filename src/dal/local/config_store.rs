//! Non-secret XDG configuration store (~/.config/tks/config.json).

use std::{fs, path::PathBuf};

use crate::{
    core::{error::CliError, settings},
    domain::models::config::UserConfig,
};

pub fn config_file_path() -> Option<PathBuf> {
    settings::config_root().map(|root| root.join("config.json"))
}

pub fn load_config() -> UserConfig {
    let Some(path) = config_file_path() else {
        return UserConfig::default();
    };
    let Ok(bytes) = fs::read(path) else {
        return UserConfig::default();
    };
    serde_json::from_slice(&bytes).unwrap_or_default()
}

pub fn save_config(cfg: &UserConfig) -> Result<PathBuf, CliError> {
    let path = config_file_path().ok_or_else(|| {
        CliError::usage(
            "config_dir_unavailable",
            "Could not resolve XDG_CONFIG_HOME or HOME for config storage.",
        )
    })?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| {
            CliError::network("config_write_failed", format!("Failed to create config dir: {e}"))
        })?;
    }
    let body = serde_json::to_string_pretty(cfg)
        .map_err(|e| CliError::usage("config_serialize_failed", e.to_string()))?;
    fs::write(&path, format!("{body}\n")).map_err(|e| {
        CliError::network("config_write_failed", format!("Failed to write config: {e}"))
    })?;
    Ok(path)
}
