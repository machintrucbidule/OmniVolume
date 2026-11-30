//! Pure, hardware-independent logic.
#![forbid(unsafe_code)]

pub mod battery_alert;
pub mod config;
pub mod controller;
pub mod devices;
pub mod hid_path;
pub mod logfile;
pub mod mapping;
pub mod protocol;
pub mod reconnect;
pub mod sync;
pub mod update;
