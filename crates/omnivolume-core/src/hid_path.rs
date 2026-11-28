//! Identifiers Windows encodes in a HID device interface path.
//!
//! A composite USB device exposes one path per HID top-level collection,
//! shaped like `\\?\hid#vid_VVVV&pid_PPPP&mi_II&colCC#<instance>#{<class>}`.
//! `mi_II` is the USB interface number and `colCC` the 1-based top-level
//! collection index, both in hexadecimal. Either may be absent.

/// USB interface number and top-level collection index found in a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PathIds {
    pub usb_interface: Option<u8>,
    pub collection: Option<u8>,
}

/// Extracts the `mi_` and `col` fields from a device interface path.
///
/// Only the hardware-id segment (between the first and second `#`) is
/// inspected, so an instance id that happens to contain `&col` or `&mi_`
/// cannot be mistaken for a field.
#[must_use]
pub fn parse(path: &str) -> PathIds {
    let hardware_id = path.split('#').nth(1).unwrap_or("");
    let mut ids = PathIds {
        usb_interface: None,
        collection: None,
    };
    for field in hardware_id.split('&') {
        let field = field.to_ascii_lowercase();
        if let Some(hex) = field.strip_prefix("mi_") {
            ids.usb_interface = u8::from_str_radix(hex, 16).ok();
        } else if let Some(hex) = field.strip_prefix("col") {
            ids.collection = u8::from_str_radix(hex, 16).ok();
        }
    }
    ids
}

#[cfg(test)]
mod tests {
    use super::*;

    // Paths below are synthetic: the instance segment is a made-up value.
    const CLASS: &str = "{4d1e55b2-f16f-11cf-88cb-001111000030}";

    fn path(hardware_id: &str) -> String {
        format!(r"\\?\hid#{hardware_id}#0&00000000&0&0000#{CLASS}")
    }

    #[test]
    fn reads_interface_and_collection() {
        let ids = parse(&path("vid_1038&pid_0000&mi_03&col02"));
        assert_eq!(ids.usb_interface, Some(3));
        assert_eq!(ids.collection, Some(2));
    }

    #[test]
    fn fields_are_hexadecimal_and_case_insensitive() {
        let ids = parse(&path("VID_1038&PID_0000&MI_0A&Col1f"));
        assert_eq!(ids.usb_interface, Some(0x0A));
        assert_eq!(ids.collection, Some(0x1F));
    }

    #[test]
    fn missing_fields_are_none() {
        let ids = parse(&path("vid_1038&pid_0000"));
        assert_eq!(ids.usb_interface, None);
        assert_eq!(ids.collection, None);
    }

    #[test]
    fn instance_segment_is_not_parsed() {
        let p = format!(r"\\?\hid#vid_1038&pid_0000#7&mi_05&col09&0#{CLASS}");
        let ids = parse(&p);
        assert_eq!(ids.usb_interface, None);
        assert_eq!(ids.collection, None);
    }

    #[test]
    fn malformed_number_is_none_not_zero() {
        let ids = parse(&path("vid_1038&pid_0000&mi_zz&col"));
        assert_eq!(ids.usb_interface, None);
        assert_eq!(ids.collection, None);
    }
}
