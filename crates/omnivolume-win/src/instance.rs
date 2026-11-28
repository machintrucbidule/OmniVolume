//! Keeps a second copy of the program from running in the same session.
#![allow(unsafe_code)]

use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::CreateMutexW;

/// Proof that this process is the only one holding the name. The claim ends
/// when it is dropped, or when the process ends.
pub struct SingleInstance(HANDLE);

impl SingleInstance {
    /// Claims `name` for this logon session. Returns `None` when another
    /// process already holds it, or when the claim could not be made.
    #[must_use]
    pub fn claim(name: &str) -> Option<Self> {
        let wide: Vec<u16> = format!("Local\\{name}")
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SAFETY: default security, not owned at creation, and a
        // null-terminated name that outlives the call.
        let handle = unsafe { CreateMutexW(ptr::null(), 0, wide.as_ptr()) };
        if handle.is_null() {
            return None;
        }
        // SAFETY: reads the calling thread's last-error value, set by the
        // call just above even when it succeeds.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let claim = Self(handle);
        // Dropping the claim closes the handle on the existing object.
        (!existed).then_some(claim)
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        // SAFETY: the handle came from CreateMutexW and is closed only here.
        unsafe { CloseHandle(self.0) };
    }
}
