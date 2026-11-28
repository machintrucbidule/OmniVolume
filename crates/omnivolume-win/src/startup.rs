//! Start with Windows, through a shortcut in the user's Startup folder.
//!
//! The shortcut is the setting: present means on. Nothing is written to the
//! registry and no administrator right is needed. COM must be initialised on
//! the calling thread to create the shortcut.
#![allow(unsafe_code)]

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IPersistFile,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Startup, IShellLinkW, KF_FLAG_DEFAULT, SHGetKnownFolderPath, ShellLink,
};
use windows::core::{HSTRING, Interface};

#[derive(Debug, thiserror::Error)]
pub enum StartupError {
    #[error("{call} failed: {source}")]
    Windows {
        call: &'static str,
        #[source]
        source: windows::core::Error,
    },
    #[error("the Startup folder path is not valid text")]
    FolderName,
    #[error("the shortcut could not be removed: {0}")]
    Remove(#[source] std::io::Error),
}

fn ctx<T>(call: &'static str, result: windows::core::Result<T>) -> Result<T, StartupError> {
    result.map_err(|source| StartupError::Windows { call, source })
}

/// Where the shortcut named `name` lives: `<Startup folder>\<name>.lnk`.
///
/// # Errors
/// Fails when Windows cannot tell where the Startup folder is.
pub fn shortcut_path(name: &str) -> Result<PathBuf, StartupError> {
    // SAFETY: a valid folder identifier, default flags, the current user.
    let folder = ctx("SHGetKnownFolderPath", unsafe {
        SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None)
    })?;
    // SAFETY: on success `folder` points to a null-terminated string that
    // stays valid until it is freed just below.
    let text = unsafe { folder.to_string() };
    // SAFETY: the string was allocated by the call above, which documents
    // CoTaskMemFree as the way to release it; it is not used afterwards.
    unsafe { CoTaskMemFree(Some(folder.as_ptr().cast_const().cast())) };
    let text = text.map_err(|_| StartupError::FolderName)?;
    Ok(PathBuf::from(text).join(format!("{name}.lnk")))
}

/// Whether the shortcut named `name` exists.
#[must_use]
pub fn is_enabled(name: &str) -> bool {
    shortcut_path(name).is_ok_and(|path| path.exists())
}

/// Creates or replaces the shortcut named `name`, pointing at `target`.
///
/// # Errors
/// Fails when the shell refuses to create or save the shortcut.
pub fn enable(name: &str, target: &Path) -> Result<(), StartupError> {
    let path = shortcut_path(name)?;
    // SAFETY: COM is initialised on this thread (caller's contract); the
    // class identifier is the shell's shortcut object.
    let link: IShellLinkW = ctx("CoCreateInstance(ShellLink)", unsafe {
        CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)
    })?;
    let target_text = HSTRING::from(target.as_os_str());
    // SAFETY: `link` is a live COM interface and the string outlives the call.
    ctx("IShellLinkW::SetPath", unsafe {
        link.SetPath(&target_text)
    })?;
    if let Some(folder) = target.parent() {
        let folder_text = HSTRING::from(folder.as_os_str());
        // SAFETY: as above.
        ctx("IShellLinkW::SetWorkingDirectory", unsafe {
            link.SetWorkingDirectory(&folder_text)
        })?;
    }
    let file: IPersistFile = ctx("IShellLinkW as IPersistFile", link.cast())?;
    let path_text = HSTRING::from(path.as_os_str());
    // SAFETY: `file` is a live COM interface and the string outlives the call.
    ctx("IPersistFile::Save", unsafe { file.Save(&path_text, true) })
}

/// Removes the shortcut named `name`. Not finding it is a success.
///
/// # Errors
/// Fails when the shortcut exists and cannot be deleted.
pub fn disable(name: &str) -> Result<(), StartupError> {
    match std::fs::remove_file(shortcut_path(name)?) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(StartupError::Remove(err)),
    }
}
