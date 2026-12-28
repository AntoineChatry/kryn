//! Kryn core. Contains all business logic and never depends on Tauri,
//! so it can be tested with `cargo test` without a WebView (see docs/DESIGN.md, D1).

pub mod activity;
pub mod agents;
pub mod antigravity;
pub mod assist;
pub mod backup;
mod caution;
pub mod chatgpt;
pub mod checks;
pub mod delegation;
pub mod diff;
pub mod documents;
pub mod duels;
pub mod error;
pub mod files;
pub mod folders;
pub mod git;
mod history;
pub mod llm;
pub mod loops;
pub mod mcp;
pub mod model_params;
pub mod page_tests;
pub mod paths;
pub mod permissions;
pub mod plans;
pub mod process;
pub mod project_file;
pub mod projects;
pub mod prompts;
pub mod providers;
pub mod recycle;
pub mod review;
pub mod routing;
pub mod run_commands;
pub mod schedules;
pub mod search;
pub mod secrets;
pub mod sensitive;
pub mod session_export;
pub mod sessions;
pub mod skills;
pub mod slots;
pub mod storage;
pub mod system;
pub mod terminal;
pub mod tool_calls;
pub mod tools;
pub mod web_preview;

pub use error::{CoreError, Result};

/// Application version, taken from the workspace manifest.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[cfg(test)]
mod tests {
    #[test]
    fn version_is_semver_like() {
        assert_eq!(super::VERSION.split('.').count(), 3);
    }
}
