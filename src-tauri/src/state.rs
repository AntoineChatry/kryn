use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use kryn_core::backup::{self, Restored};
use kryn_core::llm::{self, HttpClient, ProviderRuntime};
use kryn_core::mcp::client::Servers;
use kryn_core::sessions::{self, CancellationToken};
use kryn_core::loops::Loop;
use kryn_core::{duels, plans};
use kryn_core::slots::Slots;
use kryn_core::storage::Storage;
use kryn_core::system::Monitor;
use kryn_core::terminal::Terminals;
use kryn_core::tool_calls::Confirmations;
use kryn_core::{CoreError, Result};

#[derive(Default)]
pub struct RemoteRuntime {
    pub known: HashMap<i64, (Instant, ProviderRuntime)>,
    /// Incremented when a provider changes: what was asked before no longer applies.
    pub generation: u64,
}

impl RemoteRuntime {
    /// To call once the change is stored.
    pub fn forget(&mut self) {
        self.known.clear();
        self.generation += 1;
    }
}

/// Shared application state.
///
/// If the databases cannot be opened (e.g. schema from a newer version), the app still
/// starts and reports the error through `app_status` instead of crashing silently
/// (release builds have no console).
pub struct AppState {
    pub data_dir: PathBuf,
    storage: std::result::Result<Arc<Storage>, String>,
    /// Backup that took the place of the databases at this start.
    pub restored: std::result::Result<Option<Restored>, String>,
    /// Why a new version of Kryn opened them without saving them first.
    pub unsaved: Option<String>,
    /// Held while the automatic backup is made or changed.
    pub auto_backup: tauri::async_runtime::Mutex<()>,
    /// Why the last one failed.
    pub auto_backup_error: Mutex<Option<String>>,
    /// Shared HTTP client (connection pool) for model servers.
    pub http: HttpClient,
    /// Generations in progress, by session id (one at a time per session).
    runs: Mutex<HashMap<i64, CancellationToken>>,
    /// Checks of the project running, by session id.
    checks: Mutex<HashMap<i64, CancellationToken>>,
    /// "Until it passes", by session id: at work or ended.
    loops: Mutex<HashMap<i64, Loop>>,
    /// Questions asked beside a session being answered, by session id.
    sides: Mutex<HashMap<i64, CancellationToken>>,
    /// Last known state of the remote providers, by id (see `runtime_status`).
    remote_runtime: Mutex<RemoteRuntime>,
    /// Tool calls waiting for the user's decision.
    pub confirmations: Arc<Confirmations>,
    /// Answers generated at the same time by each provider.
    pub slots: Arc<Slots>,
    /// MCP servers turned on.
    pub mcp: Servers,
    /// Held while a server is saved, deleted or started: what runs is what is stored.
    pub mcp_changes: tauri::async_runtime::Mutex<()>,
    /// Sign-in to an MCP server under way: a new one replaces it.
    pub mcp_sign_in: Mutex<CancellationToken>,
    /// Same, to ChatGPT.
    pub chatgpt_sign_in: Mutex<CancellationToken>,
    /// Terminals of the user.
    pub terminals: Arc<Terminals>,
    /// Load of the computer, measured while the Monitoring screen is open.
    pub monitor: Arc<Mutex<Monitor>>,
    /// Held while tasks of plans start or stop.
    pub plans: tauri::async_runtime::Mutex<()>,
    /// Held while contestants of duels start or stop.
    pub duels: tauri::async_runtime::Mutex<()>,
    /// Held while the command of a duel runs.
    pub duel_checks: tauri::async_runtime::Mutex<()>,
    /// Texts of the Files screen are not saved: only the interface has them.
    pub unsaved_files: AtomicBool,
}

