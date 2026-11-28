//! Checks against the real device and the real audio stack. Read-only.
//! Ignored by default: run them by hand with the headset plugged in,
//! `cargo test -p omnivolume-win --test hardware -- --ignored`.

use omnivolume_win::audio_watch::Watcher;
use omnivolume_win::hid;

const VENDOR_ID: u16 = 0x1038;

#[test]
#[ignore = "needs the headset plugged in"]
fn device_exposes_the_command_and_event_collections() {
    let pages: Vec<(u16, u16, u16)> = hid::enumerate()
        .expect("HID enumeration")
        .into_iter()
        .filter_map(|interface| interface.info.ok())
        .filter(|info| info.vendor_id == VENDOR_ID)
        .filter_map(|info| info.caps.ok())
        .map(|caps| {
            (
                caps.usage_page,
                caps.input_report_len,
                caps.output_report_len,
            )
        })
        .collect();
    assert!(
        pages.contains(&(0xFFC0, 64, 64)),
        "command collection missing: {pages:04x?}"
    );
    assert!(
        pages.contains(&(0xFF00, 64, 64)),
        "event collection missing: {pages:04x?}"
    );
}

#[test]
#[ignore = "needs a default audio output"]
fn default_output_slider_is_readable_and_within_range() {
    let watcher = Watcher::default_render(|_| {}).expect("default render endpoint");
    let scalar = watcher.scalar().expect("slider position");
    assert!((0.0..=1.0).contains(&scalar), "slider at {scalar}");
}
