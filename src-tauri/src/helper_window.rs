//! `tao` keeps an invisible window of its own for its events. When the window of Kryn is
//! minimized, it is the one Windows gives as the main window: `taskkill` and other programs ask
//! it to close. It would be destroyed, and Kryn would go on without a window, impossible to
//! close. The request goes to the window of Kryn instead.

use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, GetClassNameW, PostMessageW, WM_CLOSE};

const CLASS: &str = "Tao Thread Event Target";

/// On the main thread, once: at startup.
pub fn protect(main: HWND) {
    // SAFETY: the callback is only used during the call.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(found), main as LPARAM) };
}

unsafe extern "system" fn found(window: HWND, main: LPARAM) -> BOOL {
    let mut name = [0u16; 64];
    // SAFETY: Windows gives a window of this thread, and writes at most the length of `name`.
    unsafe {
        let n = GetClassNameW(window, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        if String::from_utf16_lossy(&name[..n]) == CLASS {
            SetWindowSubclass(window, Some(handle), 1, main as usize);
        }
    }
    1
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM, _: usize, main: usize) -> LRESULT {
    // SAFETY: the arguments are those given by Windows. `main` may be gone: posting then fails.
    unsafe {
        if message == WM_CLOSE {
            PostMessageW(main as HWND, WM_CLOSE, 0, 0);
            return 0;
        }
        DefSubclassProc(window, message, w, l)
    }
}
