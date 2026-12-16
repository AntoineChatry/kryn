//! The vault: API keys, values of the MCP servers and sign-ins, encrypted in one file of the
//! data folder (docs/DESIGN.md §4.4). The databases only store a reference, never the value.
//!
//! - `vault/vault.json.enc`: XChaCha20-Poly1305, with a new nonce at each save.
//! - Its key: in the keychain of the system, or in `vault/vault.key` next to it.
//! - A value is bound to the server it was entered for, and is not given for another one.
//!
//! Calls are blocking: run them on a blocking thread from async code.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use chacha20poly1305::aead::{Aead, Generate, Key as AeadKey, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use serde::{Deserialize, Serialize};

use crate::error::{CoreError, Result};
use crate::sensitive::TEMP_PREFIX;

mod keychain;

/// Beginning of the file, also authenticated: a later format cannot be taken for this one.
const FORMAT: &[u8] = b"KRYN-VAULT-1\n";
const NONCE: usize = 24;
const KEY_ENTRY: &str = "vault.key";

type Key = AeadKey<XChaCha20Poly1305>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KeyPlace {
    /// Credential Manager of Windows.
    Keychain,
    /// Next to the vault: whoever copies the folder can open it.
    File,
}

#[derive(Serialize, Deserialize)]
struct Item {
    value: String,
    /// Address of the server it was entered for. `None`: a program of this computer.
    to: Option<String>,
    saved_at: u64,
}

type Items = BTreeMap<String, Item>;

/// What can be shown of an item: never its value.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemInfo {
    pub reference: String,
    pub to: Option<String>,
    /// Seconds since 1970.
    pub saved_at: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// `None`: nothing was ever stored, or the key was lost.
    pub key_place: Option<KeyPlace>,
    /// The key is in both places: a move was interrupted, doing it again ends it.
    pub unfinished: bool,
    /// Whether this system has a keychain Kryn can use.
    pub keychain: bool,
    /// Why the vault cannot be opened.
    pub error: Option<String>,
    /// Everything could be read, and no key opens it: trying again will not help.
    pub lost: bool,
    pub items: Vec<ItemInfo>,
}

struct Vault {
    dir: PathBuf,
    /// Name of the application in the keychain: one built with another identifier has its
    /// own data folder, and must not touch the keys of this one.
    service: String,
    /// Where a new key goes.
    prefer: KeyPlace,
    /// Operations of the keychain that fail, for the tests: `r`ead, `w`rite, `d`elete.
    #[cfg(test)]
    broken: std::sync::Mutex<&'static str>,
}

static VAULT: OnceLock<Vault> = OnceLock::new();

/// To call once at startup, with the data folder and the identifier of the application.
pub fn init(data_dir: &Path, identifier: &str) {
    let _ = VAULT.set(Vault { dir: data_dir.join("vault"), service: identifier.into(), prefer: KeyPlace::Keychain, #[cfg(test)] broken: Default::default() });
}

#[cfg(not(test))]
fn vault() -> Result<&'static Vault> {
    VAULT.get().ok_or_else(|| CoreError::Internal("vault not initialised".into()))
}

/// One for all the tests, in the folder of the build.
#[cfg(test)]
fn vault() -> Result<&'static Vault> {
    Ok(VAULT.get_or_init(|| Vault {
        dir: Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/tests-vault"),
        service: "dev.kryn.unit-tests".into(),
        prefer: KeyPlace::File,
        broken: Default::default(),
    }))
}

/// Reference used for the API key of a provider.
pub fn provider_ref(provider_id: i64) -> String {
    format!("provider:{provider_id}")
}

/// Stores (or replaces) a secret, for the server at `to`. An empty value is refused: use
/// `delete`.
pub fn set(reference: &str, to: Option<&str>, value: &str) -> Result<()> {
    vault()?.set(reference, to, value)
}

/// Reads a secret to give it to the server at `to`; `None` when there is none.
pub fn get(reference: &str, to: Option<&str>) -> Result<Option<String>> {
    vault()?.get(reference, to)
}

/// Deletes a secret. Deleting a missing one is not an error.
pub fn delete(reference: &str) -> Result<()> {
    vault()?.delete(reference)
}

/// Deletes the secret of something that is already gone. If the vault does not open, it stays
/// there encrypted, and the settings list it as no longer used.
pub fn forget(reference: &str) {
    if let Err(e) = delete(reference) {
        eprintln!("{reference} stays in the vault: {e}");
    }
}

