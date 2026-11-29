//! Read-only access to HID device interfaces.
//!
//! No handle in this module is ever opened with write access, so nothing
//! here can send an output or feature report:
//! - inventory handles use an access mask of zero (metadata only);
//! - [`Reader`] handles use `GENERIC_READ` only (incoming input reports).
#![allow(unsafe_code)]

use std::ptr;

use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_ListW, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HIDD_ATTRIBUTES, HIDP_BUTTON_CAPS, HIDP_CAPS, HIDP_REPORT_TYPE, HIDP_STATUS_SUCCESS,
    HIDP_VALUE_CAPS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetHidGuid,
    HidD_GetManufacturerString, HidD_GetPreparsedData, HidD_GetProductString,
    HidD_GetSerialNumberString, HidP_Feature, HidP_GetButtonCaps, HidP_GetCaps, HidP_GetValueCaps,
    HidP_Input, HidP_Output, PHIDP_PREPARSED_DATA,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GENERIC_READ, GetLastError, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
};
use windows_sys::core::GUID;

/// Access mask used for every handle of this module: no read, no write.
const NO_ACCESS: u32 = 0;

/// USB string descriptors hold at most 126 UTF-16 units; one more for the NUL.
const STRING_UNITS: usize = 127;
const STRING_BYTES: u32 = 254;

/// The interface list can grow between the size query and the fetch.
const LIST_ATTEMPTS: usize = 4;

