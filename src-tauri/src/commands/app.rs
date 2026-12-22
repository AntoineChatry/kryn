use kryn_core::backup::Restored;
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
    /// A backup took their place at this start.
    restored: Option<Restored>,
    /// Why the one asked for did not: they are as before.
    restore_error: Option<String>,
    /// Why a new version of Kryn opened them without saving them first.
    unsaved: Option<String>,
}

#[tauri::command]
pub fn app_status(state: State<'_, AppState>) -> AppStatus {
    AppStatus {
        version: kryn_core::VERSION,
        data_dir: state.data_dir.display().to_string(),
        storage_error: state.storage_error().map(str::to_owned),
        restored: state.restored.as_ref().ok().cloned().flatten(),
        restore_error: state.restored.as_ref().err().cloned(),
        unsaved: state.unsaved.clone(),
    }
}

/// Opens an http(s) link from a conversation in the default browser. Other schemes
/// (file:, javascript:…) are refused: model output is untrusted.
#[tauri::command]
pub fn open_external(app: tauri::AppHandle, url: String) -> kryn_core::Result<()> {
    use tauri_plugin_opener::OpenerExt;
    let lower = url.trim().to_ascii_lowercase();
    if !(lower.starts_with("http://") || lower.starts_with("https://")) {
        return Err(kryn_core::CoreError::InvalidInput(format!(
            "Link not opened: only http(s) links are allowed ({url})."
        )));
    }
    app.opener()
        .open_url(url.trim(), None::<&str>)
        .map_err(|e| kryn_core::CoreError::Internal(format!("could not open the link: {e}")))
}

/// A notification of Windows (end of a turn, a decision awaited), shown by the interface when
/// Kryn is not in front. Texts are cut: they come from session titles.
#[tauri::command]
pub async fn notify(app: tauri::AppHandle, state: State<'_, AppState>, title: String, body: String) -> kryn_core::Result<()> {
    let id = app.config().identifier.clone();
    let dir = state.data_dir.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
        let mut n = notify_rust::Notification::new();
        n.summary(&cut(&title, 120)).body(&cut(&body, 240));
        #[cfg(windows)]
        {
            register_notifications(&id, &dir);
            n.app_id(&id);
        }
        #[cfg(not(windows))]
        let _ = (&id, &dir);
        n.show().map(|_| ())
    })
    .await
    .map_err(|e| kryn_core::CoreError::Internal(format!("could not show the notification: {e}")))?
    .map_err(|e| kryn_core::CoreError::Internal(format!("could not show the notification: {e}")))
}

/// Windows shows a notification under the name and icon given to its sender, `id`. An installer
/// gives them through its shortcut; without one (run from `target`), they are given here, for
/// the user only. Otherwise they would come from "PowerShell". Once per start; a failure only
/// leaves the default name.
#[cfg(windows)]
fn register_notifications(id: &str, dir: &std::path::Path) {
    use winreg::{RegKey, enums::HKEY_CURRENT_USER};
    static DONE: std::sync::Once = std::sync::Once::new();
    DONE.call_once(|| {
        let icon = dir.join("notification-icon.png");
        if !icon.exists() {
            let _ = std::fs::write(&icon, include_bytes!("../../icons/128x128.png"));
        }
        let path = format!(r"Software\Classes\AppUserModelId\{id}");
        if let Ok((key, _)) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path) {
            let _ = key.set_value("DisplayName", &"Kryn");
            let _ = key.set_value("IconUri", &icon.display().to_string());
        }
    });
}

/// Title bar and background of the window, for the theme of the interface. `dark`: `None`
/// follows Windows. `background`: `#rrggbb`, shown before the interface is drawn.
#[tauri::command]
pub fn window_set_theme(window: tauri::WebviewWindow, dark: Option<bool>, background: String) -> kryn_core::Result<()> {
    let color = parse_color(&background)
        .ok_or_else(|| kryn_core::CoreError::InvalidInput(format!("not a #rrggbb colour: {background}")))?;
    let theme = dark.map(|d| if d { tauri::Theme::Dark } else { tauri::Theme::Light });
    let failed = |e: tauri::Error| kryn_core::CoreError::Internal(format!("could not change the window: {e}"));
    window.set_theme(theme).map_err(failed)?;
    window.set_background_color(Some(color)).map_err(failed)
}

fn parse_color(hex: &str) -> Option<tauri::window::Color> {
    let digits = hex.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let byte = |i: usize| u8::from_str_radix(&digits[i..i + 2], 16).ok();
    Some(tauri::window::Color(byte(0)?, byte(2)?, byte(4)?, 255))
}

/// Backgrounds of the themes, as `BACKGROUND` in `src/lib/theme.ts`.
const NIGHT: &str = "#08111d";
const GRAPHITE: &str = "#161718";
const LIGHT: &str = "#f6f8fb";

/// At startup, before the interface is drawn: the title bar and background of the theme
/// chosen in Settings (`ui.theme`, absent: that of Windows), so that the window does not
/// show another one for an instant.
pub fn startup_theme(window: &tauri::WebviewWindow, state: &AppState) {
    let chosen = state
        .storage()
        .ok()
        .and_then(|s| kryn_core::storage::settings::get(&s.config, "ui.theme").ok().flatten());
    let (theme, background) = match chosen.as_ref().and_then(|v| v.as_str()) {
        Some("night") => (Some(tauri::Theme::Dark), NIGHT),
        Some("graphite") => (Some(tauri::Theme::Dark), GRAPHITE),
        Some("light") => (Some(tauri::Theme::Light), LIGHT),
        _ => (None, if window.theme().is_ok_and(|t| t == tauri::Theme::Light) { LIGHT } else { NIGHT }),
    };
    let _ = window.set_theme(theme);
    if let Some(color) = parse_color(background) {
        let _ = window.set_background_color(Some(color));
    }
}

#[cfg(test)]
mod tests {
    use super::parse_color;

    #[test]
    fn colours() {
        assert_eq!(parse_color("#08111d"), Some(tauri::window::Color(8, 17, 29, 255)));
        assert_eq!(parse_color("#F6F8FB"), Some(tauri::window::Color(246, 248, 251, 255)));
        for bad in ["08111d", "#08111", "#08111dd", "#0g111d", "", "#é8111d"] {
            assert_eq!(parse_color(bad), None, "{bad}");
        }
    }
}