pub fn status() -> Result<Status> {
    vault()?.status()
}

/// Moves the key of the vault: written in the new place, read again there and tried on the
/// vault, and only then deleted from the old one.
pub fn move_key(to: KeyPlace) -> Result<()> {
    vault()?.move_key(to)
}

/// For a vault whose key is lost: puts it aside (`vault.json.enc.old`, `.old2`…) and starts a new one.
pub fn start_over() -> Result<()> {
    vault()?.start_over()
}

fn unreadable() -> CoreError {
    CoreError::InvalidInput("The vault cannot be opened: its key is missing or is not the right one. See Settings.".into())
}

fn encode(key: &Key) -> String {
    key.iter().map(|b| format!("{b:02x}")).collect()
}

fn decode(text: &str) -> Option<Key> {
    let text = text.trim();
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = (0..32).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()).collect();
    Key::try_from(bytes?.as_slice()).ok()
}

fn encrypt(key: &Key, items: &Items) -> Result<Vec<u8>> {
    let nonce = XNonce::generate();
    let text = serde_json::to_vec(items)?;
    let sealed = XChaCha20Poly1305::new(key)
        .encrypt(&nonce, Payload { msg: &text, aad: FORMAT })
        .map_err(|_| CoreError::Internal("the vault could not be encrypted".into()))?;
    Ok([FORMAT, nonce.as_slice(), &sealed].concat())
}

/// `None`: not the right key, or the file was changed.
fn decrypt(key: &Key, file: &[u8]) -> Option<Items> {
    let (nonce, sealed) = file.strip_prefix(FORMAT)?.split_at_checked(NONCE)?;
    let nonce = XNonce::try_from(nonce).ok()?;
    let text = XChaCha20Poly1305::new(key).decrypt(&nonce, Payload { msg: sealed, aad: FORMAT }).ok()?;
    serde_json::from_slice(&text).ok()
}

impl Vault {
    fn works(&self, _operation: char) -> Result<()> {
        #[cfg(test)]
        if self.broken.lock().unwrap().contains(_operation) {
            return Err(CoreError::Internal("keychain out of order".into()));
        }
        Ok(())
    }

    fn keychain_get(&self, reference: &str) -> Result<Option<String>> {
        self.works('r')?;
        keychain::get(&self.service, reference)
    }

    fn keychain_set(&self, reference: &str, value: &str) -> Result<()> {
        self.works('w')?;
        keychain::set(&self.service, reference, value)
    }

    fn keychain_delete(&self, reference: &str) -> Result<()> {
        self.works('d')?;
        keychain::delete(&self.service, reference)
    }

    fn file(&self) -> PathBuf {
        self.dir.join("vault.json.enc")
    }

    fn key_file(&self) -> PathBuf {
        self.dir.join("vault.key")
    }

