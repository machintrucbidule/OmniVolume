//! Looking for a newer release on GitHub and installing it.
//!
//! Three small files of the latest release are used: `version.txt`, the
//! executable, and its SHA-256. Everything goes over HTTPS; the checksum
//! guards against a damaged or truncated download, not against a release
//! that would itself have been tampered with.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use omnivolume_core::update::{self, Version};
use omnivolume_win::http;

const HOST: &str = "github.com";
const LATEST: &str = "/machintrucbidule/OmniVolume/releases/latest/download/";
const EXECUTABLE: &str = "OmniVolume.exe";
const AGENT: &str = concat!("OmniVolume/", env!("CARGO_PKG_VERSION"));
/// The executable is about half a megabyte; anything near this is not it.
const EXECUTABLE_MAX_BYTES: usize = 32 * 1024 * 1024;

fn fetch(file: &str, max_bytes: usize) -> Result<Vec<u8>, String> {
    http::get(HOST, &format!("{LATEST}{file}"), AGENT, max_bytes)
        .map_err(|err| format!("{file}: {err}"))
}

/// The latest published version, when it is newer than this program.
pub fn check() -> Result<Option<Version>, String> {
    let body = fetch("version.txt", 64)?;
    let published = String::from_utf8_lossy(&body);
    Ok(update::newer(env!("CARGO_PKG_VERSION"), &published))
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name: OsString = path.as_os_str().to_owned();
    name.push(suffix);
    PathBuf::from(name)
}

/// Downloads the latest executable, checks it against its published
/// SHA-256 and puts it in place of the running one, which is kept beside it
/// as `.old` until the next start. Returns the path to start.
pub fn install() -> Result<PathBuf, String> {
    let executable = fetch(EXECUTABLE, EXECUTABLE_MAX_BYTES)?;
    let checksum = fetch(&format!("{EXECUTABLE}.sha256"), 4096)?;
    if !update::matches_checksum(&executable, &String::from_utf8_lossy(&checksum)) {
        return Err("the downloaded file does not match its published checksum".to_owned());
    }

    let current = std::env::current_exe().map_err(|err| err.to_string())?;
    let fresh = with_suffix(&current, ".new");
    let old = with_suffix(&current, ".old");
    fs::write(&fresh, &executable).map_err(|err| format!("writing the new file: {err}"))?;
    let _ = fs::remove_file(&old);
    // A running executable cannot be overwritten, but it can be renamed.
    if let Err(err) = fs::rename(&current, &old) {
        let _ = fs::remove_file(&fresh);
        return Err(format!("moving the current file aside: {err}"));
    }
    if let Err(err) = fs::rename(&fresh, &current) {
        // Put things back as they were.
        let _ = fs::rename(&old, &current);
        let _ = fs::remove_file(&fresh);
        return Err(format!("putting the new file in place: {err}"));
    }
    Ok(current)
}

/// Removes what an earlier update left beside the executable.
pub fn remove_leftovers() {
    if let Ok(current) = std::env::current_exe() {
        let _ = fs::remove_file(with_suffix(&current, ".old"));
        let _ = fs::remove_file(with_suffix(&current, ".new"));
    }
}
