//! Passive monitoring: logs every input report the device sends and every
//! change of a Windows endpoint volume, on one shared timeline.
//!
//! Strictly read-only: HID interfaces are opened for shared reading, and the
//! audio endpoints are polled (acceptable for a diagnostic tool, not for the
//! final program).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::thread;
use std::time::{Duration, Instant};

use omnivolume_core::hid_path;
use omnivolume_win::audio;
use omnivolume_win::hid::{self, EnumerateError, Reader};

use crate::STEELSERIES_VID;

const AUDIO_POLL: Duration = Duration::from_millis(200);

fn stamp(start: Instant) -> String {
    format!("{:>9.3}s", start.elapsed().as_secs_f64())
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 3);
    for byte in bytes {
        // Writing to a String cannot fail.
        let _ = write!(out, "{byte:02x} ");
    }
    out.truncate(out.trim_end().len());
    out
}

fn listen(start: Instant, label: &str, path: &str, input_report_len: u16) {
    let mut reader = match Reader::open(path, input_report_len) {
        Ok(reader) => reader,
        Err(err) => {
            println!("{}  {label}  OPEN FAILED: {err}", stamp(start));
            return;
        }
    };
    println!(
        "{}  {label}  listening (input reports of {input_report_len} bytes)",
        stamp(start)
    );
    loop {
        match reader.read() {
            Ok(report) => println!("{}  {label}  {}", stamp(start), hex(report)),
            Err(err) => {
                println!("{}  {label}  READ FAILED, stopping: {err}", stamp(start));
                return;
            }
        }
    }
}

/// Volume state compared bit for bit, so that any change at all is logged.
type VolumeState = (u32, u32, bool);

fn poll_audio(start: Instant, seen: &mut HashMap<String, VolumeState>, error_shown: &mut bool) {
    let endpoints = match audio::endpoints() {
        Ok(endpoints) => endpoints,
        Err(err) => {
            if !*error_shown {
                println!("{}  audio  POLL FAILED: {err}", stamp(start));
                *error_shown = true;
            }
            return;
        }
    };
    for endpoint in endpoints {
        let Ok(volume) = endpoint.volume else {
            continue;
        };
        let state = (
            volume.level_scalar.to_bits(),
            volume.level_db.to_bits(),
            volume.muted,
        );
        let previous = seen.insert(endpoint.id, state);
        if previous == Some(state) {
            continue;
        }
        println!(
            "{}  audio  {} [{:?}{}]  scalar {:.4}  {:.2} dB  step {}/{}  muted {}{}",
            stamp(start),
            endpoint.name.as_deref().unwrap_or("<unnamed>"),
            endpoint.flow,
            if endpoint.is_default { ", default" } else { "" },
            volume.level_scalar,
            volume.level_db,
            volume.step,
            volume.step_count,
            volume.muted,
            if previous.is_none() {
                "  (initial)"
            } else {
                ""
            },
        );
    }
}

/// Runs for `seconds`, then returns. Listener threads are left blocked on
/// their read and end with the process.
pub fn run(seconds: u64) -> Result<(), EnumerateError> {
    let start = Instant::now();
    let deadline = start + Duration::from_secs(seconds);

    let mut listeners = 0;
    for interface in hid::enumerate()? {
        let Ok(info) = &interface.info else { continue };
        if info.vendor_id != STEELSERIES_VID {
            continue;
        }
        let Ok(caps) = &info.caps else { continue };
        if caps.input_report_len == 0 {
            continue;
        }
        let ids = hid_path::parse(&interface.path);
        let label = format!(
            "hid mi{}/col{} up{:04X}",
            ids.usb_interface
                .map_or_else(|| "--".to_owned(), |v| format!("{v:02X}")),
            ids.collection
                .map_or_else(|| "--".to_owned(), |v| format!("{v:02X}")),
            caps.usage_page
        );
        let input_report_len = caps.input_report_len;
        let path = interface.path;
        thread::spawn(move || listen(start, &label, &path, input_report_len));
        listeners += 1;
    }
    println!(
        "{}  monitor  {listeners} HID listener(s), audio polled every {} ms, running {seconds} s",
        stamp(start),
        AUDIO_POLL.as_millis()
    );

    let mut seen = HashMap::new();
    let mut error_shown = false;
    while Instant::now() < deadline {
        poll_audio(start, &mut seen, &mut error_shown);
        thread::sleep(AUDIO_POLL);
    }
    println!("{}  monitor  done", stamp(start));
    Ok(())
}
