//! API keys in the Windows Credential Manager (docs/DESIGN.md §4.3, `keyring`).
//!
//! The databases only store a reference (`secret_ref`), never the key. An entry is
//! visible in "Gestionnaire d'identification > Informations d'identification Windows"
//! as `<reference>.dev.localpilot.app`.
//!
//! Calls are blocking (Win32): run them on a blocking thread from async code.

use crate::error::{CoreError, Result};

const SERVICE: &str = "dev.localpilot.app";

/// Reference used for the API key of a provider.
pub fn provider_ref(provider_id: i64) -> String {
    format!("provider:{provider_id}")
}

#[cfg(windows)]
mod imp {
    use std::sync::Once;

    use keyring_core::{Entry, Error};

    use super::*;

    static INIT: Once = Once::new();

    fn entry(reference: &str) -> Result<Entry> {
        INIT.call_once(|| match windows_native_keyring_store::Store::new() {
            Ok(store) => keyring_core::set_default_store(store),
            // Leaves no default store: `Entry::new` then reports NoDefaultStore.
            Err(e) => eprintln!("credential store unavailable: {e}"),
        });
        Entry::new(SERVICE, reference).map_err(map)
    }

    fn map(e: Error) -> CoreError {
        CoreError::Internal(format!("Windows Credential Manager: {e}"))
    }

    pub fn set(reference: &str, value: &str) -> Result<()> {
        entry(reference)?.set_password(value).map_err(map)
    }

    pub fn get(reference: &str) -> Result<Option<String>> {
        match entry(reference)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(map(e)),
        }
    }

    pub fn delete(reference: &str) -> Result<()> {
        match entry(reference)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(map(e)),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;

    fn unsupported<T>() -> Result<T> {
        Err(CoreError::Internal("secret storage is only implemented on Windows".into()))
    }
    pub fn set(_: &str, _: &str) -> Result<()> {
        unsupported()
    }
    pub fn get(_: &str) -> Result<Option<String>> {
        unsupported()
    }
    pub fn delete(_: &str) -> Result<()> {
        unsupported()
    }
}

/// Stores (or replaces) a secret. An empty value is refused: use `delete`.
pub fn set(reference: &str, value: &str) -> Result<()> {
    if value.trim().is_empty() {
        return Err(CoreError::InvalidInput("The key is empty.".into()));
    }
    imp::set(reference, value.trim())
}

/// Reads a secret; `None` when no entry exists.
pub fn get(reference: &str) -> Result<Option<String>> {
    imp::get(reference)
}

/// Deletes a secret. Deleting a missing entry is not an error.
pub fn delete(reference: &str) -> Result<()> {
    imp::delete(reference)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Uses the real Credential Manager with a unique test reference, removed at the end.
    #[test]
    fn round_trip_in_credential_manager() {
        let r = format!("test:{}:{}", std::process::id(), line!());
        assert_eq!(get(&r).unwrap(), None);
        set(&r, " sk-test-1 ").unwrap();
        assert_eq!(get(&r).unwrap().as_deref(), Some("sk-test-1"));
        set(&r, "sk-test-2").unwrap();
        assert_eq!(get(&r).unwrap().as_deref(), Some("sk-test-2"));
        delete(&r).unwrap();
        assert_eq!(get(&r).unwrap(), None);
        delete(&r).unwrap(); // idempotent
        assert_eq!(set(&r, "  ").unwrap_err().code(), "invalid_input");
    }
}
