//! Build Fernet-encrypted `app_context` URL for `auth.asodya.com/login`.
//! Never includes the handoff secret.

use chrono::Utc;
use fernet::Fernet;
use serde_json::json;

use crate::{
    core::settings,
    domain::models::auth::{AuthFailure, Handoff},
};

pub fn browser_url(handoff: &Handoff) -> Result<String, AuthFailure> {
    let context = json!({
        "name": settings::APP_NAME,
        "description": "Multi-platform task, schedule, horizon, and goal workspace.",
        "logo_image_url": format!("{}/icons/Icon-192.png", settings::TASKS_APP_URL),
        "url_app": settings::TASKS_APP_URL,
        "two_fa_auth": false,
        "primary_color": settings::BRAND_PRIMARY_COLOR,
        "secondary_color": settings::BRAND_SECONDARY_COLOR,
        "tertiary_color": settings::BRAND_TERTIARY_COLOR,
        "created_at": Utc::now().to_rfc3339(),
        "handoff_id": handoff.id,
        "challenge": handoff.challenge,
        "platform": "cli",
    });
    let fernet = Fernet::new(settings::APP_CONTEXT_KEY).ok_or(AuthFailure::Invalid)?;
    let token = fernet.encrypt(context.to_string().as_bytes());
    let mut url = url::Url::parse(settings::LOGIN_URL).map_err(|_| AuthFailure::Invalid)?;
    url.query_pairs_mut().append_pair("app_context", &token);
    Ok(url.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn browser_url_encrypts_tasks_cli_context_and_never_leaks_secret() {
        let handoff = Handoff::from_bytes([7; 32], [9; 32]);
        let link = browser_url(&handoff).unwrap();
        assert!(!link.contains(&handoff.id));
        assert!(!link.contains(&handoff.secret));
        let parsed = url::Url::parse(&link).unwrap();
        assert_eq!(parsed.origin().ascii_serialization(), "https://auth.asodya.com");
        assert_eq!(parsed.path(), "/login");
        let pairs: Vec<_> = parsed.query_pairs().collect();
        assert_eq!(pairs.len(), 1);
        assert_eq!(pairs[0].0, "app_context");
        let decrypted = Fernet::new(settings::APP_CONTEXT_KEY)
            .unwrap()
            .decrypt(&pairs[0].1)
            .unwrap();
        let text = String::from_utf8(decrypted).unwrap();
        assert!(!text.contains(&handoff.secret));
        let ctx: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(ctx["name"], "Tasks");
        assert_eq!(ctx["platform"], "cli");
        assert_eq!(ctx["handoff_id"], handoff.id);
        assert_eq!(ctx["challenge"], handoff.challenge);
    }
}
