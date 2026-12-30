//! Native OS credential storage. Never falls back to plaintext files or environment variables.

use std::sync::{Mutex, OnceLock};

use zeroize::Zeroizing;

use crate::{
    core::settings,
    domain::{
        models::auth::{AuthFailure, Session},
        services::auth::SessionStore,
    },
};

fn session_cache() -> &'static Mutex<Option<Option<Session>>> {
    static CACHE: OnceLock<Mutex<Option<Option<Session>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

trait SessionBackend {
    fn read_raw(&self) -> Result<Option<String>, AuthFailure>;
    fn write_raw(&self, value: &str) -> Result<(), AuthFailure>;
    fn delete_raw(&self) -> Result<(), AuthFailure>;
}

struct KeyringBackend;

#[cfg(target_os = "linux")]
impl KeyringBackend {
    fn secret_service_entry(target: Option<&str>) -> Result<keyring::Entry, AuthFailure> {
        let builder = keyring::secret_service::default_credential_builder();
        let cred = builder
            .build(target, settings::KEYRING_SERVICE, settings::KEYRING_ACCOUNT)
            .map_err(|_| AuthFailure::Keyring)?;
        Ok(keyring::Entry::new_with_credential(cred))
    }

    fn keyutils_entry() -> Result<keyring::Entry, AuthFailure> {
        let builder = keyring::keyutils::default_credential_builder();
        let cred = builder
            .build(None, settings::KEYRING_SERVICE, settings::KEYRING_ACCOUNT)
            .map_err(|_| AuthFailure::Keyring)?;
        Ok(keyring::Entry::new_with_credential(cred))
    }
}

#[cfg(target_os = "linux")]
impl SessionBackend for KeyringBackend {
    fn read_raw(&self) -> Result<Option<String>, AuthFailure> {
        // Tier 1: Freedesktop Secret Service default keyring (persistent across reboots).
        if let Ok(entry) = Self::secret_service_entry(None)
            && let Ok(value) = entry.get_password()
        {
            return Ok(Some(value));
        }
        // Tier 2: Freedesktop Secret Service in-memory session collection.
        if let Ok(entry) = Self::secret_service_entry(Some("session"))
            && let Ok(value) = entry.get_password()
        {
            return Ok(Some(value));
        }
        // Tier 3: Linux kernel persistent keyring (keyutils), works over SSH and in
        // non-DBus agent subshells without touching disk.
        match Self::keyutils_entry()?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(AuthFailure::Keyring),
        }
    }

    fn write_raw(&self, value: &str) -> Result<(), AuthFailure> {
        if let Ok(entry) = Self::secret_service_entry(None) {
            let _ = entry.delete_credential();
            if entry.set_password(value).is_ok() {
                if let Ok(sess) = Self::secret_service_entry(Some("session")) {
                    let _ = sess.delete_credential();
                }
                if let Ok(ku) = Self::keyutils_entry() {
                    let _ = ku.delete_credential();
                }
                return Ok(());
            }
        }
        if let Ok(sess) = Self::secret_service_entry(Some("session")) {
            let _ = sess.delete_credential();
            if sess.set_password(value).is_ok() {
                if let Ok(ku) = Self::keyutils_entry() {
                    let _ = ku.delete_credential();
                }
                return Ok(());
            }
        }
        let ku = Self::keyutils_entry()?;
        let _ = ku.delete_credential();
        ku.set_password(value).map_err(|_| AuthFailure::Keyring)
    }

    fn delete_raw(&self) -> Result<(), AuthFailure> {
        let mut any_ok = false;
        for entry in [
            Self::secret_service_entry(None),
            Self::secret_service_entry(Some("session")),
            Self::keyutils_entry(),
        ]
        .into_iter()
        .flatten()
        {
            if matches!(entry.delete_credential(), Ok(()) | Err(keyring::Error::NoEntry)) {
                any_ok = true;
            }
        }
        if any_ok { Ok(()) } else { Err(AuthFailure::Keyring) }
    }
}

#[cfg(target_os = "macos")]
impl KeyringBackend {
    fn entry() -> Result<keyring::Entry, AuthFailure> {
        keyring::Entry::new(settings::KEYRING_SERVICE, settings::KEYRING_ACCOUNT)
            .map_err(|_| AuthFailure::Keyring)
    }
}