impl AppState {
    pub fn init(dir: &Path) -> Self {
        let restored = backup::apply(dir);
        // Half replaced, they must not be opened, nor created again.
        let blocked = if backup::unfinished(dir) { restored.as_ref().err().map(ToString::to_string) } else { None };
        let (opened, unsaved) = match blocked {
            Some(e) => (Err(CoreError::InvalidInput(e)), None),
            None => backup::open(dir),
        };
        let storage = opened.and_then(|s| {
            // What was generating when the app stopped is marked interrupted, never resumed.
            sessions::recover_interrupted(&s.data)?;
            plans::recover_interrupted(&s.data)?;
            duels::recover_interrupted(&s.data)?;
            Ok(s)
        });
        Self {
            data_dir: dir.to_path_buf(),
            storage: storage.map(Arc::new).map_err(|e| e.to_string()),
            restored: restored.map_err(|e| e.to_string()),
            unsaved: unsaved.map(|e| e.to_string()),
            auto_backup: tauri::async_runtime::Mutex::new(()),
            auto_backup_error: Mutex::default(),
            http: llm::http_client(),
            runs: Mutex::new(HashMap::new()),
            checks: Mutex::default(),
            loops: Mutex::default(),
            sides: Mutex::default(),
            remote_runtime: Mutex::default(),
            confirmations: Arc::default(),
            slots: Arc::default(),
            mcp: Servers::default(),
            mcp_changes: tauri::async_runtime::Mutex::new(()),
            mcp_sign_in: Mutex::default(),
            chatgpt_sign_in: Mutex::default(),
            terminals: Arc::default(),
            monitor: Arc::default(),
            plans: tauri::async_runtime::Mutex::new(()),
            duels: tauri::async_runtime::Mutex::new(()),
            duel_checks: tauri::async_runtime::Mutex::new(()),
            unsaved_files: AtomicBool::new(false),
        }
    }

    pub fn storage(&self) -> Result<Arc<Storage>> {
        self.storage
            .clone()
            .map_err(|e| CoreError::Internal(format!("storage unavailable: {e}")))
    }

    pub fn runs(&self) -> Result<MutexGuard<'_, HashMap<i64, CancellationToken>>> {
        self.runs.lock().map_err(|_| CoreError::Internal("runs lock poisoned".into()))
    }

    pub fn checks(&self) -> Result<MutexGuard<'_, HashMap<i64, CancellationToken>>> {
        self.checks.lock().map_err(|_| CoreError::Internal("checks lock poisoned".into()))
    }

    pub fn loops(&self) -> Result<MutexGuard<'_, HashMap<i64, Loop>>> {
        self.loops.lock().map_err(|_| CoreError::Internal("loops lock poisoned".into()))
    }

    pub fn sides(&self) -> Result<MutexGuard<'_, HashMap<i64, CancellationToken>>> {
        self.sides.lock().map_err(|_| CoreError::Internal("sides lock poisoned".into()))
    }

    /// No session nor check at work: Kryn may close by itself.
    pub fn idle(&self) -> Result<bool> {
        // A loop has moments between an answer and a check.
        Ok(self.runs()?.is_empty() && self.checks()?.is_empty() && !self.loops()?.values().any(Loop::active))
    }

    /// To call before Kryn closes by itself.
    pub fn check_files_saved(&self) -> Result<()> {
        if self.unsaved_files.load(Ordering::Relaxed) {
            return Err(CoreError::InvalidInput("Files are not saved: save them in the Files screen, or discard their changes.".into()));
        }
        Ok(())
    }

    pub fn remote_runtime(&self) -> Result<MutexGuard<'_, RemoteRuntime>> {
        self.remote_runtime.lock().map_err(|_| CoreError::Internal("runtime lock poisoned".into()))
    }

    pub fn storage_error(&self) -> Option<&str> {
        self.storage.as_ref().err().map(String::as_str)
    }
}

/// Runs a blocking storage operation off the async runtime threads.
pub async fn with_storage<T, F>(state: &AppState, f: F) -> Result<T>
where
    T: Send + 'static,
    F: FnOnce(&Storage) -> Result<T> + Send + 'static,
{
    let storage = state.storage()?;
    tauri::async_runtime::spawn_blocking(move || f(&storage))
        .await
        .map_err(|e| CoreError::Internal(format!("storage task failed: {e}")))?
}
