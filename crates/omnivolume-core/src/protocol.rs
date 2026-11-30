//! Decoding of the input reports the device sends on its vendor collection
//! with usage page `0xFF00`. See `docs/protocol.md` for what is verified.

/// Report id of the `0xFF00` vendor collection.
pub const REPORT_ID: u8 = 0x07;

const OPCODE_VOLUME: u8 = 0x25;
const OPCODE_BATTERY: u8 = 0xb7;
const OPCODE_STATUS: u8 = 0xb0;

/// The power state byte when the headset itself cannot be reached. Seen on
/// the Arctis Nova Pro Omni when the headset was switched off, with `0x08`
/// coming back when it was switched on again; out of range is assumed to
/// give the same.
const POWER_HEADSET_AWAY: u8 = 0x01;

/// The power state byte while the headset charges from a cable. Seen on
/// the Arctis Nova Pro Omni each time a charging cable was plugged in, with
/// `0x08` coming back when it was pulled out.
const POWER_CHARGING: u8 = 0x02;

/// Battery levels as the base station reports them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Battery {
    /// Charge of the battery in the headset, in percent as sent.
    pub headset: u8,
    /// Charge of the battery in the base station's slot, in percent as sent.
    pub base: u8,
    /// Power state as sent: `0x08` on battery, `0x02` charging, `0x01`
    /// headset switched off.
    pub power: u8,
}

impl Battery {
    /// The headset's charge in percent, when there is one to show: `None`
    /// while the headset cannot be reached, and for a value that is not a
    /// percentage.
    #[must_use]
    pub fn headset_percent(&self) -> Option<u8> {
        (self.power != POWER_HEADSET_AWAY && self.headset <= 100).then_some(self.headset)
    }

    /// Whether the headset cannot be reached: switched off, or (assumed)
    /// out of range of the base station.
    #[must_use]
    pub fn headset_away(&self) -> bool {
        self.power == POWER_HEADSET_AWAY
    }

