//! The local date and time, for log lines.
#![allow(unsafe_code)]

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

/// Now, as `YYYY-MM-DD HH:MM:SS` in the computer's time zone.
#[must_use]
pub fn now_text() -> String {
    // SAFETY: SYSTEMTIME is plain data made of integers, for which the
    // all-zero pattern is a valid value.
    let mut now: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: `now` is a valid SYSTEMTIME to write to; the call cannot fail.
    unsafe { GetLocalTime(&raw mut now) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        now.wYear, now.wMonth, now.wDay, now.wHour, now.wMinute, now.wSecond
    )
}
