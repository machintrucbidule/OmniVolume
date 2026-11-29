//! Diagnostic tool. Every command is read-only except `send`, which can only
//! send reports from a fixed, individually approved list (see `send.rs`).
//! Its output contains machine-specific identifiers (device paths, serial
//! numbers): keep it out of version control.
#![forbid(unsafe_code)]

mod badge;
mod monitor;
mod send;

use std::process::ExitCode;

use omnivolume_core::hid_path;
use omnivolume_win::audio::{self, Endpoint};
use omnivolume_win::badge::Font;
use omnivolume_win::hid::{self, Field, FieldKind, Interface};

pub(crate) const STEELSERIES_VID: u16 = 0x1038;
const VID_MARKER: &str = "vid_1038";

const USAGE: &str = "usage: probe hid list [--fields]
       probe audio list
       probe monitor [SECONDS]   (default 60)
       probe send NAME           (approved test reports only)
       probe badge FILE.bmp [FACE:WEIGHT ...]   (preview of the battery number icon)";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        ["hid", "list", rest @ ..] if matches!(rest, [] | ["--fields"]) => match hid::enumerate() {
            Ok(interfaces) => {
                print_hid_list(&interfaces, !rest.is_empty());
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        ["monitor", rest @ ..] => {
            let seconds = match rest {
                [] => Some(60),
                [value] => value.parse::<u64>().ok(),
                _ => None,
            };
            let Some(seconds) = seconds else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            match monitor::run(seconds) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        ["send", name] => match send::run(name) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        ["badge", out, faces @ ..] => {
            let fonts: Option<Vec<Font>> = faces
                .iter()
                .map(|spec| {
                    let (face, weight) = spec.split_once(':')?;
                    Some(Font {
                        face,
                        weight: weight.parse().ok()?,
                    })
                })
                .collect();
            let Some(mut fonts) = fonts else {
                eprintln!("{USAGE}");
                return ExitCode::from(2);
            };
            if fonts.is_empty() {
                fonts.push(omnivolume_win::badge::DIGITS);
            }
            match badge::run(std::path::Path::new(out), &fonts) {
                Ok(()) => ExitCode::SUCCESS,
                Err(err) => {
                    eprintln!("error: {err}");
                    ExitCode::FAILURE
                }
            }
        }
        ["audio", "list"] => match audio::endpoints() {
            Ok(endpoints) => {
                print_audio_list(&endpoints);
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        _ => {
            eprintln!("{USAGE}");
            ExitCode::from(2)
        }
    }
}

/// An interface belongs to the listing when its attributes say so, or when it
/// could not be queried but its path carries the vendor id. Unqueryable
/// interfaces of other vendors are only counted.
fn is_target(interface: &Interface) -> bool {
    match &interface.info {
        Ok(info) => info.vendor_id == STEELSERIES_VID,
        Err(_) => interface.path.to_ascii_lowercase().contains(VID_MARKER),
    }
}

fn opt_hex(value: Option<u8>) -> String {
    value.map_or_else(|| "-".to_owned(), |v| format!("{v:02X}"))
}

fn opt_str(value: Option<&String>) -> &str {
    value.map_or("<unavailable>", String::as_str)
}

fn print_audio_list(endpoints: &[Endpoint]) {
    println!("Active audio endpoints: {}", endpoints.len());
    for (index, endpoint) in endpoints.iter().enumerate() {
        println!();
        println!(
            "[{index}] {:?}{}  {}",
            endpoint.flow,
            if endpoint.is_default {
                " (default)"
            } else {
                ""
            },
            opt_str(endpoint.name.as_ref())
        );
        println!("    adapter: {}", opt_str(endpoint.adapter.as_ref()));
        println!("    id:      {}", endpoint.id);
        match &endpoint.volume {
            Ok(v) => {
                println!(
                    "    range {} dB .. {} dB   increment {} dB   steps {}",
                    v.min_db, v.max_db, v.increment_db, v.step_count
                );
                println!(
                    "    current: {} dB   scalar {}   step {}   muted {}",
                    v.level_db, v.level_scalar, v.step, v.muted
                );
                println!(
                    "    hardware support mask {:#04X} (1 volume, 2 mute, 4 meter)",
                    v.hardware_support
                );
            }
            Err(err) => println!("    VOLUME FAILED: {err}"),
        }
    }
}

fn print_field(field: &Field) {
    let usages = if field.usage_min == field.usage_max {
        format!("{:04X}", field.usage_min)
    } else {
        format!("{:04X}..{:04X}", field.usage_min, field.usage_max)
    };
    let shape = match field.kind {
        FieldKind::Button => format!("button x{}", field.report_count),
        FieldKind::Value {
            bit_size,
            logical_min,
            logical_max,
            has_null,
        } => format!(
            "value {} x {} bits  logical {}..{}{}",
            field.report_count,
            bit_size,
            logical_min,
            logical_max,
            if has_null { "  has-null" } else { "" }
        ),
    };
    println!(
        "      {:?} report id {:02X}  usage page {:04X} usage {}  {}  {}  flags {:04X}",
        field.report,
        field.report_id,
        field.usage_page,
        usages,
        shape,
        if field.is_absolute {
            "absolute"
        } else {
            "relative"
        },
        field.bit_field
    );
}

fn print_hid_list(interfaces: &[Interface], with_fields: bool) {
    let targets: Vec<&Interface> = interfaces.iter().filter(|i| is_target(i)).collect();
    let unqueryable_others = interfaces
        .iter()
        .filter(|i| i.info.is_err() && !is_target(i))
        .count();

    println!("HID interfaces present: {}", interfaces.len());
    println!("Matching VID {STEELSERIES_VID:04X}: {}", targets.len());
    println!("Other interfaces that could not be queried: {unqueryable_others}");

    for (index, interface) in targets.iter().enumerate() {
        let ids = hid_path::parse(&interface.path);
        println!();
        println!("[{index}] {}", interface.path);
        println!(
            "    usb interface (mi): {}   collection (col): {}",
            opt_hex(ids.usb_interface),
            opt_hex(ids.collection)
        );
        let info = match &interface.info {
            Ok(info) => info,
            Err(err) => {
                println!("    QUERY FAILED: {err}");
                continue;
            }
        };
        println!(
            "    vid:pid {:04X}:{:04X}   version {:04X}",
            info.vendor_id, info.product_id, info.version
        );
        println!("    manufacturer: {}", opt_str(info.manufacturer.as_ref()));
        println!("    product:      {}", opt_str(info.product.as_ref()));
        println!("    serial:       {}", opt_str(info.serial.as_ref()));
        match &info.caps {
            Ok(caps) => {
                println!(
                    "    usage page {:04X}   usage {:04X}",
                    caps.usage_page, caps.usage
                );
                println!(
                    "    report bytes (incl. report id): input {}  output {}  feature {}",
                    caps.input_report_len, caps.output_report_len, caps.feature_report_len
                );
                println!(
                    "    caps: link nodes {}  input btn/val {}/{}  output btn/val {}/{}  feature btn/val {}/{}",
                    caps.link_collection_nodes,
                    caps.input_button_caps,
                    caps.input_value_caps,
                    caps.output_button_caps,
                    caps.output_value_caps,
                    caps.feature_button_caps,
                    caps.feature_value_caps
                );
                if with_fields {
                    println!("    fields (as parsed by Windows, not the raw descriptor):");
                    caps.fields.iter().for_each(print_field);
                }
            }
            Err(err) => println!("    CAPS FAILED: {err}"),
        }
    }
}
