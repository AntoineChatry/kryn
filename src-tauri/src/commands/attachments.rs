//! Files and images attached to a message: chosen in a dialog, dropped, or pasted. They are
//! checked at once, and read again when the message is sent. An image that is not a file
//! (pasted, or captured from the web preview) becomes one in the folder of the captures.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use base64::Engine;
use kryn_core::sessions::{self, unsent, AttachmentMeta};
use kryn_core::{documents, CoreError, Result};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_dialog::DialogExt;

use crate::state::AppState;

/// An image is read again when its message is sent, and `data.db` has it from then on.
const KEPT: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Default, Serialize)]
pub struct PickedAttachments {
    files: Vec<AttachmentMeta>,
    /// Files refused (too large, binary…), with the reason.
    errors: Vec<String>,
    /// Documents that need a password (`attachments_unlock`).
    locked: Vec<PathBuf>,
}

fn meta(path: &Path) -> Result<AttachmentMeta> {
    Ok((&sessions::read_attachment(path)?).into())
}

fn checked(paths: Vec<PathBuf>) -> PickedAttachments {
    let mut out = PickedAttachments::default();
    for path in paths {
        match meta(&path) {
            Ok(a) => out.files.push(a),
            Err(CoreError::Locked(_)) => out.locked.push(path),
            Err(e) => out.errors.push(e.to_string()),
        }
    }
    out
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| CoreError::Internal(format!("attachment task failed: {e}")))
}

/// Native file picker for attachments (texts, images).
#[tauri::command]
pub async fn attachments_pick(app: AppHandle, start_dir: Option<String>, title: String) -> Result<PickedAttachments> {
    blocking(move || {
        let mut d = app.dialog().file().set_title(title);
        if let Some(dir) = start_dir {
            d = d.set_directory(dir);
        }
        let (mut paths, mut errors) = (vec![], vec![]);
        for file in d.blocking_pick_files().unwrap_or_default() {
            match file.into_path() {
                Ok(p) => paths.push(p),
                Err(e) => errors.push(format!("Unsupported path: {e}")),
            }
        }
        let mut out = checked(paths);
        out.errors.extend(errors);
        out
    })
    .await
}

/// Files dropped on a conversation.
#[tauri::command]
pub async fn attachments_dropped(paths: Vec<PathBuf>) -> Result<PickedAttachments> {
    blocking(|| checked(paths)).await
}

/// A document that needs a password. Its text stays in memory, for when its message is sent.
#[tauri::command]
pub async fn attachments_unlock(path: PathBuf, password: String) -> Result<AttachmentMeta> {
    blocking(move || {
        documents::unlock(&path, &password)?;
        meta(&path)
    })
    .await?
}

/// Files copied in the Explorer: the page only gets their content, not where they are.
/// Nothing if the clipboard holds something else.
#[tauri::command]
pub async fn attachments_clipboard() -> Result<PickedAttachments> {
    blocking(|| Ok(checked(clipboard::files()?))).await?
}

/// An image pasted, in base64.
#[tauri::command]
pub async fn attachments_image(app: AppHandle, data: String) -> Result<AttachmentMeta> {
    let image = base64::engine::general_purpose::STANDARD
        .decode(data)
        .map_err(|e| CoreError::InvalidInput(format!("This image cannot be read: {e}")))?;
    keep(&app, "pasted", image).await
}

fn folder(app: &AppHandle) -> Result<PathBuf> {
    let dir = app.path().app_local_data_dir().map_err(|e| CoreError::Internal(format!("no data folder: {e}")))?;
    Ok(dir.join("captures"))
}

/// Files that messages not sent yet still need.
fn needed(app: &AppHandle) -> Result<Vec<PathBuf>> {
    let all = unsent::list(&app.state::<AppState>().storage()?.data)?;
    Ok(all.into_iter().flat_map(|u| u.attachments).map(|a| a.path.into()).collect())
}

/// Removes the images of the days before, but those still needed.
fn tidy(dir: &Path, needed: &[PathBuf]) {
    let now = SystemTime::now();
    for file in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = file.metadata().and_then(|m| m.modified()).ok().and_then(|t| now.duration_since(t).ok());
        if age.is_some_and(|a| a > KEPT) && !needed.contains(&file.path()) {
            let _ = std::fs::remove_file(file.path());
        }
    }
}

/// At startup.
pub fn init(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let (Ok(dir), Ok(needed)) = (folder(&app), needed(&app)) {
            tidy(&dir, &needed);
        }
    });
}

/// Writes again the images of a message that is started again, whose files are gone.
pub fn restore(app: &AppHandle, images: Vec<(PathBuf, Vec<u8>)>) -> Result<()> {
    let dir = folder(app)?;
    // Nowhere else: the other files are those of the user.
    for (path, data) in images.into_iter().filter(|(p, _)| p.parent() == Some(&dir) && !p.exists()) {
        std::fs::create_dir_all(&dir)?;
        std::fs::write(path, data)?;
    }
    Ok(())
}

/// Makes a file of this image (PNG or JPEG).
pub async fn keep(app: &AppHandle, name: &'static str, image: Vec<u8>) -> Result<AttachmentMeta> {
    let dir = folder(app)?;
    let app = app.clone();
    blocking(move || write(&dir, name, &image, &needed(&app)?)).await?
}

