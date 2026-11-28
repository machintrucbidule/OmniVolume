//! Giving memory back to Windows while the program has nothing to do.
#![allow(unsafe_code)]

use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};

/// Lets Windows take back every page of the process that is not in use
/// right now. Pages needed later come back on their own, at the cost of a
/// few page faults; nothing is lost. Meant to be called once the program
/// has gone quiet, not while it is working.
///
/// Returns whether Windows accepted the request.
pub fn release_idle_pages() -> bool {
    // SAFETY: the pseudo-handle of the current process is always valid, and
    // passing the maximum value for both sizes is the documented way to ask
    // for the working set to be emptied.
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) != 0 }
}