    /// One access at a time, also for another Kryn opened on the same folder. Until dropped.
    fn lock(&self) -> Result<File> {
        std::fs::create_dir_all(&self.dir)?;
        let lock = File::options().create(true).truncate(false).write(true).open(self.dir.join("vault.lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    /// Replaces a file at once: a crash leaves the old one or the new one. Under the lock: the
    /// temporary files found there were left by a crash, maybe with the key.
    fn replace(&self, path: &Path, content: &[u8]) -> Result<()> {
        // Readable by its owner only (Unix); on Windows, the data folder already is.
        for left in std::fs::read_dir(&self.dir)?.flatten() {
            if left.file_name().to_string_lossy().starts_with(TEMP_PREFIX) {
                let _ = std::fs::remove_file(left.path());
            }
        }
        let mut tmp = tempfile::Builder::new().prefix(TEMP_PREFIX).suffix(".tmp").tempfile_in(&self.dir)?;
        tmp.write_all(content)?;
        tmp.as_file().sync_all()?;
        // An antivirus may hold the file for a moment.
        for _ in 0..10 {
            match tmp.persist(path) {
                Err(e) if e.error.kind() == std::io::ErrorKind::PermissionDenied => tmp = e.file,
                r => return r.map(|_| ()).map_err(|e| e.error.into()),
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        tmp.persist(path).map(|_| ()).map_err(|e| e.error.into())
    }

    fn read(path: &Path) -> Result<Option<Vec<u8>>> {
        match std::fs::read(path) {
            Ok(b) => Ok(Some(b)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.into()),
        }
    }

    fn key_at(&self, place: KeyPlace) -> Result<Option<Key>> {
        let text = match place {
            KeyPlace::Keychain => self.keychain_get(KEY_ENTRY)?,
            KeyPlace::File => Self::read(&self.key_file())?.map(|b| String::from_utf8_lossy(&b).into_owned()),
        };
        Ok(text.and_then(|t| decode(&t)))
    }

    fn write_key(&self, place: KeyPlace, key: &Key) -> Result<()> {
        match place {
            KeyPlace::Keychain => self.keychain_set(KEY_ENTRY, &encode(key))?,
            KeyPlace::File => self.replace(&self.key_file(), encode(key).as_bytes())?,
        }
        match self.key_at(place)? {
            Some(k) if k == *key => Ok(()),
            _ => Err(CoreError::Internal("the key of the vault could not be read again".into())),
        }
    }

    fn delete_key(&self, place: KeyPlace) -> Result<()> {
        match place {
            KeyPlace::Keychain => self.keychain_delete(KEY_ENTRY),
            KeyPlace::File => match std::fs::remove_file(self.key_file()) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
                _ => Ok(()),
            },
        }
    }

    /// The key that opens the vault, where it is, and the content. Without a vault, the key
    /// left there if there is one.
    fn open(&self) -> Result<(Option<(KeyPlace, Key)>, Items)> {
        let file = Self::read(&self.file())?;
        let mut failure = None;
        for place in [KeyPlace::File, KeyPlace::Keychain] {
            match (self.key_at(place), &file) {
                (Ok(Some(key)), None) => return Ok((Some((place, key)), Items::new())),
                (Ok(Some(key)), Some(file)) => {
                    if let Some(items) = decrypt(&key, file) {
                        return Ok((Some((place, key)), items));
                    }
                }
                (Ok(None), _) => {}
                // It may still be in the other place.
                (Err(e), _) => failure = Some(e),
            }
        }
        match (file, failure) {
            (None, _) => Ok((None, Items::new())),
            (Some(_), Some(e)) => Err(e),
            (Some(_), None) => Err(unreadable()),
        }
    }

    fn new_key(&self, place: KeyPlace) -> Result<Key> {
        let key = Key::generate();
        // A keychain that cannot be read may hold the key of another vault: never replaced.
        let place = if self.key_at(KeyPlace::Keychain).is_err() { KeyPlace::File } else { place };
        match self.write_key(place, &key) {
            // Shown in the settings, with what it means.
            Err(e) if place == KeyPlace::Keychain => {
                eprintln!("key of the vault kept in a file: {e}");
                self.write_key(KeyPlace::File, &key)?;
            }
            r => r?,
        }
        Ok(key)
    }

    fn save(&self, key: &Key, items: &Items) -> Result<()> {
        self.replace(&self.file(), &encrypt(key, items)?)
    }

    fn put(&self, reference: &str, to: Option<&str>, value: &str) -> Result<()> {
        let (key, mut items) = self.open()?;
        let key = key.map_or_else(|| self.new_key(self.prefer), |(_, k)| Ok(k))?;
        let saved_at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        items.insert(reference.into(), Item { value: value.into(), to: to.map(Into::into), saved_at });
        self.save(&key, &items)
    }

    /// Only the API keys of the providers were published outside the vault.
    fn before_the_vault(reference: &str) -> bool {
        reference.starts_with("provider:")
    }

    fn set(&self, reference: &str, to: Option<&str>, value: &str) -> Result<()> {
        let value = value.trim();
        if value.is_empty() {
            return Err(CoreError::InvalidInput("The key is empty.".into()));
        }
        let _lock = self.lock()?;
        self.put(reference, to, value)?;
        // What is in the vault is read first: an older key left there no longer serves.
        if Self::before_the_vault(reference)
            && let Err(e) = self.keychain_delete(reference)
        {
            eprintln!("{reference} also stays outside the vault: {e}");
        }
        Ok(())
    }

    fn get(&self, reference: &str, to: Option<&str>) -> Result<Option<String>> {
        let _lock = self.lock()?;
        if let Some(item) = self.open()?.1.remove(reference) {
            if item.value.is_empty() {
                return Ok(None);
            }
            if item.to.as_deref() != to {
                let place = |to: Option<&str>| to.unwrap_or("a program of this computer").to_owned();
                return Err(CoreError::InvalidInput(format!(
                    "This key was entered for {}, not for {}: enter it again.",
                    place(item.to.as_deref()),
                    place(to)
                )));
            }
            return Ok(Some(item.value));
        }
        if !Self::before_the_vault(reference) {
            return Ok(None);
        }
        let Some(value) = self.keychain_get(reference)? else { return Ok(None) };
        self.put(reference, to, &value)?;
        // It is in the vault now. If this fails, deleting the key will try again.
        if let Err(e) = self.keychain_delete(reference) {
            eprintln!("{reference} also stays outside the vault: {e}");
        }
        Ok(Some(value))
    }

    fn delete(&self, reference: &str) -> Result<()> {
        let _lock = self.lock()?;
        let left = Self::before_the_vault(reference) && self.keychain_delete(reference).is_err();
        if left {
            // Deleted all the same: an empty value hides the key left in the keychain.
            return self.put(reference, None, "");
        }
        if let (Some((_, key)), mut items) = self.open()?
            && items.remove(reference).is_some()
        {
            self.save(&key, &items)?;
        }
        Ok(())
    }

    fn status(&self) -> Result<Status> {
        let _lock = self.lock()?;
        let (key, items, error) = match self.open() {
            Ok((key, items)) => (key, items, None),
            Err(e) => (None, Items::new(), Some(e.to_string())),
        };
        let other = |place| if place == KeyPlace::File { KeyPlace::Keychain } else { KeyPlace::File };
        Ok(Status {
            unfinished: key.as_ref().is_some_and(|(place, k)| matches!(self.key_at(other(*place)), Ok(Some(o)) if o == *k)),
            key_place: key.map(|(place, _)| place),
            keychain: cfg!(windows),
            lost: error.is_some() && self.is_lost(),
            error,
            items: items.into_iter().filter(|(_, i)| !i.value.is_empty()).map(|(reference, i)| ItemInfo { reference, to: i.to, saved_at: i.saved_at }).collect(),
        })
    }

    fn move_key(&self, to: KeyPlace) -> Result<()> {
        let _lock = self.lock()?;
        let Some((_, key)) = self.open()?.0 else {
            return Err(CoreError::InvalidInput("The vault is empty: it has no key to move yet.".into()));
        };
        self.write_key(to, &key)?;
        // What was read again there, on what is really stored.
        let opens = match (self.key_at(to)?, Self::read(&self.file())?) {
            (Some(k), Some(file)) => decrypt(&k, &file).is_some(),
            (k, None) => k.is_some(),
            _ => false,
        };
        if !opens {
            return Err(unreadable());
        }
        self.delete_key(if to == KeyPlace::File { KeyPlace::Keychain } else { KeyPlace::File })
    }

    /// Not when something could not be read: the key may be there.
    fn is_lost(&self) -> bool {
        let read = |place| self.key_at(place).is_ok();
        matches!(Self::read(&self.file()), Ok(Some(_))) && read(KeyPlace::File) && read(KeyPlace::Keychain) && self.open().is_err()
    }

    fn start_over(&self) -> Result<()> {
        let _lock = self.lock()?;
        if !self.is_lost() {
            return Err(CoreError::InvalidInput("The vault is not lost: there is no reason to start a new one.".into()));
        }
        // One put aside before may still be opened with a key kept elsewhere.
        let aside = (1..)
            .map(|n| self.dir.join(format!("vault.json.enc.old{}", if n == 1 { String::new() } else { n.to_string() })))
            .find(|p| !p.exists());
        Ok(std::fs::rename(self.file(), aside.unwrap_or_default())?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: Option<&str> = Some("https://a.example");

    fn new(prefer: KeyPlace) -> (tempfile::TempDir, Vault) {
        let tmp = tempfile::tempdir().unwrap();
        // Its own name in the keychain, emptied by the tests that use it.
        let service = format!("dev.kryn.unit-tests.{}", tmp.path().file_name().unwrap().to_string_lossy());
        let v = Vault { dir: tmp.path().join("vault"), service, prefer, broken: Default::default() };
        (tmp, v)
    }

    #[test]
    fn kept_encrypted_and_bound_to_its_server() {
        let (_tmp, v) = new(KeyPlace::File);
        assert_eq!(v.get("mcp:x", A).unwrap(), None);
        assert_eq!((v.status().unwrap().key_place, v.file().exists()), (None, false));
        v.set("mcp:x", A, " sk-one ").unwrap();
        v.set("mcp:y", None, &"long".repeat(5000)).unwrap();
        assert_eq!(v.get("mcp:x", A).unwrap().as_deref(), Some("sk-one"));
        assert_eq!(v.get("mcp:y", None).unwrap().unwrap().len(), 20_000);
        let before = std::fs::read(v.file()).unwrap();
        assert!(!before.windows(6).any(|w| w == b"sk-one") && !before.windows(7).any(|w| w == b"example"));
        for other in [Some("https://b.example"), None] {
            assert!(v.get("mcp:x", other).unwrap_err().to_string().contains("entered for https://a.example"));
        }
        assert_eq!(v.set("mcp:x", A, "  ").unwrap_err().code(), "invalid_input");
        let shown = serde_json::to_string(&v.status().unwrap()).unwrap();
        assert!(shown.contains("a.example") && !shown.contains("sk-one"), "{shown}");
        v.delete("mcp:x").unwrap();
        v.delete("mcp:x").unwrap();
        assert_eq!(v.get("mcp:x", A).unwrap(), None);
        assert_eq!(v.status().unwrap().items.len(), 1);
    }

    #[test]
    fn a_changed_file_or_a_lost_key_is_never_replaced() {
        let (_tmp, v) = new(KeyPlace::File);
        v.set("mcp:x", A, "one").unwrap();
        let (good, key) = (std::fs::read(v.file()).unwrap(), std::fs::read(v.key_file()).unwrap());
        let mut bad = good.clone();
        *bad.last_mut().unwrap() ^= 1;
        for (file, key_text) in [(&bad, Some(&key)), (&good, None), (&good, Some(&b"00".repeat(32))), (&b"cut".to_vec(), Some(&key))] {
            std::fs::write(v.file(), file).unwrap();
            let _ = std::fs::remove_file(v.key_file());
            if let Some(k) = key_text {
                std::fs::write(v.key_file(), k).unwrap();
            }
            assert!(v.get("mcp:x", A).is_err() && v.set("mcp:z", A, "two").is_err() && v.delete("mcp:x").is_err());
            assert!(v.status().unwrap().error.is_some());
            assert_eq!(&std::fs::read(v.file()).unwrap(), file);
        }
        // Back with the right ones; a new vault is only for one that does not open.
        std::fs::write(v.file(), &good).unwrap();
        assert_eq!(v.get("mcp:x", A).unwrap().as_deref(), Some("one"));
        assert!(v.start_over().is_err());
        std::fs::remove_file(v.key_file()).unwrap();
        v.start_over().unwrap();
        v.set("mcp:x", A, "two").unwrap();
        assert_eq!(v.get("mcp:x", A).unwrap().as_deref(), Some("two"));
        assert_eq!(std::fs::read(v.dir.join("vault.json.enc.old")).unwrap(), good);
        // Lost again: the first one put aside stays.
        std::fs::remove_file(v.key_file()).unwrap();
        v.start_over().unwrap();
        assert_eq!(std::fs::read(v.dir.join("vault.json.enc.old")).unwrap(), good);
        assert!(v.dir.join("vault.json.enc.old2").exists());
    }

    #[test]
    fn a_value_of_a_local_program_is_not_for_a_server() {
        let (_tmp, v) = new(KeyPlace::File);
        v.set("mcp:x", None, "one").unwrap();
        assert!(v.get("mcp:x", A).unwrap_err().to_string().contains("a program of this computer"));
    }

    /// Nothing here reaches the real keychain: all its operations fail.
    #[test]
    fn a_keychain_out_of_order() {
        let (_tmp, v) = new(KeyPlace::Keychain);
        *v.broken.lock().unwrap() = "rwd";
        v.set("provider:1", A, "one").unwrap();
        assert_eq!(v.get("provider:1", A).unwrap().as_deref(), Some("one"));
        assert_eq!(v.status().unwrap().key_place, Some(KeyPlace::File));
        v.delete("provider:1").unwrap();
        assert_eq!(v.get("provider:1", A).unwrap(), None);
        assert!(v.status().unwrap().items.is_empty());
        // The key may be in the keychain: nothing is put aside, and no error is hidden.
        let key = std::fs::read(v.key_file()).unwrap();
        std::fs::remove_file(v.key_file()).unwrap();
        let s = v.status().unwrap();
        assert!(s.error.is_some() && !s.lost);
        assert!(v.start_over().is_err() && v.set("provider:1", A, "two").is_err() && !v.key_file().exists());
        std::fs::write(v.key_file(), key).unwrap();
        assert!(v.status().unwrap().error.is_none());
    }

    /// Uses the real Credential Manager, under a name of its own.
    #[cfg(windows)]
    #[test]
    fn a_keychain_that_fails_for_a_moment() {
        let (_tmp, v) = new(KeyPlace::Keychain);
        keychain::set(&v.service, "provider:1", "old").unwrap();
        v.set("mcp:x", A, "one").unwrap();
        // Without the vault file, its key in the keychain is not replaced.
        let (file, key) = (std::fs::read(v.file()).unwrap(), v.key_at(KeyPlace::Keychain).unwrap());
        std::fs::remove_file(v.file()).unwrap();
        *v.broken.lock().unwrap() = "r";
        v.set("mcp:y", A, "two").unwrap();
        // An old key that could not be deleted does not come back.
        *v.broken.lock().unwrap() = "d";
        v.set("provider:1", A, "new").unwrap();
        v.delete("provider:1").unwrap();
        *v.broken.lock().unwrap() = "";
        assert_eq!(v.get("provider:1", A).unwrap(), None);
        assert_eq!(v.key_at(KeyPlace::Keychain).unwrap(), key);
        std::fs::write(v.file(), file).unwrap();
        assert_eq!(v.get("mcp:x", A).unwrap().as_deref(), Some("one"));
        v.delete_key(KeyPlace::Keychain).unwrap();
        v.keychain_delete("provider:1").unwrap();
    }

    #[test]
    fn several_at_once() {
        let (_tmp, v) = new(KeyPlace::File);
        std::thread::scope(|s| {
            for n in 0..8 {
                let v = &v;
                s.spawn(move || {
                    v.set(&format!("mcp:{n}"), None, "x").unwrap();
                    v.set(&format!("mcp:gone{n}"), None, "x").unwrap();
                    v.delete(&format!("mcp:gone{n}")).unwrap();
                });
            }
        });
        assert_eq!(v.status().unwrap().items.len(), 8);
    }

    /// Uses the real Credential Manager, under a name of its own.
    #[cfg(windows)]
    #[test]
    fn the_key_moves_without_losing_the_vault() {
        let (_tmp, v) = new(KeyPlace::Keychain);
        assert!(v.move_key(KeyPlace::File).is_err());
        v.set("mcp:x", A, "one").unwrap();
        let state = || {
            let s = v.status().unwrap();
            assert_eq!(v.get("mcp:x", A).unwrap().as_deref(), Some("one"));
            (s.key_place, s.unfinished)
        };
        assert_eq!((state(), v.key_file().exists()), ((Some(KeyPlace::Keychain), false), false));
        let key = v.key_at(KeyPlace::Keychain).unwrap().unwrap();
        // Interrupted once the new place is written: still opens, and doing it again ends it.
        v.write_key(KeyPlace::File, &key).unwrap();
        assert_eq!(state(), (Some(KeyPlace::File), true));
        v.move_key(KeyPlace::File).unwrap();
        assert_eq!((state(), v.key_at(KeyPlace::Keychain).unwrap()), ((Some(KeyPlace::File), false), None));
        v.move_key(KeyPlace::Keychain).unwrap();
        assert_eq!((state(), v.key_file().exists()), ((Some(KeyPlace::Keychain), false), false));
        v.delete_key(KeyPlace::Keychain).unwrap();
    }

    /// Uses the real Credential Manager, under a name of its own.
    #[cfg(windows)]
    #[test]
    fn keys_from_before_the_vault_are_taken_in() {
        let (_tmp, v) = new(KeyPlace::File);
        for r in ["provider:1", "provider:2", "provider:3"] {
            keychain::set(&v.service, r, "old").unwrap();
        }
        assert_eq!(v.get("provider:1", A).unwrap().as_deref(), Some("old"));
        assert_eq!(v.status().unwrap().items[0].to.as_deref(), A);
        // Replaced or deleted before it was ever read: the old one does not come back.
        v.set("provider:2", A, "new").unwrap();
        v.delete("provider:3").unwrap();
        assert_eq!((v.get("provider:2", A).unwrap().as_deref(), v.get("provider:3", A).unwrap()), (Some("new"), None));
        for r in ["provider:1", "provider:2", "provider:3"] {
            assert_eq!(keychain::get(&v.service, r).unwrap(), None);
        }
    }
}
