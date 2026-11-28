//! Decoding of the input reports the device sends on its vendor collection
//! with usage page `0xFF00`. See `docs/protocol.md` for what is verified.

/// Report id of the `0xFF00` vendor collection.
pub const REPORT_ID: u8 = 0x07;

const OPCODE_VOLUME: u8 = 0x25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// The hardware volume changed (either wheel). `raw` is the device's own
    /// absolute value: `0x00` is the loudest and `0x38` the quietest observed.
    /// Fast wheel movements skip values. The unit is not established.
    Volume { raw: u8 },
    /// A report that is not about volume.
    Other { opcode: u8 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum DecodeError {
    #[error("input report too short: {0} byte(s)")]
    TooShort(usize),
    #[error("unexpected report id {0:#04x}")]
    UnexpectedReportId(u8),
}

/// Decodes one input report, report id first.
///
/// # Errors
/// Fails when the report is not from the `0xFF00` collection or is too short
/// to carry the value its opcode announces.
pub fn decode_input(report: &[u8]) -> Result<InputEvent, DecodeError> {
    let (&id, &opcode) = match report {
        [id, opcode, ..] => (id, opcode),
        _ => return Err(DecodeError::TooShort(report.len())),
    };
    if id != REPORT_ID {
        return Err(DecodeError::UnexpectedReportId(id));
    }
    if opcode != OPCODE_VOLUME {
        return Ok(InputEvent::Other { opcode });
    }
    match report.get(2) {
        Some(&raw) => Ok(InputEvent::Volume { raw }),
        None => Err(DecodeError::TooShort(report.len())),
    }
}

/// Report id of the `0xFFC0` vendor collection, which receives commands.
pub const COMMAND_REPORT_ID: u8 = 0x01;

/// Length of an output report of the command collection, report id included.
pub const COMMAND_REPORT_LEN: usize = 64;

/// Quietest hardware volume value. Values go from `0x00` (loudest) up to this.
pub const VOLUME_RAW_QUIETEST: u8 = 0x38;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("hardware volume {0:#04x} is outside 0x00..=0x38")]
pub struct VolumeOutOfRange(pub u8);

/// Builds the output report that sets the hardware volume to `raw`.
///
/// The value goes in the byte right after the opcode; the device was
/// observed to ignore the following byte, which is left at zero.
///
/// # Errors
/// Refuses values the device was never seen to report, rather than sending
/// something whose effect is unknown.
pub fn encode_set_volume(raw: u8) -> Result<[u8; COMMAND_REPORT_LEN], VolumeOutOfRange> {
    if raw > VOLUME_RAW_QUIETEST {
        return Err(VolumeOutOfRange(raw));
    }
    let mut report = [0u8; COMMAND_REPORT_LEN];
    report[0] = COMMAND_REPORT_ID;
    report[1] = OPCODE_VOLUME;
    report[2] = raw;
    Ok(report)
}

/// The command a model takes to set its volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VolumeCommand {
    /// `01 25 XX`: confirmed on the Arctis Nova Pro Omni.
    Omni,
    /// `06 21 00 XX`: published for the Arctis Nova Pro Wireless by another
    /// project, never sent by this one to a real device.
    NovaProWireless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    #[error(transparent)]
    OutOfRange(#[from] VolumeOutOfRange),
    #[error("an output report of {0} byte(s) cannot hold the volume command")]
    ReportTooShort(usize),
}

