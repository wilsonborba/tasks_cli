//! Native handoff authentication models. Credentials have no Debug formatter and zeroize on drop.

use std::{fmt, time::Instant};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::{TryRngCore, rngs::OsRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zeroize::Zeroize;

#[derive(Serialize, Deserialize)]
pub struct Session {
    pub session_id: String,
    pub csrf_token: String,
}

impl Drop for Session {
    fn drop(&mut self) {
        self.session_id.zeroize();
        self.csrf_token.zeroize();
    }
}

impl Session {
    pub fn is_valid(&self) -> bool {
        [&self.session_id, &self.csrf_token].iter().all(|value| {
            !value.is_empty()
                && value.len() <= 4096
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        })
    }

    pub fn clone_credentials(&self) -> Self {
        Self {
            session_id: self.session_id.clone(),
            csrf_token: self.csrf_token.clone(),
        }
    }
}

pub struct Handoff {
    pub id: String,
    pub secret: String,
    pub challenge: String,
    pub match_code: String,
    pub started: Instant,
}

impl Drop for Handoff {
    fn drop(&mut self) {
        self.id.zeroize();
        self.secret.zeroize();
    }
}

impl Handoff {
    pub fn generate() -> Result<Self, AuthFailure> {
        let mut id = [0u8; 32];
        let mut secret = [0u8; 32];
        OsRng
            .try_fill_bytes(&mut id)
            .map_err(|_| AuthFailure::Random)?;
        OsRng
            .try_fill_bytes(&mut secret)
            .map_err(|_| AuthFailure::Random)?;
        let handoff = Self::from_bytes(id, secret);
        secret.zeroize();
        Ok(handoff)
    }

    pub fn from_bytes(id: [u8; 32], mut secret: [u8; 32]) -> Self {
        let digest = Sha256::digest(secret);
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";
        let bits =
            (u32::from(digest[0]) << 16) | (u32::from(digest[1]) << 8) | u32::from(digest[2]);
        let match_code = [19, 14, 9, 4]
            .map(|shift| char::from(alphabet[((bits >> shift) & 31) as usize]))
            .iter()
            .collect();
        let value = Self {
            id: URL_SAFE_NO_PAD.encode(id),
            secret: URL_SAFE_NO_PAD.encode(secret),
            challenge: URL_SAFE_NO_PAD.encode(digest),
            match_code,
            started: Instant::now(),
        };
        secret.zeroize();
        value
    }
}

pub struct FinishedLogin {
    pub session: Session,
    pub city: Option<String>,
    pub country: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserIdentity {
    pub user_uuid_id: String,
    pub email: Option<String>,
    pub display_name: Option<String>,
    pub access_level: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthFailure {
    NotFinished,
    Expired,
    Used,
    Cancelled,
    Refused,
    Invalid,
    Disabled,
    RateLimited,
    Transport,
    Keyring,
    Random,
}

impl fmt::Display for AuthFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NotFinished => {
                "Login is not finished. Complete sign-in in the browser, then press Enter."
            }
            Self::Expired => "This login expired. Run `tks login` again.",
            Self::Used => "This login was already used. Run `tks login` again.",
            Self::Cancelled => "Login cancelled.",
            Self::Refused => "Login refused because it came from a different location.",
            Self::Invalid => "Invalid login response from gateway. Run `tks login` again.",
            Self::Disabled => "Installed-app login is disabled on the gateway.",
            Self::RateLimited => "Too many login attempts. Try again later.",
            Self::Transport => "Cannot contact api.asodya.com. Check your connection.",
            Self::Keyring => "OS secure storage is unavailable.",
            Self::Random => "Cannot generate secure random bytes.",
        })
    }
}
