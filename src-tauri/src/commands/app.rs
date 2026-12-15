use serde::Serialize;
use tauri::State;

use crate::state::AppState;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    version: &'static str,
    data_dir: String,
    /// Set when the databases could not be opened; the UI must display it.
    storage_error: Option<String>,
}

#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppStatus {
    AppStatus {
        version: localpilot_core::VERSION,
        data_dir: state.data_dir.display().to_string(),
        storage_error: state.storage_error().map(str::to_owned),
    }
}

/// Opens an http(s) link from a conversation in the default browser. Other schemes
/// (file:, javascript:…) are refused: model output is untrusted.
#[tauri::command]
pub fn open_external(app: tauri::AppHandle, url: String) -> localpilot_core::Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(localpilot_core::CoreError::InvalidInput(format!(
            "Link not opened: only http(s) links are allowed ({url})."
        )));
    }
    app.opener()
        .open_url(url.trim(), None::<&str>)
        .map_err(|e| localpilot_core::CoreError::Internal(format!("could not open the link: {e}")))
}
