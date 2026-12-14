//! One running copy at a time: a second launch focuses the existing window and exits.

use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    FindWindowW, IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

/// Held for the whole process lifetime; Windows releases the mutex on exit.
pub struct InstanceGuard(#[allow(dead_code)] HANDLE);

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// `Some(guard)` if this is the first instance; `None` after focusing the running one.
pub fn acquire(window_title: &str) -> Option<InstanceGuard> {
    let name = wide("Local\\FortniteFriendCleaner.SingleInstance");
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        if !handle.is_null() && GetLastError() != ERROR_ALREADY_EXISTS {
            return Some(InstanceGuard(handle));
        }
        let title = wide(window_title);
        let hwnd = FindWindowW(std::ptr::null(), title.as_ptr());
        if !hwnd.is_null() {
            if IsIconic(hwnd) != 0 {
                ShowWindow(hwnd, SW_RESTORE);
            }
            SetForegroundWindow(hwnd);
        }
        None
    }
}
