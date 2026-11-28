//! A minimal HTTPS download, through the HTTP client that ships with
//! Windows. Used only to look for and fetch updates.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::Networking::WinHttp::{
    INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
};

#[derive(Debug, thiserror::Error)]
pub enum HttpError {
    #[error("{call} failed with Windows error {code}")]
    Windows { call: &'static str, code: u32 },
    #[error("the server answered with status {0}")]
    Status(u32),
    #[error("the answer is larger than {0} bytes")]
    TooLarge(usize),
}

fn last_error(call: &'static str) -> HttpError {
    // SAFETY: reads the calling thread's last-error value; no preconditions.
    let code = unsafe { GetLastError() };
    HttpError::Windows { call, code }
}

/// Null-terminated UTF-16 copy of `text`.
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Handle {
    fn new(raw: *mut c_void, call: &'static str) -> Result<Self, HttpError> {
        if raw.is_null() {
            Err(last_error(call))
        } else {
            Ok(Self(raw))
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle came from a WinHTTP call that succeeded and is
        // closed only here.
        unsafe { WinHttpCloseHandle(self.0) };
    }
}

/// Fetches `https://<host><path>`, following redirections, and returns the
/// body when the final status is 200. The body may not exceed `max_bytes`.
///
/// # Errors
/// Fails on any network or TLS error, on a status other than 200, and on a
/// body larger than `max_bytes`.
pub fn get(
    host: &str,
    path: &str,
    user_agent: &str,
    max_bytes: usize,
) -> Result<Vec<u8>, HttpError> {
    let agent = wide(user_agent);
    let host = wide(host);
    let path = wide(path);
    let verb = wide("GET");

    // SAFETY: the agent string is null-terminated and outlives the call; no
    // proxy name or bypass list is given, as the access type requires.
    let session = Handle::new(
        unsafe {
            WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                ptr::null(),
                ptr::null(),
                0,
            )
        },
        "WinHttpOpen",
    )?;
    // Resolve, connect, send, receive: in milliseconds. Without this a dead
    // connection could keep the thread waiting for minutes.
    // SAFETY: `session` is a live session handle.
    if unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 15_000, 30_000) } == 0 {
        return Err(last_error("WinHttpSetTimeouts"));
    }
    // SAFETY: `session` is live; the host name is null-terminated and
    // outlives the call.
    let connection = Handle::new(
        unsafe { WinHttpConnect(session.0, host.as_ptr(), INTERNET_DEFAULT_HTTPS_PORT, 0) },
        "WinHttpConnect",
    )?;
    // SAFETY: `connection` is live; verb and path are null-terminated and
    // outlive the call; default version, no referrer, default accept types.
    // WINHTTP_FLAG_SECURE makes it HTTPS with certificate validation.
    let request = Handle::new(
        unsafe {
            WinHttpOpenRequest(
                connection.0,
                verb.as_ptr(),
                path.as_ptr(),
                ptr::null(),
                ptr::null(),
                ptr::null(),
                WINHTTP_FLAG_SECURE,
            )
        },
        "WinHttpOpenRequest",
    )?;
    // SAFETY: `request` is live; no extra headers and no body.
    if unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) } == 0 {
        return Err(last_error("WinHttpSendRequest"));
    }
    // SAFETY: `request` is live and was sent; the reserved argument is null.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        return Err(last_error("WinHttpReceiveResponse"));
    }

    let mut status: u32 = 0;
    let mut status_len = u32::try_from(size_of::<u32>()).unwrap_or(4);
    // SAFETY: with WINHTTP_QUERY_FLAG_NUMBER the buffer receives a u32;
    // `status` is one and `status_len` holds its size. No header name and
    // no index are needed for the status code.
    let queried = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&raw mut status).cast(),
            &raw mut status_len,
            ptr::null_mut(),
        )
    };
    if queried == 0 {
        return Err(last_error("WinHttpQueryHeaders"));
    }
    if status != 200 {
        return Err(HttpError::Status(status));
    }

    let mut body = Vec::new();
    loop {
        let mut available: u32 = 0;
        // SAFETY: `request` is live; `available` is a valid u32 to write to.
        if unsafe { WinHttpQueryDataAvailable(request.0, &raw mut available) } == 0 {
            return Err(last_error("WinHttpQueryDataAvailable"));
        }
        if available == 0 {
            return Ok(body);
        }
        let chunk = usize::try_from(available).unwrap_or(usize::MAX);
        if body.len().saturating_add(chunk) > max_bytes {
            return Err(HttpError::TooLarge(max_bytes));
        }
        let start = body.len();
        body.resize(start + chunk, 0);
        let mut read: u32 = 0;
        // SAFETY: the buffer passed starts at `start` and is `available`
        // bytes long, all inside `body` after the resize just above;
        // `read` is a valid u32 to write to.
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                body[start..].as_mut_ptr().cast(),
                available,
                &raw mut read,
            )
        };
        if ok == 0 {
            return Err(last_error("WinHttpReadData"));
        }
        body.truncate(start + usize::try_from(read).unwrap_or(0).min(chunk));
    }
}