/// Builds the output report that sets the hardware volume to `raw` on a
/// model taking `command`, padded with zeros to `report_len`, the length the
/// device declares for its output reports.
///
/// # Errors
/// Refuses values outside the range the devices report, and a report length
/// too short for the command, rather than sending something else.
pub fn encode_volume(
    command: VolumeCommand,
    raw: u8,
    report_len: usize,
) -> Result<Vec<u8>, EncodeError> {
    if raw > VOLUME_RAW_QUIETEST {
        return Err(VolumeOutOfRange(raw).into());
    }
    let omni = [COMMAND_REPORT_ID, OPCODE_VOLUME, raw];
    let nova_pro_wireless = [0x06, 0x21, 0x00, raw];
    let bytes: &[u8] = match command {
        VolumeCommand::Omni => &omni,
        VolumeCommand::NovaProWireless => &nova_pro_wireless,
    };
    if report_len < bytes.len() {
        return Err(EncodeError::ReportTooShort(report_len));
    }
    let mut report = vec![0u8; report_len];
    report[..bytes.len()].copy_from_slice(bytes);
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_omni_command_is_the_one_confirmed_on_the_device_for_every_value() {
        for raw in 0..=VOLUME_RAW_QUIETEST {
            assert_eq!(
                encode_volume(VolumeCommand::Omni, raw, COMMAND_REPORT_LEN).as_deref(),
                Ok(&encode_set_volume(raw).unwrap()[..]),
                "raw {raw}"
            );
        }
    }

    #[test]
    fn the_nova_pro_wireless_command_has_the_published_layout() {
        let report = encode_volume(VolumeCommand::NovaProWireless, 0x28, 31).unwrap();
        assert_eq!(report[..4], [0x06, 0x21, 0x00, 0x28]);
        assert!(report[4..].iter().all(|&b| b == 0));
        assert_eq!(report.len(), 31);
    }

    #[test]
    fn no_command_is_built_out_of_range_or_for_a_report_too_short() {
        for command in [VolumeCommand::Omni, VolumeCommand::NovaProWireless] {
            assert_eq!(
                encode_volume(command, 0x39, 64),
                Err(EncodeError::OutOfRange(VolumeOutOfRange(0x39))),
                "{command:?}"
            );
            assert_eq!(
                encode_volume(command, 0x10, 2),
                Err(EncodeError::ReportTooShort(2)),
                "{command:?}"
            );
            assert!(encode_volume(command, 0x00, 64).is_ok(), "{command:?}");
            assert!(encode_volume(command, 0x38, 64).is_ok(), "{command:?}");
        }
    }

    #[test]
    fn set_volume_matches_the_layout_confirmed_on_the_device() {
        // The device took its value from byte 2 when sent `01 25 28 2c`.
        let report = encode_set_volume(0x28).unwrap();
        assert_eq!(report[..3], [0x01, 0x25, 0x28]);
        assert!(report[3..].iter().all(|&b| b == 0));
        assert_eq!(report.len(), 64);
    }

    #[test]
    fn set_volume_accepts_both_ends_and_refuses_beyond_the_quietest() {
        assert_eq!(encode_set_volume(0x00).unwrap()[2], 0x00);
        assert_eq!(encode_set_volume(0x38).unwrap()[2], 0x38);
        assert_eq!(encode_set_volume(0x39), Err(VolumeOutOfRange(0x39)));
        assert_eq!(encode_set_volume(0xff), Err(VolumeOutOfRange(0xff)));
    }

    const FIXTURE: &str = include_str!("../../../tests/fixtures/input-reports-ff00.txt");

    /// (report bytes, action noted at capture time) for each fixture line.
    fn fixture() -> Vec<(Vec<u8>, String)> {
        FIXTURE
            .lines()
            .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
            .map(|line| {
                let (hex, action) = line.split_once('|').expect("`|` separator");
                let bytes = hex
                    .split_whitespace()
                    .map(|b| u8::from_str_radix(b, 16).expect("hex byte"))
                    .collect();
                (bytes, action.trim().to_owned())
            })
            .collect()
    }

    #[test]
    fn captured_reports_decode_to_the_observed_events() {
        let decoded: Vec<_> = fixture()
            .iter()
            .map(|(bytes, action)| {
                assert_eq!(bytes.len(), 64, "fixture line for `{action}`");
                decode_input(bytes)
            })
            .collect();
        assert_eq!(
            decoded,
            [
                Ok(InputEvent::Volume { raw: 0x1b }),
                Ok(InputEvent::Volume { raw: 0x1c }),
                Ok(InputEvent::Volume { raw: 0x1b }),
                Ok(InputEvent::Volume { raw: 0x1c }),
                Ok(InputEvent::Other { opcode: 0xbb }),
                Ok(InputEvent::Other { opcode: 0xbb }),
            ]
        );
    }

    #[test]
    fn report_from_another_collection_is_rejected() {
        assert_eq!(
            decode_input(&[0x01, 0x25, 0x1b]),
            Err(DecodeError::UnexpectedReportId(0x01))
        );
    }

    #[test]
    fn truncated_reports_are_errors_not_a_default_volume() {
        assert_eq!(decode_input(&[]), Err(DecodeError::TooShort(0)));
        assert_eq!(decode_input(&[0x07]), Err(DecodeError::TooShort(1)));
        assert_eq!(decode_input(&[0x07, 0x25]), Err(DecodeError::TooShort(2)));
    }
}