/// The enumeration itself failed: nothing can be listed.
#[derive(Debug, thiserror::Error)]
pub enum EnumerateError {
    #[error("{call} failed with CONFIGRET {code}")]
    ConfigManager { call: &'static str, code: u32 },
    #[error("the HID interface list kept changing during enumeration")]
    ListUnstable,
}

/// One interface could not be queried.
#[derive(Debug, Clone, thiserror::Error)]
#[error("{call} failed with Win32 error {code}")]
pub struct QueryError {
    pub call: &'static str,
    pub code: u32,
}

/// Top-level collection capabilities, as reported by `HidP_GetCaps`.
/// Report lengths are in bytes and include the report ID byte.
#[derive(Debug, Clone)]
pub struct Caps {
    pub usage_page: u16,
    pub usage: u16,
    pub input_report_len: u16,
    pub output_report_len: u16,
    pub feature_report_len: u16,
    pub link_collection_nodes: u16,
    pub input_button_caps: u16,
    pub input_value_caps: u16,
    pub output_button_caps: u16,
    pub output_value_caps: u16,
    pub feature_button_caps: u16,
    pub feature_value_caps: u16,
    /// Every field of every report, as parsed by Windows from the report
    /// descriptor. This is the parsed view, not the raw descriptor bytes.
    pub fields: Vec<Field>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReportKind {
    Input,
    Output,
    Feature,
}

#[derive(Debug, Clone, Copy)]
pub enum FieldKind {
    /// One-bit controls.
    Button,
    Value {
        bit_size: u16,
        logical_min: i32,
        logical_max: i32,
        has_null: bool,
    },
}

/// One button or value capability of a report.
#[derive(Debug, Clone, Copy)]
pub struct Field {
    pub report: ReportKind,
    pub report_id: u8,
    pub usage_page: u16,
    pub usage_min: u16,
    pub usage_max: u16,
    /// Number of items in the field.
    pub report_count: u16,
    pub is_absolute: bool,
    /// Raw main-item flags from the descriptor (data/constant, array/variable...).
    pub bit_field: u16,
    pub kind: FieldKind,
}

#[derive(Debug, Clone)]
pub struct Info {
    pub vendor_id: u16,
    pub product_id: u16,
    pub version: u16,
    pub manufacturer: Option<String>,
    pub product: Option<String>,
    pub serial: Option<String>,
    pub caps: Result<Caps, QueryError>,
}

#[derive(Debug, Clone)]
pub struct Interface {
    /// Device interface path. Contains machine-specific identifiers.
    pub path: String,
    pub info: Result<Info, QueryError>,
}

/// Lists every present HID device interface with its metadata.
///
/// # Errors
/// Fails only when the interface list itself cannot be obtained. A failure on
/// one interface is reported in that interface's `info`.
pub fn enumerate() -> Result<Vec<Interface>, EnumerateError> {
    Ok(interface_paths()?
        .into_iter()
        .map(|path| {
            let info = query(&path);
            Interface { path, info }
        })
        .collect())
}

fn interface_paths() -> Result<Vec<String>, EnumerateError> {
    let mut guid = GUID {
        data1: 0,
        data2: 0,
        data3: 0,
        data4: [0; 8],
    };
    // SAFETY: `guid` is a valid, writable GUID; the call only writes to it.
    unsafe { HidD_GetHidGuid(&raw mut guid) };

    for _ in 0..LIST_ATTEMPTS {
        let mut len: u32 = 0;
        // SAFETY: `len` and `guid` are valid for the duration of the call; a
        // null device id means "all devices".
        let cr = unsafe {
            CM_Get_Device_Interface_List_SizeW(
                &raw mut len,
                &raw const guid,
                ptr::null(),
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        if cr != CR_SUCCESS {
            return Err(EnumerateError::ConfigManager {
                call: "CM_Get_Device_Interface_List_SizeW",
                code: cr,
            });
        }

        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` is writable for exactly `len` UTF-16 units, which is
        // the length passed; `guid` is valid for the duration of the call.
        let cr = unsafe {
            CM_Get_Device_Interface_ListW(
                &raw const guid,
                ptr::null(),
                buf.as_mut_ptr(),
                len,
                CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
            )
        };
        match cr {
            CR_SUCCESS => {
                return Ok(buf
                    .split(|&unit| unit == 0)
                    .filter(|s| !s.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect());
            }
            CR_BUFFER_SMALL => {}
            code => {
                return Err(EnumerateError::ConfigManager {
                    call: "CM_Get_Device_Interface_ListW",
                    code,
                });
            }
        }
    }
    Err(EnumerateError::ListUnstable)
}

/// Owned device handle, closed on drop.
pub(crate) struct Handle(pub(crate) HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a successful `CreateFileW`, is owned
        // by this value and is closed exactly once.
        unsafe { CloseHandle(self.0) };
    }
}

/// Owned preparsed data, freed on drop.
struct Preparsed(PHIDP_PREPARSED_DATA);

impl Drop for Preparsed {
    fn drop(&mut self) {
        // SAFETY: the pointer came from a successful `HidD_GetPreparsedData`,
        // is owned by this value and is freed exactly once.
        unsafe { HidD_FreePreparsedData(self.0) };
    }
}

pub(crate) fn last_error(call: &'static str) -> QueryError {
    // SAFETY: no preconditions; reads the calling thread's last error code.
    let code = unsafe { GetLastError() };
    QueryError { call, code }
}

/// Blocking reader of input reports. Other processes keep full shared access
/// to the interface, and each open handle gets its own copy of every report.
pub struct Reader {
    handle: Handle,
    buf: Vec<u8>,
}

// SAFETY: a `Reader` owns its file handle and its buffer. A kernel handle is
// not tied to the thread that opened it, and moving the `Reader` leaves no
// other user of either behind.
unsafe impl Send for Reader {}

impl Reader {
    /// Opens `path` for reading only. `input_report_len` is the collection's
    /// input report length in bytes, report id included.
    ///
    /// # Errors
    /// Fails when the interface cannot be opened for shared reading, for
    /// instance when another process holds it exclusively.
    pub fn open(path: &str, input_report_len: u16) -> Result<Self, QueryError> {
        Ok(Self {
            handle: open(path, GENERIC_READ)?,
            buf: vec![0; usize::from(input_report_len)],
        })
    }

    /// Blocks until the device sends an input report and returns its bytes,
    /// report id first.
    ///
    /// # Errors
    /// Fails when the read fails, for instance when the device is unplugged.
    pub fn read(&mut self) -> Result<&[u8], QueryError> {
        let mut read: u32 = 0;
        // `buf` was sized from a u16, so its length always fits in a u32.
        let len = u32::try_from(self.buf.len()).unwrap_or(u32::MAX);
        // SAFETY: the handle is open for reading; `buf` is writable for
        // `len` bytes; `read` is a valid place for the byte count; the
        // handle is synchronous, so no OVERLAPPED is needed.
        let ok = unsafe {
            ReadFile(
                self.handle.0,
                self.buf.as_mut_ptr(),
                len,
                &raw mut read,
                ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(last_error("ReadFile"));
        }
        let read = usize::try_from(read).unwrap_or(usize::MAX);
        Ok(self.buf.get(..read).unwrap_or(&self.buf))
    }
}

fn open_without_access(path: &str) -> Result<Handle, QueryError> {
    open(path, NO_ACCESS)
}

/// Callers inside this module never pass a write right. The only caller that
/// does is `hid_out`, the single place allowed to send anything.
pub(crate) fn open(path: &str, access: u32) -> Result<Handle, QueryError> {
    let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: `wide` is a NUL-terminated UTF-16 string that outlives the
    // call; the security attributes and template handle are optional.
    let handle = unsafe {
        CreateFileW(
            wide.as_ptr(),
            access,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            ptr::null(),
            OPEN_EXISTING,
            0,
            ptr::null_mut(),
        )
    };
    if handle == INVALID_HANDLE_VALUE {
        Err(last_error("CreateFileW"))
    } else {
        Ok(Handle(handle))
    }
}

fn query(path: &str) -> Result<Info, QueryError> {
    let handle = open_without_access(path)?;

    #[expect(clippy::cast_possible_truncation, reason = "size of a 12-byte struct")]
    let mut attrs = HIDD_ATTRIBUTES {
        Size: size_of::<HIDD_ATTRIBUTES>() as u32,
        VendorID: 0,
        ProductID: 0,
        VersionNumber: 0,
    };
    // SAFETY: `handle` is open and `attrs` is a valid, writable struct whose
    // `Size` field is set as the API requires.
    if !unsafe { HidD_GetAttributes(handle.0, &raw mut attrs) } {
        return Err(last_error("HidD_GetAttributes"));
    }

    type StringFn = unsafe extern "system" fn(HANDLE, *mut core::ffi::c_void, u32) -> bool;
    let string = |get: StringFn| -> Option<String> {
        let mut buf = [0u16; STRING_UNITS];
        // SAFETY: `handle` is open; `buf` is writable for `STRING_BYTES`
        // bytes (`STRING_UNITS` UTF-16 units of 2 bytes each).
        if !unsafe { get(handle.0, buf.as_mut_ptr().cast(), STRING_BYTES) } {
            return None;
        }
        let end = buf.iter().position(|&unit| unit == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    };

    Ok(Info {
        vendor_id: attrs.VendorID,
        product_id: attrs.ProductID,
        version: attrs.VersionNumber,
        manufacturer: string(HidD_GetManufacturerString),
        product: string(HidD_GetProductString),
        serial: string(HidD_GetSerialNumberString),
        caps: caps(&handle),
    })
}

fn caps(handle: &Handle) -> Result<Caps, QueryError> {
    let mut raw: PHIDP_PREPARSED_DATA = 0;
    // SAFETY: `handle` is open and `raw` is a valid place for the result.
    if !unsafe { HidD_GetPreparsedData(handle.0, &raw mut raw) } {
        return Err(last_error("HidD_GetPreparsedData"));
    }
    let preparsed = Preparsed(raw);

    let mut caps = HIDP_CAPS::default();
    // SAFETY: `preparsed` holds live preparsed data and `caps` is a valid,
    // writable struct.
    let status = unsafe { HidP_GetCaps(preparsed.0, &raw mut caps) };
    if status != HIDP_STATUS_SUCCESS {
        return Err(QueryError {
            call: "HidP_GetCaps",
            code: status.cast_unsigned(),
        });
    }

    let mut fields = Vec::new();
    for (report, kind, buttons, values) in [
        (
            ReportKind::Input,
            HidP_Input,
            caps.NumberInputButtonCaps,
            caps.NumberInputValueCaps,
        ),
        (
            ReportKind::Output,
            HidP_Output,
            caps.NumberOutputButtonCaps,
            caps.NumberOutputValueCaps,
        ),
        (
            ReportKind::Feature,
            HidP_Feature,
            caps.NumberFeatureButtonCaps,
            caps.NumberFeatureValueCaps,
        ),
    ] {
        button_fields(&preparsed, report, kind, buttons, &mut fields)?;
        value_fields(&preparsed, report, kind, values, &mut fields)?;
    }

    Ok(Caps {
        fields,
        usage_page: caps.UsagePage,
        usage: caps.Usage,
        input_report_len: caps.InputReportByteLength,
        output_report_len: caps.OutputReportByteLength,
        feature_report_len: caps.FeatureReportByteLength,
        link_collection_nodes: caps.NumberLinkCollectionNodes,
        input_button_caps: caps.NumberInputButtonCaps,
        input_value_caps: caps.NumberInputValueCaps,
        output_button_caps: caps.NumberOutputButtonCaps,
        output_value_caps: caps.NumberOutputValueCaps,
        feature_button_caps: caps.NumberFeatureButtonCaps,
        feature_value_caps: caps.NumberFeatureValueCaps,
    })
}

fn status_error(call: &'static str, status: i32) -> QueryError {
    QueryError {
        call,
        code: status.cast_unsigned(),
    }
}

fn button_fields(
    preparsed: &Preparsed,
    report: ReportKind,
    kind: HIDP_REPORT_TYPE,
    count: u16,
    out: &mut Vec<Field>,
) -> Result<(), QueryError> {
    if count == 0 {
        return Ok(());
    }
    let mut buf = vec![HIDP_BUTTON_CAPS::default(); usize::from(count)];
    let mut len = count;
    // SAFETY: `buf` is writable for `len` elements, `len` is a valid place
    // for the returned count, and `preparsed` holds live preparsed data.
    let status = unsafe { HidP_GetButtonCaps(kind, buf.as_mut_ptr(), &raw mut len, preparsed.0) };
    if status != HIDP_STATUS_SUCCESS {
        return Err(status_error("HidP_GetButtonCaps", status));
    }
    for cap in buf.iter().take(usize::from(len)) {
        let (usage_min, usage_max) = if cap.IsRange {
            // SAFETY: `IsRange` says `Range` is the active variant; both
            // variants are plain integers of the same size.
            let range = unsafe { cap.Anonymous.Range };
            (range.UsageMin, range.UsageMax)
        } else {
            // SAFETY: `IsRange` is false, so `NotRange` is the active
            // variant; both variants are plain integers of the same size.
            let usage = unsafe { cap.Anonymous.NotRange.Usage };
            (usage, usage)
        };
        out.push(Field {
            report,
            report_id: cap.ReportID,
            usage_page: cap.UsagePage,
            usage_min,
            usage_max,
            report_count: cap.ReportCount,
            is_absolute: cap.IsAbsolute,
            bit_field: cap.BitField,
            kind: FieldKind::Button,
        });
    }
    Ok(())
}

fn value_fields(
    preparsed: &Preparsed,
    report: ReportKind,
    kind: HIDP_REPORT_TYPE,
    count: u16,
    out: &mut Vec<Field>,
) -> Result<(), QueryError> {
    if count == 0 {
        return Ok(());
    }
    let mut buf = vec![HIDP_VALUE_CAPS::default(); usize::from(count)];
    let mut len = count;
    // SAFETY: `buf` is writable for `len` elements, `len` is a valid place
    // for the returned count, and `preparsed` holds live preparsed data.
    let status = unsafe { HidP_GetValueCaps(kind, buf.as_mut_ptr(), &raw mut len, preparsed.0) };
    if status != HIDP_STATUS_SUCCESS {
        return Err(status_error("HidP_GetValueCaps", status));
    }
    for cap in buf.iter().take(usize::from(len)) {
        let (usage_min, usage_max) = if cap.IsRange {
            // SAFETY: `IsRange` says `Range` is the active variant; both
            // variants are plain integers of the same size.
            let range = unsafe { cap.Anonymous.Range };
            (range.UsageMin, range.UsageMax)
        } else {
            // SAFETY: `IsRange` is false, so `NotRange` is the active
            // variant; both variants are plain integers of the same size.
            let usage = unsafe { cap.Anonymous.NotRange.Usage };
            (usage, usage)
        };
        out.push(Field {
            report,
            report_id: cap.ReportID,
            usage_page: cap.UsagePage,
            usage_min,
            usage_max,
            report_count: cap.ReportCount,
            is_absolute: cap.IsAbsolute,
            bit_field: cap.BitField,
            kind: FieldKind::Value {
                bit_size: cap.BitSize,
                logical_min: cap.LogicalMin,
                logical_max: cap.LogicalMax,
                has_null: cap.HasNull,
            },
        });
    }
    Ok(())
}
