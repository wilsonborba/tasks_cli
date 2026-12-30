//! Gateway client for native handoff, user info, legal status, and logout via api.asodya.com.

use std::{io::Read, time::Duration};

use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
};
use serde::Serialize;
use serde_json::Value;
use zeroize::Zeroizing;

use crate::{
    core::{error::CliError, settings},
    domain::{
        models::auth::{AuthFailure, FinishedLogin, Handoff, Session, UserIdentity},
        services::auth::AuthGateway,
    },
};

#[derive(Clone)]
pub struct GatewayClient {
    client: Client,
    base: String,
}

impl GatewayClient {
    pub fn new(base: &str) -> Result<Self, AuthFailure> {
        let parsed = url::Url::parse(base).map_err(|_| AuthFailure::Invalid)?;
        if parsed.scheme() != "https"
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
            || parsed.path() != "/"
        {
            return Err(AuthFailure::Invalid);
        }
        Self::with_base(base)
    }

    pub fn with_loopback_for_test(base: &str) -> Result<Self, AuthFailure> {
        let parsed = url::Url::parse(base).map_err(|_| AuthFailure::Invalid)?;
        let host = parsed.host_str().unwrap_or("");
        if !matches!(host, "127.0.0.1" | "localhost") {
            return Err(AuthFailure::Invalid);
        }
        Self::with_base(base)
    }

    fn with_base(base: &str) -> Result<Self, AuthFailure> {
        let client = Client::builder()
            .timeout(Duration::from_secs(30))
            .redirect(Policy::none())
            .user_agent(format!("tks/{} (Asodya Tasks CLI)", settings::VERSION))
            .build()
            .map_err(|_| AuthFailure::Transport)?;
        Ok(Self {
            client,
            base: base.trim_end_matches('/').to_owned(),
        })
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    pub fn http(&self) -> &Client {
        &self.client
    }

    fn exchange(&self, handoff: &Handoff, cancel: bool) -> Result<Value, AuthFailure> {
        #[derive(Serialize)]
        struct ExchangeBody<'a> {
            app: &'static str,
            handoff_id: &'a str,
            secret: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            cancel: Option<bool>,
        }
        let body = ExchangeBody {
            app: settings::APP_SLUG,
            handoff_id: &handoff.id,
            secret: &handoff.secret,
            cancel: cancel.then_some(true),
        };
        let payload = Zeroizing::new(serde_json::to_vec(&body).map_err(|_| AuthFailure::Invalid)?);
        let response = self
            .client
            .post(format!("{}{}", self.base, settings::EXCHANGE_PATH))
            .header("content-type", "application/json")
            .body(payload.to_vec())
            .send()
            .map_err(|_| AuthFailure::Transport)?;
        decode_auth_response(response)
    }

    pub fn user_info(&self, session: &Session) -> Result<UserIdentity, CliError> {
        if !session.is_valid() {
            return Err(CliError::auth("session_invalid", "Stored session is invalid. Run `tks login`."));
        }
        let response = self
            .client
            .get(format!("{}{}", self.base, settings::USER_INFO_PATH))
            .header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            )
            .header("Accept", "application/json")
            .send()
            .map_err(|e| CliError::network("gateway_unreachable", format!("Cannot reach gateway: {e}")))?;
        let status = response.status().as_u16();
        let raw = response
            .text()
            .map_err(|e| CliError::network("gateway_read_failed", format!("Failed to read response: {e}")))?;
        if status == 401 || status == 403 {
            return Err(CliError::auth(
                "session_expired",
                "Session is expired or not signed in. Run `tks login`.",
            ));
        }
        let val: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        if !(200..300).contains(&status) {
            return Err(CliError::from_api(
                status,
                "user_info_failed",
                val["detail"]
                    .as_str()
                    .or_else(|| val["message"]["text"].as_str())
                    .or_else(|| val["message"].as_str())
                    .unwrap_or("Failed to inspect account session."),
                None,
            ));
        }
        let data = if val.get("data").is_some_and(Value::is_object) {
            &val["data"]
        } else {
            &val
        };
        let uuid = data["user_uuid_id"]
            .as_str()
            .or_else(|| data["uuid_id"].as_str())
            .or_else(|| data["id"].as_str())
            .unwrap_or("")
            .to_owned();
        let first = data["first_name"].as_str().unwrap_or("").trim();
        let last = data["last_name"].as_str().unwrap_or("").trim();
        let joined = [first, last]
            .iter()
            .filter(|s| !s.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join(" ");
        let display_name = data["display_name"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .or_else(|| (!joined.is_empty()).then_some(joined));
        Ok(UserIdentity {
            user_uuid_id: uuid,
            email: data["email"].as_str().map(str::to_owned),
            display_name,
            access_level: data["access_level"].as_i64(),
        })
    }

    pub fn legal_status(&self, session: &Session) -> Result<Value, CliError> {
        let response = self
            .client
            .get(format!("{}{}", self.base, settings::DOMAIN_LEGAL_PATH))
            .header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            )
            .header("Accept", "application/json")
            .send()
            .map_err(|e| CliError::network("gateway_unreachable", format!("Cannot reach gateway: {e}")))?;
        let status = response.status().as_u16();
        let raw = response
            .text()
            .map_err(|e| CliError::network("gateway_read_failed", e.to_string()))?;
        let val: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
        if !(200..300).contains(&status) {
            return Err(CliError::from_api(
                status,
                "legal_status_failed",
                "Could not verify legal consent status.",
                None,
            ));
        }
        Ok(val.get("data").cloned().unwrap_or(val))
    }
}

