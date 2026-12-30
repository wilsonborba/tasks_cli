//! Non-secret CLI user preferences stored in XDG config.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct UserConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_output: Option<String>,
}

impl UserConfig {
    pub fn get(&self, key: &str) -> Option<&str> {
        match key {
            "default-workspace" | "default_workspace" => self.default_workspace.as_deref(),
            "default-output" | "default_output" => self.default_output.as_deref(),
            _ => None,
        }
    }

    pub fn set(&mut self, key: &str, value: String) -> Result<(), String> {
        let trimmed = value.trim().to_owned();
        if trimmed.is_empty() {
            return Err("Value cannot be empty.".to_owned());
        }
        match key {
            "default-workspace" | "default_workspace" => {
                self.default_workspace = Some(trimmed);
                Ok(())
            }
            "default-output" | "default_output" => {
                let lower = trimmed.to_ascii_lowercase();
                if !matches!(lower.as_str(), "text" | "json" | "jsonl") {
                    return Err("default-output must be one of: text, json, jsonl.".to_owned());
                }
                self.default_output = Some(lower);
                Ok(())
            }
            _ => Err(format!(
                "Unknown config key '{key}'. Allowed keys: default-workspace, default-output."
            )),
        }
    }

    pub fn unset(&mut self, key: &str) -> Result<(), String> {
        match key {
            "default-workspace" | "default_workspace" => {
                self.default_workspace = None;
                Ok(())
            }
            "default-output" | "default_output" => {
                self.default_output = None;
                Ok(())
            }
            _ => Err(format!(
                "Unknown config key '{key}'. Allowed keys: default-workspace, default-output."
            )),
        }
    }
}
