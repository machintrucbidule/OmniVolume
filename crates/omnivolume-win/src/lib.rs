//! Windows bindings. This is the only crate allowed to contain `unsafe`, and
//! only inside the modules that explicitly opt in.
#![deny(unsafe_code)]

pub mod audio;
pub mod audio_watch;
pub mod badge;
pub mod console;
pub mod hid;
pub mod hid_out;
pub mod hid_watch;
pub mod http;
pub mod instance;
pub mod keys;
pub mod localtime;
pub mod memory;
pub mod output_watch;
pub mod startup;
pub mod tray;