fn write(dir: &Path, name: &str, image: &[u8], needed: &[PathBuf]) -> Result<AttachmentMeta> {
    std::fs::create_dir_all(dir)?;
    tidy(dir, needed);
    let id = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let extension = if image.starts_with(&[0xFF, 0xD8]) { "jpg" } else { "png" };
    let path = dir.join(format!("{name}-{id}.{extension}"));
    std::fs::write(&path, image)?;
    meta(&path).inspect_err(|_| {
        let _ = std::fs::remove_file(&path);
    })
}

#[cfg(windows)]
mod clipboard {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::ptr::null_mut;

    use kryn_core::{CoreError, Result};
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard};
    use windows_sys::Win32::System::Ole::CF_HDROP;
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

    pub fn files() -> Result<Vec<PathBuf>> {
        // SAFETY: the list belongs to the clipboard, and is read before it is closed.
        unsafe {
            if IsClipboardFormatAvailable(CF_HDROP as u32) == 0 {
                return Ok(vec![]);
            }
            // Another program may be reading it.
            let opened = (0..10).any(|n| {
                if n > 0 {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                OpenClipboard(null_mut()) != 0
            });
            if !opened {
                return Err(CoreError::Internal("The clipboard is used by another program: try again.".into()));
            }
            let list = GetClipboardData(CF_HDROP as u32);
            let files = if list.is_null() { vec![] } else { paths(list) };
            CloseClipboard();
            Ok(files)
        }
    }

    /// # Safety
    /// `list` must be a valid list of files.
    pub unsafe fn paths(list: HDROP) -> Vec<PathBuf> {
        // SAFETY: Windows writes at most the length it is given.
        unsafe {
            (0..DragQueryFileW(list, u32::MAX, null_mut(), 0))
                .map(|n| {
                    let mut name = vec![0u16; DragQueryFileW(list, n, null_mut(), 0) as usize + 1];
                    let len = DragQueryFileW(list, n, name.as_mut_ptr(), name.len() as u32) as usize;
                    OsString::from_wide(&name[..len]).into()
                })
                .collect()
        }
    }
}

#[cfg(not(windows))]
mod clipboard {
    pub fn files() -> kryn_core::Result<Vec<std::path::PathBuf>> {
        Ok(vec![])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder() -> PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("kryn-attachments-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn images_are_kept_for_a_day() {
        let dir = folder();
        let png = [0x89, b'P', b'N', b'G', 1, 2];
        let first = write(&dir, "page", &png, &[]).unwrap();
        assert_eq!((first.mime.as_deref(), first.size), (Some("image/png"), 6));
        let age = |hours: u64| {
            let file = std::fs::File::options().write(true).open(&first.path).unwrap();
            file.set_modified(SystemTime::now() - Duration::from_secs(hours * 3600)).unwrap();
        };
        age(23);
        std::thread::sleep(Duration::from_millis(5));
        let second = write(&dir, "page", &png, &[]).unwrap();
        assert!(Path::new(&first.path).exists() && first.path != second.path);
        age(25);
        // A message not sent yet has it.
        tidy(&dir, &[PathBuf::from(&first.path)]);
        assert!(Path::new(&first.path).exists());
        let jpeg = write(&dir, "pasted", &[0xFF, 0xD8, 0xFF, 1], &[]).unwrap();
        assert!(jpeg.name.starts_with("pasted-") && jpeg.name.ends_with(".jpg"));
        assert!(!Path::new(&first.path).exists() && Path::new(&second.path).exists());
        // Not an image, or too heavy: refused, and nothing left behind.
        let mut heavy = png.to_vec();
        heavy.resize(sessions::MAX_IMAGE_BYTES as usize + 1, 0);
        for no in [&b""[..], b"text", &heavy] {
            assert!(write(&dir, "pasted", no, &[]).is_err());
        }
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_file_is_taken_or_refused_with_the_reason() {
        let dir = folder();
        let path = |n: &str| dir.join(n);
        std::fs::write(path("a.txt"), "hello").unwrap();
        std::fs::write(path("b.bin"), [0, 1, 2]).unwrap();
        let out = checked(vec![path("a.txt"), path("b.bin"), dir.clone(), path("none")]);
        assert_eq!(out.files.iter().map(|f| f.name.as_str()).collect::<Vec<_>>(), ["a.txt"]);
        assert_eq!(out.errors.len(), 3, "{:?}", out.errors);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The form in which the Explorer copies files, without touching the clipboard.
    #[cfg(windows)]
    #[test]
    fn copied_files_are_read_with_their_accents() {
        let names = [r"C:\été\a b.txt", r"D:\日本\c.png"];
        // DROPFILES: where the names start, a point, two flags (the second: UTF-16).
        let mut words: Vec<u16> = vec![20, 0, 0, 0, 0, 0, 0, 0, 1, 0];
        for n in names {
            words.extend(n.encode_utf16().chain([0]));
        }
        words.push(0);
        // SAFETY: a complete list, alive during the call.
        let read = unsafe { clipboard::paths(words.as_mut_ptr().cast()) };
        assert_eq!(read, names.map(PathBuf::from));
    }
}