#[cfg(target_os = "macos")]
impl SessionBackend for KeyringBackend {
    fn read_raw(&self) -> Result<Option<String>, AuthFailure> {
        match Self::entry()?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(AuthFailure::Keyring),
        }
    }

    fn write_raw(&self, value: &str) -> Result<(), AuthFailure> {
        let entry = Self::entry()?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => {}
            Err(_) => return Err(AuthFailure::Keyring),
        }
        entry.set_password(value).map_err(|_| AuthFailure::Keyring)
    }

    fn delete_raw(&self) -> Result<(), AuthFailure> {
        match Self::entry()?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(AuthFailure::Keyring),
        }
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
impl SessionBackend for KeyringBackend {
    fn read_raw(&self) -> Result<Option<String>, AuthFailure> {
        Err(AuthFailure::Keyring)
    }

    fn write_raw(&self, _value: &str) -> Result<(), AuthFailure> {
        Err(AuthFailure::Keyring)
    }

    fn delete_raw(&self) -> Result<(), AuthFailure> {
        Ok(())
    }
}

fn cached_read(
    cache: &Mutex<Option<Option<Session>>>,
    backend: &impl SessionBackend,
) -> Result<Option<Session>, AuthFailure> {
    {
        let guard = cache.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(cached) = guard.as_ref() {
            return Ok(cached.as_ref().map(Session::clone_credentials));
        }
    }
    let session = match backend.read_raw()? {
        Some(value) => Some(
            serde_json::from_str::<Session>(&Zeroizing::new(value))
                .map_err(|_| AuthFailure::Invalid)?,
        ),
        None => None,
    };
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(session.as_ref().map(Session::clone_credentials));
    Ok(session)
}

fn cached_write(
    cache: &Mutex<Option<Option<Session>>>,
    backend: &impl SessionBackend,
    session: &Session,
) -> Result<(), AuthFailure> {
    let value = Zeroizing::new(serde_json::to_string(session).map_err(|_| AuthFailure::Invalid)?);
    backend.write_raw(&value)?;
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(Some(session.clone_credentials()));
    Ok(())
}

fn cached_delete(
    cache: &Mutex<Option<Option<Session>>>,
    backend: &impl SessionBackend,
) -> Result<(), AuthFailure> {
    backend.delete_raw()?;
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    *guard = Some(None);
    Ok(())
}

pub struct OsSessionStore;

impl OsSessionStore {
    pub fn clear_process_cache() {
        let mut guard = session_cache().lock().unwrap_or_else(|e| e.into_inner());
        *guard = None;
    }
}

impl SessionStore for OsSessionStore {
    fn read(&self) -> Result<Option<Session>, AuthFailure> {
        cached_read(session_cache(), &KeyringBackend)
    }

    fn write(&self, session: &Session) -> Result<(), AuthFailure> {
        cached_write(session_cache(), &KeyringBackend, session)
    }

    fn delete(&self) -> Result<(), AuthFailure> {
        cached_delete(session_cache(), &KeyringBackend)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    #[derive(Default)]
    struct FakeBackend {
        stored: RefCell<Option<String>>,
        reads: Cell<usize>,
    }

    impl SessionBackend for FakeBackend {
        fn read_raw(&self) -> Result<Option<String>, AuthFailure> {
            self.reads.set(self.reads.get() + 1);
            Ok(self.stored.borrow().clone())
        }

        fn write_raw(&self, value: &str) -> Result<(), AuthFailure> {
            *self.stored.borrow_mut() = Some(value.to_owned());
            Ok(())
        }

        fn delete_raw(&self) -> Result<(), AuthFailure> {
            *self.stored.borrow_mut() = None;
            Ok(())
        }
    }

    #[test]
    fn session_reads_are_coalesced_and_cleared_on_delete() {
        let cache = Mutex::new(None);
        let backend = FakeBackend::default();
        let sample = Session {
            session_id: "10000000-0000-4000-8000-000000000001".into(),
            csrf_token: "csrf-token-sample".into(),
        };
        assert!(cached_read(&cache, &backend).unwrap().is_none());
        assert!(cached_read(&cache, &backend).unwrap().is_none());
        assert_eq!(backend.reads.get(), 1);

        cached_write(&cache, &backend, &sample).unwrap();
        let loaded = cached_read(&cache, &backend).unwrap().unwrap();
        assert_eq!(loaded.session_id, sample.session_id);
        assert_eq!(backend.reads.get(), 1);

        cached_delete(&cache, &backend).unwrap();
        assert!(cached_read(&cache, &backend).unwrap().is_none());
    }
}
