//! Synthetic presses of the volume keys.
//!
//! Windows shows its on-screen volume indicator only for these keys, not
//! when a program sets the volume. Pressing one is the way to make the
//! indicator appear for a change the program originates.
#![allow(unsafe_code)]

use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_VOLUME_DOWN,
    VK_VOLUME_UP,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeKey {
    Up,
    Down,
}

#[derive(Debug, thiserror::Error)]
#[error("only {delivered} of 2 key events could be injected")]
pub struct KeyError {
    pub delivered: u32,
}

/// Presses and releases one volume key, as if typed on the keyboard.
///
/// # Errors
/// Fails when Windows refuses the injection, for instance while a window
/// running with higher privileges has the focus.
pub fn press(key: VolumeKey) -> Result<(), KeyError> {
    let virtual_key = match key {
        VolumeKey::Up => VK_VOLUME_UP,
        VolumeKey::Down => VK_VOLUME_DOWN,
    };
    let event = |flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: virtual_key,
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [event(0), event(KEYEVENTF_KEYUP)];
    let size = i32::try_from(size_of::<INPUT>()).unwrap_or(i32::MAX);
    // SAFETY: `inputs` holds exactly two initialised INPUT structures, the
    // count passed is 2 and `size` is the size of one of them.
    let delivered = unsafe { SendInput(2, inputs.as_ptr(), size) };
    if delivered == 2 {
        Ok(())
    } else {
        Err(KeyError { delivered })
    }
}
