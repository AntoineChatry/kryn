//! The Recycle Bin of Windows, for what the user deletes in the Files screen.

use std::io;
use std::path::{Path, PathBuf};

#[derive(Debug, PartialEq)]
pub enum Recycled {
    /// Where it is now.
    Moved(PathBuf),
    /// Too large for the Recycle Bin: Windows asked, and the user agreed to lose it.
    Deleted,
    /// Windows asked, and the user said no.
    Kept,
    /// There is no Recycle Bin for this place, a network drive for example: nothing was done.
    NoBin,
}

/// Moves a file or a folder to the Recycle Bin. `path`: in the usual form, not that of a link.
/// `owner`: window over which Windows may ask a question, 0 for none.
#[cfg(windows)]
pub fn recycle(path: &Path, owner: isize) -> io::Result<Recycled> {
    let path = path.to_owned();
    // The Shell wants a thread of its own (single-threaded apartment).
    std::thread::spawn(move || imp::recycle(&path, owner)).join().map_err(|_| io::Error::other("the task failed"))?
}

#[cfg(not(windows))]
pub fn recycle(_: &Path, _: isize) -> io::Result<Recycled> {
    Ok(Recycled::NoBin)
}

#[cfg(windows)]
mod imp {
    use std::os::windows::ffi::OsStrExt;
    use std::sync::{Arc, Mutex};

    use windows::core::{Ref, Result, HRESULT, PCWSTR};
    use windows::Win32::Foundation::{E_ABORT, HWND};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::*;

    use super::*;

    /// `COPYENGINE_E_USER_CANCELLED`
    const SAID_NO: HRESULT = HRESULT(0x80270000_u32 as i32);

    pub fn recycle(path: &Path, owner: isize) -> io::Result<Recycled> {
        // SAFETY: balanced below, on the same thread, once every object is dropped.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.ok()?;
        let done = run(path, owner);
        // SAFETY: as above.
        unsafe { CoUninitialize() };
        done
    }

    fn run(path: &Path, owner: isize) -> io::Result<Recycled> {
        let outcome = Arc::new(Mutex::new(None));
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        // SAFETY: the string ends with a zero and lives during the call; the interfaces are
        // used on the thread that created them.
        let performed = unsafe {
            let operation: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
            // Without the warning, what is too large for the Recycle Bin is deleted for good, silently.
            operation.SetOperationFlags(FOF_NO_UI | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE)?;
            if owner != 0 {
                operation.SetOwnerWindow(HWND(owner as *mut _))?;
            }
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide.as_ptr()), None)?;
            let watch: IFileOperationProgressSink = Watch(outcome.clone()).into();
            operation.DeleteItem(&item, &watch)?;
            operation.PerformOperations()
        };
        if let Some(outcome) = outcome.lock().unwrap_or_else(|e| e.into_inner()).take() {
            return outcome.map_err(Into::into);
        }
        performed?;
        Err(io::Error::other("Windows did not say what it did"))
    }

    #[windows::core::implement(IFileOperationProgressSink)]
    struct Watch(Arc<Mutex<Option<Result<Recycled>>>>);

    impl Watch_Impl {
        fn set(&self, outcome: Result<Recycled>) {
            *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(outcome);
        }
    }

    fn path_of(item: &IShellItem) -> Result<PathBuf> {
        // SAFETY: the text is freed once copied.
        unsafe {
            let text = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = text.to_string();
            CoTaskMemFree(Some(text.0.cast()));
            Ok(path?.into())
        }
    }

    #[allow(non_snake_case)]
    impl IFileOperationProgressSink_Impl for Watch_Impl {
        fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
            if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 == 0 {
                self.set(Ok(Recycled::NoBin));
                return Err(E_ABORT.into());
            }
            Ok(())
        }
        fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, done: HRESULT, moved: Ref<IShellItem>) -> Result<()> {
            // The refusal above also ends here.
            if self.0.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
                self.set(match moved.as_ref() {
                    _ if done == SAID_NO => Ok(Recycled::Kept),
                    Some(item) if done.is_ok() => path_of(item).map(Recycled::Moved),
                    _ => done.ok().map(|()| Recycled::Deleted),
                });
            }
            Ok(())
        }
        fn StartOperations(&self) -> Result<()> { Ok(()) }
        fn FinishOperations(&self, _: HRESULT) -> Result<()> { Ok(()) }
        fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
        fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
        fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
        fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
        fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
        fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
        fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
        fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
        fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
        fn ResetTimer(&self) -> Result<()> { Ok(()) }
        fn PauseTimer(&self) -> Result<()> { Ok(()) }
        fn ResumeTimer(&self) -> Result<()> { Ok(()) }
    }
}

