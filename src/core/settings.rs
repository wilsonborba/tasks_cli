//! Non-secret application metadata and XDG path resolution.

use std::path::PathBuf;

pub const APP_NAME: &str = "Tasks";
pub const APP_SLUG: &str = "tasks";
pub const BINARY_NAME: &str = "tks";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Public protocol key already shipped in Asodya frontends to obfuscate
/// non-secret `app_context` presentation metadata for `auth.asodya.com`.
/// Authentication uses the separate random handoff secret exchanged via the gateway.
pub(crate) const APP_CONTEXT_KEY: &str = "mEt5jdm9aTbUYnjhQM_tY_CTQL-JvXe0u9VdKEM2KmY=";

pub const GATEWAY_URL: &str = "https://api.asodya.com";
pub const TASKS_APP_URL: &str = "https://tasks.asodya.com";
pub const LOGIN_URL: &str = "https://auth.asodya.com/login";
pub const TASKS_API_PATH: &str = "/apps/tasks/v1";
pub const DOMAIN_LEGAL_PATH: &str = "/apps/domain/v1/legal/status";
pub const EXCHANGE_PATH: &str = "/apps/api/v1/exchange";
pub const USER_INFO_PATH: &str = "/user/info/v1/";
pub const LOGOUT_PATH: &str = "/user/sync/v1/log-out";

pub const GITHUB_REPO: &str = "wilsonborba/tasks_cli";
pub const KEYRING_SERVICE: &str = "com.asodya.tasks.cli";
pub const KEYRING_ACCOUNT: &str = "asodya-session";

pub const BRAND_PRIMARY_COLOR: &str = "#0B0C10";
pub const BRAND_SECONDARY_COLOR: &str = "#8C52FF";
pub const BRAND_TERTIARY_COLOR: &str = "#22D3EE";

pub fn config_root() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(|home| PathBuf::from(home).join(".config"))
                .filter(|path| path.is_absolute())
        })
        .map(|path| path.join(BINARY_NAME))
}
