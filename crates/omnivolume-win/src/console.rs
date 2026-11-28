//! Console access for a program built without a console window.
#![allow(unsafe_code)]

use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};

/// Connects the program's output to the terminal it was started from, if
/// any. Returns whether a terminal was found.
pub fn attach_parent() -> bool {
    // SAFETY: no preconditions; fails cleanly when the parent process has
    // no console or when this process already has one.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) != 0 }
}