impl AuthGateway for GatewayClient {
    fn finish(&self, handoff: &Handoff) -> Result<FinishedLogin, AuthFailure> {
        let value = self.exchange(handoff, false)?;
        let data = &value["data"];
        let session = Session {
            session_id: data["session_id"]
                .as_str()
                .ok_or(AuthFailure::Invalid)?
                .to_owned(),
            csrf_token: data["csrf_token"]
                .as_str()
                .ok_or(AuthFailure::Invalid)?
                .to_owned(),
        };
        if !session.is_valid() || data["expires_in"].as_u64().is_none_or(|n| n == 0) {
            return Err(AuthFailure::Invalid);
        }
        Ok(FinishedLogin {
            session,
            city: data["location"]["city"].as_str().map(str::to_owned),
            country: data["location"]["country"].as_str().map(str::to_owned),
        })
    }

    fn cancel(&self, handoff: &Handoff) -> Result<(), AuthFailure> {
        let value = self.exchange(handoff, true)?;
        if value["data"]["status"] != "cancelled" {
            return Err(AuthFailure::Invalid);
        }
        Ok(())
    }

    fn logout(&self, session: &Session) -> Result<(), AuthFailure> {
        if !session.is_valid() {
            return Err(AuthFailure::Invalid);
        }
        let response = self
            .client
            .post(format!("{}{}", self.base, settings::LOGOUT_PATH))
            .header(
                "Cookie",
                format!("sid={}; csrf={}", session.session_id, session.csrf_token),
            )
            .header("X-CSRF-Token", &session.csrf_token)
            .send()
            .map_err(|_| AuthFailure::Transport)?;
        decode_auth_response(response).map(|_| ())
    }
}

fn decode_auth_response(response: Response) -> Result<Value, AuthFailure> {
    let status = response.status();
    let mut body = Zeroizing::new(Vec::new());
    response
        .take(65537)
        .read_to_end(&mut body)
        .map_err(|_| AuthFailure::Transport)?;
    if body.len() > 65536 {
        return Err(AuthFailure::Invalid);
    }
    let value: Value = serde_json::from_slice(&body).map_err(|_| AuthFailure::Invalid)?;
    if status.is_success() {
        return Ok(value);
    }
    Err(match value["data"]["code"].as_str().unwrap_or("") {
        "HANDOFF_NOT_FINISHED" => AuthFailure::NotFinished,
        "HANDOFF_EXPIRED" => AuthFailure::Expired,
        "HANDOFF_USED" => AuthFailure::Used,
        "HANDOFF_CANCELLED" => AuthFailure::Cancelled,
        "LOGIN_REFUSED_NETWORK" => AuthFailure::Refused,
        "NATIVE_HANDOFF_DISABLED" => AuthFailure::Disabled,
        "INVALID_HANDOFF" => AuthFailure::Invalid,
        "RATE_LIMITED" => AuthFailure::RateLimited,
        _ if status.as_u16() == 429 => AuthFailure::RateLimited,
        _ if status.is_server_error() => AuthFailure::Transport,
        _ => AuthFailure::Invalid,
    })
}
