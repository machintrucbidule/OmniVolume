//! The only code able to send something to a HID device.
//!
//! Sending is never automatic: callers are expected to pass a report whose
//! exact bytes, or whose family of bytes, were approved beforehand.
#![allow(unsafe_code)]

use windows_sys::Win32::Devices::HumanInterfaceDevice::HidD_SetOutputReport;
use windows_sys::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};

use crate::hid::{Handle, QueryError, last_error, open};

/// A command collection kept open for writing.
pub struct Writer {
    handle: Handle,
}

impl Writer {
    /// # Errors
    /// Fails when the interface cannot be opened for writing.
    pub fn open(path: &str) -> Result<Self, QueryError> {
        Ok(Self {
            handle: open(path, GENERIC_READ | GENERIC_WRITE)?,
        })
    }

    /// Sends one output report as a HID `SET_REPORT` control transfer, the
    /// same transport the vendor software uses. `report` starts with the
    /// report id and must be exactly the collection's output report length.
    ///
    /// # Errors
    /// Fails when the device rejects the transfer or is gone.
    pub fn send(&self, report: &[u8]) -> Result<(), QueryError> {
        let Ok(len) = u32::try_from(report.len()) else {
            return Err(QueryError {
                call: "Writer::send (report too long)",
                code: 0,
            });
        };
        // SAFETY: the handle is open; `report` is readable for `len` bytes
        // and the call does not keep the pointer after returning.
        if unsafe { HidD_SetOutputReport(self.handle.0, report.as_ptr().cast(), len) } {
            Ok(())
        } else {
            Err(last_error("HidD_SetOutputReport"))
        }
    }
}

/// Opens, sends one report, closes.
///
/// # Errors
/// See [`Writer::open`] and [`Writer::send`].
pub fn send_output_report(path: &str, report: &[u8]) -> Result<(), QueryError> {
    Writer::open(path)?.send(report)
}
