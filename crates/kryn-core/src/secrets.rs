//! API keys in the Windows Credential Manager (docs/DESIGN.md §4.3, `keyring`).
//!
//! The databases only store a reference (`secret_ref`), never the key. An entry is
//! visible in "Gestionnaire d'identification > Informations d'identification Windows"
//! as `<reference>.dev.kryn.app`.
//!
//! Calls are blocking (Win32): run them on a blocking thread from async code.

use crate::error::{CoreError, Result};

const SERVICE: &str = "dev.kryn.app";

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

/// UTF-16 units per entry of the Credential Manager, which holds 2560 bytes.
const PIECE: usize = 1200;

fn piece(reference: &str, n: usize) -> String {
    if n == 0 { reference.into() } else { format!("{reference}#{n}") }
}

/// Same as `set`, for a value too long for one entry: cut into several ones. The first one
/// is written last and begins with their number.
pub fn set_long(reference: &str, value: &str) -> Result<()> {
    let units: Vec<char> = value.chars().collect();
    // A character takes at most two units.
    let pieces: Vec<String> = units.chunks(PIECE / 2).map(|c| c.iter().collect()).collect();
    let before = count(imp::get(reference)?.as_deref());
    for (n, p) in pieces.iter().enumerate().skip(1) {
        imp::set(&piece(reference, n), p)?;
    }
    imp::set(reference, &format!("{}\n{}", pieces.len(), pieces.first().map_or("", String::as_str)))?;
    for n in pieces.len().max(1)..before {
        imp::delete(&piece(reference, n))?;
    }
    Ok(())
}

fn count(first: Option<&str>) -> usize {
    first.and_then(|f| f.split_once('\n')?.0.parse().ok()).unwrap_or(0)
}

pub fn get_long(reference: &str) -> Result<Option<String>> {
    let Some(first) = imp::get(reference)? else { return Ok(None) };
    let mut value = first.split_once('\n').map_or("", |(_, v)| v).to_owned();
    for n in 1..count(Some(&first)) {
        match imp::get(&piece(reference, n))? {
            Some(p) => value += &p,
            None => return Ok(None),
        }
    }
    Ok(Some(value))
}

pub fn delete_long(reference: &str) -> Result<()> {
    for n in (0..count(imp::get(reference)?.as_deref()).max(1)).rev() {
        imp::delete(&piece(reference, n))?;
    }
    Ok(())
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