/// Takes what a test deleted out of the Recycle Bin of the user.
#[cfg(all(test, windows))]
pub(crate) fn empty(moved: &Path) {
    let name = moved.file_name().unwrap().to_str().unwrap();
    assert!(name.starts_with("$R") && moved.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$RECYCLE.BIN")), "{moved:?}");
    if moved.is_dir() { std::fs::remove_dir_all(moved) } else { std::fs::remove_file(moved) }.unwrap();
    // What Windows wrote about it.
    std::fs::remove_file(moved.with_file_name(name.replacen("$R", "$I", 1))).unwrap();
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn a_file_and_a_folder_go_to_the_recycle_bin() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, folder) = (tmp.path().join("été.txt"), tmp.path().join("folder"));
        std::fs::write(&file, "text").unwrap();
        std::fs::create_dir_all(folder.join("sub")).unwrap();
        std::fs::write(folder.join("sub/a.txt"), "inside").unwrap();
        for (path, kept, text) in [(&file, "", "text"), (&folder, "sub/a.txt", "inside")] {
            let Recycled::Moved(moved) = recycle(path, 0).unwrap() else { panic!("refused: {path:?}") };
            assert!(!path.exists());
            let at = if kept.is_empty() { moved.clone() } else { moved.join(kept) };
            assert_eq!(std::fs::read_to_string(at).unwrap(), text);
            empty(&moved);
        }
        assert!(recycle(&file, 0).is_err(), "no longer there");
    }

    #[test]
    fn what_is_in_use_stays() {
        use std::os::windows::fs::OpenOptionsExt;
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("used.txt");
        std::fs::write(&file, "text").unwrap();
        // Shared with nobody.
        let _held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        let r = recycle(&file, 0);
        assert!(r.is_err(), "{r:?}");
        assert!(file.exists());
    }

    /// Closes the question of Windows, and returns its title.
    fn refuse_when_asked() -> Option<String> {
        use windows::core::BOOL;
        use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::*;
        unsafe extern "system" fn seen(w: HWND, found: LPARAM) -> BOOL {
            let mut owner = 0;
            unsafe { GetWindowThreadProcessId(w, Some(&mut owner)) };
            if owner == std::process::id() && unsafe { IsWindowVisible(w) }.as_bool() {
                unsafe { *(found.0 as *mut HWND) = w };
                return false.into();
            }
            true.into()
        }
        for _ in 0..100 {
            let mut w = HWND::default();
            let _ = unsafe { EnumWindows(Some(seen), LPARAM(&mut w as *mut HWND as isize)) };
            if !w.is_invalid() {
                let mut title = [0; 200];
                let n = unsafe { GetWindowTextW(w, &mut title) } as usize;
                unsafe { PostMessageW(Some(w), WM_CLOSE, WPARAM(0), LPARAM(0)) }.unwrap();
                return Some(String::from_utf16_lossy(&title[..n]));
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        None
    }

    /// A sparse file: it takes no room, but Windows sees its size.
    #[test]
    #[ignore = "shows a window of Windows, and closes it"]
    fn what_is_too_large_for_the_recycle_bin_is_not_deleted() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("large.bin");
        std::fs::write(&file, "").unwrap();
        let sparse = std::process::Command::new("fsutil").args(["sparse", "setflag"]).arg(&file).output().unwrap();
        assert!(sparse.status.success(), "{sparse:?}");
        let size = 8 << 40;
        std::fs::OpenOptions::new().write(true).open(&file).unwrap().set_len(size).unwrap();
        let asked = std::thread::spawn(refuse_when_asked);
        assert_eq!(recycle(&file, 0).unwrap(), Recycled::Kept);
        assert!(asked.join().unwrap().is_some());
        assert_eq!(std::fs::metadata(&file).unwrap().len(), size);
    }
}
