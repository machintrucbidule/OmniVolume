//! Sending of individually approved test reports.
//!
//! Nothing can be sent that is not listed in [`APPROVED`]: there is no way
//! to pass arbitrary bytes on the command line. Each entry was approved by
//! the device owner for one send, with these exact bytes.

use omnivolume_win::hid::{self, EnumerateError, QueryError};
use omnivolume_win::hid_out;

use crate::STEELSERIES_VID;

/// Usage page of the vendor collection that receives commands.
const COMMAND_USAGE_PAGE: u16 = 0xFFC0;

/// (name, leading bytes of the report, report id first). The rest of the
/// report is zero padding.
const APPROVED: &[(&str, &[u8])] = &[
    // Candidate volume write by analogy with the Nova Pro Wireless: opcode
    // 0x25 with the quiet value 0x30 at both positions where third-party
    // sources place the value.
    ("volume-25-30-30", &[0x01, 0x25, 0x30, 0x30]),
    // Tells which byte carries the value: two different quiet values.
    ("volume-25-28-2c", &[0x01, 0x25, 0x28, 0x2c]),
    // Status query, exactly as the vendor software sends it over and over.
    // The device answers on the same collection with its state, battery
    // levels included, and changes nothing.
    ("status-b0", &[0x01, 0xb0]),
];

#[derive(Debug, thiserror::Error)]
pub enum SendError {
    #[error("`{0}` is not an approved report; approved: {1}")]
    NotApproved(String, String),
    #[error(transparent)]
    Enumerate(#[from] EnumerateError),
    #[error("expected exactly one command collection, found {0}")]
    CollectionCount(usize),
    #[error("command collection: {0}")]
    Query(#[from] QueryError),
    #[error("approved report is longer than the collection's output report")]
    TooLong,
}

pub fn run(name: &str) -> Result<(), SendError> {
    let Some((_, head)) = APPROVED.iter().find(|(n, _)| *n == name) else {
        let names: Vec<&str> = APPROVED.iter().map(|(n, _)| *n).collect();
        return Err(SendError::NotApproved(name.to_owned(), names.join(", ")));
    };

    let mut targets = Vec::new();
    for interface in hid::enumerate()? {
        let Ok(info) = interface.info else { continue };
        if info.vendor_id != STEELSERIES_VID {
            continue;
        }
        let caps = info.caps?;
        if caps.usage_page == COMMAND_USAGE_PAGE {
            targets.push((interface.path, caps.output_report_len));
        }
    }
    let [(path, output_report_len)] = targets.as_slice() else {
        return Err(SendError::CollectionCount(targets.len()));
    };

    let mut report = vec![0u8; usize::from(*output_report_len)];
    let Some(prefix) = report.get_mut(..head.len()) else {
        return Err(SendError::TooLong);
    };
    prefix.copy_from_slice(head);

    let shown: Vec<String> = head.iter().map(|b| format!("{b:02x}")).collect();
    println!(
        "sending {} + {} zero byte(s) as one output report",
        shown.join(" "),
        report.len() - head.len()
    );
    hid_out::send_output_report(path, &report)?;
    println!("sent: the device accepted the transfer");
    Ok(())
}
