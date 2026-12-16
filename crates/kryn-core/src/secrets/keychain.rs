//! Windows Credential Manager: where the key of the vault is by default, and where the API
//! keys themselves were before the vault. An entry is visible in "Credential Manager >
//! Windows Credentials" as `<reference>.<identifier of the application>`.
//!
//! One access at a time: measured, deletions are lost without an error when others happen at
//! the same time, and the entry stays there.

use crate::error::{CoreError, Result};

#[cfg(windows)]
mod imp {
    use std::sync::{Mutex, MutexGuard, Once};

    use keyring_core::{Entry, Error};

    use super::*;

    static INIT: Once = Once::new();

    fn alone() -> MutexGuard<'static, ()> {
        static LOCK: Mutex<()> = Mutex::new(());
        LOCK.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn entry(service: &str, reference: &str) -> Result<Entry> {
        INIT.call_once(|| match windows_native_keyring_store::Store::new() {
            Ok(store) => keyring_core::set_default_store(store),
            // Leaves no default store: `Entry::new` then reports NoDefaultStore.
            Err(e) => eprintln!("credential store unavailable: {e}"),
        });
        Entry::new(service, reference).map_err(map)
    }

    fn map(e: Error) -> CoreError {
        CoreError::Internal(format!("Windows Credential Manager: {e}"))
    }

    pub fn set(service: &str, reference: &str, value: &str) -> Result<()> {
        let _alone = alone();
        entry(service, reference)?.set_password(value).map_err(map)
    }

    pub fn get(service: &str, reference: &str) -> Result<Option<String>> {
        let _alone = alone();
        read(service, reference)
    }

    fn read(service: &str, reference: &str) -> Result<Option<String>> {
        match entry(service, reference)?.get_password() {
            Ok(v) => Ok(Some(v)),
            Err(Error::NoEntry) => Ok(None),
            Err(e) => Err(map(e)),
        }
    }

    pub fn delete(service: &str, reference: &str) -> Result<()> {
        let _alone = alone();
        match entry(service, reference)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => {}
            Err(e) => return Err(map(e)),
        }
        match read(service, reference)? {
            None => Ok(()),
            Some(_) => Err(CoreError::Internal("Windows Credential Manager: the key is still there, delete it again.".into())),
        }
    }
}

/// No keychain yet on the other systems: the key of the vault is in a file.
#[cfg(not(windows))]
mod imp {
    use super::*;

    pub fn set(_: &str, _: &str, _: &str) -> Result<()> {
        Err(CoreError::Internal("no keychain on this system".into()))
    }
    pub fn get(_: &str, _: &str) -> Result<Option<String>> {
        Ok(None)
    }
    pub fn delete(_: &str, _: &str) -> Result<()> {
        Ok(())
    }
}

pub use imp::{delete, get, set};