    /// Whether the headset is charging from a cable. Plugged in with a full
    /// battery, the state is said to be another one (`0x04`, not observed),
    /// which does not count as charging.
    #[must_use]
    pub fn charging(&self) -> bool {
        self.power == POWER_CHARGING
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputEvent {
    /// The hardware volume changed (either wheel). `raw` is the device's own
    /// absolute value: `0x00` is the loudest and `0x38` the quietest observed.
    /// Fast wheel movements skip values. The unit is not established.
    Volume { raw: u8 },
    /// The device announced its battery levels, which it does by itself.
    Battery(Battery),
    /// A report about something else.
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
    match (opcode, report.get(2..)) {
        (OPCODE_VOLUME, Some([raw, ..])) => Ok(InputEvent::Volume { raw: *raw }),
        (OPCODE_BATTERY, Some([headset, base, power, ..])) => Ok(InputEvent::Battery(Battery {
            headset: *headset,
            base: *base,
            power: *power,
        })),
        (OPCODE_VOLUME | OPCODE_BATTERY, _) => Err(DecodeError::TooShort(report.len())),
        _ => Ok(InputEvent::Other { opcode }),
    }
}

/// Builds the output report that asks the device for its state, padded
/// with zeros to `report_len`. The device answers on the command collection
/// (see [`decode_status_reply`]) and changes nothing. Confirmed on the
/// Arctis Nova Pro Omni; the vendor software sends the same report.
///
/// # Errors
/// Refuses a report length too short for the command.
pub fn encode_status_query(report_len: usize) -> Result<Vec<u8>, EncodeError> {
    let bytes = [COMMAND_REPORT_ID, OPCODE_STATUS];
    if report_len < bytes.len() {
        return Err(EncodeError::ReportTooShort(report_len));
    }
    let mut report = vec![0u8; report_len];
    report[..bytes.len()].copy_from_slice(&bytes);
    Ok(report)
}

/// Offsets in the answer to the status query, report id at 0.
const STATUS_HEADSET: usize = 6;
const STATUS_BASE: usize = 7;
const STATUS_POWER: usize = 15;

/// Reads the battery levels out of an input report of the command
/// collection, report id first. `None` for anything that is not a complete
/// answer to the status query.
#[must_use]
pub fn decode_status_reply(report: &[u8]) -> Option<Battery> {
    if report.get(..2) != Some(&[COMMAND_REPORT_ID, OPCODE_STATUS]) {
        return None;
    }
    Some(Battery {
        headset: *report.get(STATUS_HEADSET)?,
        base: *report.get(STATUS_BASE)?,
        power: *report.get(STATUS_POWER)?,
    })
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
    /// `06 25 XX`: the Omni's command with the `06` report id of the Arctis
    /// Nova Pro Wireless, reported as working on one by another project;
    /// never sent by this one to a real device.
    NovaProWireless,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum EncodeError {
    #[error(transparent)]
    OutOfRange(#[from] VolumeOutOfRange),
    #[error("an output report of {0} byte(s) cannot hold the command")]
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
    let nova_pro_wireless = [0x06, OPCODE_VOLUME, raw];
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
        assert_eq!(report[..3], [0x06, 0x25, 0x28]);
        assert!(report[3..].iter().all(|&b| b == 0));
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
                Ok(InputEvent::Battery(Battery {
                    headset: 77,
                    base: 99,
                    power: 0x08,
                })),
            ]
        );
    }

    /// The answer received from the device while its owner read 70 % on it.
    const STATUS_REPLY: [u8; 17] = [
        0x01, 0xb0, 0x01, 0x00, 0x01, 0x00, 0x46, 0x64, 0x07, 0x01, 0x02, 0x0a, 0x00, 0x00, 0x08,
        0x08, 0x02,
    ];

    #[test]
    fn the_status_reply_gives_the_level_its_owner_read_on_the_device() {
        let mut report = [0u8; 64];
        report[..STATUS_REPLY.len()].copy_from_slice(&STATUS_REPLY);
        let battery = decode_status_reply(&report).expect("a status reply");
        assert_eq!(
            battery,
            Battery {
                headset: 70,
                base: 100,
                power: 0x08
            }
        );
        assert_eq!(battery.headset_percent(), Some(70));
    }

    #[test]
    fn other_reports_of_the_command_collection_are_not_battery_levels() {
        // The version strings the vendor software asks for, a truncated
        // status reply, and a report of the event collection.
        assert_eq!(decode_status_reply(&[0x01, 0x10, 0x31, 0x2e, 0x33]), None);
        assert_eq!(decode_status_reply(&STATUS_REPLY[..15]), None);
        let mut event = STATUS_REPLY;
        event[0] = 0x07;
        assert_eq!(decode_status_reply(&event), None);
        assert_eq!(decode_status_reply(&[]), None);
    }

    #[test]
    fn no_level_is_shown_for_a_headset_that_is_away_or_a_value_out_of_range() {
        let battery = |headset, power| Battery {
            headset,
            base: 100,
            power,
        };
        assert_eq!(battery(0, 0x08).headset_percent(), Some(0));
        assert_eq!(battery(100, 0x02).headset_percent(), Some(100));
        assert_eq!(battery(70, 0x01).headset_percent(), None);
        assert_eq!(battery(101, 0x08).headset_percent(), None);
    }

    #[test]
    fn a_plugged_in_cable_is_announced_as_charging() {
        // As announced when a charging cable was plugged in, then pulled out.
        let plugged = [0x07, 0xb7, 0x58, 0x64, 0x02];
        let pulled = [0x07, 0xb7, 0x58, 0x64, 0x08];
        let charging = |report: &[u8]| match decode_input(report) {
            Ok(InputEvent::Battery(battery)) => Some(battery.charging()),
            _ => None,
        };
        assert_eq!(charging(&plugged), Some(true));
        assert_eq!(charging(&pulled), Some(false));
    }

    #[test]
    fn switching_the_headset_off_and_on_is_announced() {
        // As announced when the headset was switched off, then on again.
        let off = [0x07, 0xb7, 0x00, 0x64, 0x01];
        let on = [0x07, 0xb7, 0x52, 0x64, 0x08];
        let state = |report: &[u8]| match decode_input(report) {
            Ok(InputEvent::Battery(battery)) => {
                Some((battery.headset_away(), battery.headset_percent()))
            }
            _ => None,
        };
        assert_eq!(state(&off), Some((true, None)));
        assert_eq!(state(&on), Some((false, Some(82))));
    }

    #[test]
    fn the_status_query_is_the_one_the_device_answered() {
        let report = encode_status_query(64).unwrap();
        assert_eq!(report[..2], [0x01, 0xb0]);
        assert!(report[2..].iter().all(|&b| b == 0));
        assert_eq!(report.len(), 64);
        assert_eq!(encode_status_query(1), Err(EncodeError::ReportTooShort(1)));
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
        assert_eq!(
            decode_input(&[0x07, 0xb7, 0x46, 0x64]),
            Err(DecodeError::TooShort(4))
        );
    }
}
