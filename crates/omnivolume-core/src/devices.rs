//! The headsets the program knows about.
//!
//! Only the Arctis Nova Pro Omni was checked on real hardware. The others
//! are listed from public sources (see `docs/protocol.md`): their wheel
//! report and their volume command are what those sources or the Omni's own
//! protocol suggest, and nobody has confirmed them with this program. They
//! are used unless the user turns experimental models off.

use crate::protocol::VolumeCommand;

/// USB vendor id of every model below.
pub const VENDOR_ID: u16 = 0x1038;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Reading the wheel and writing the volume were both checked on real
    /// hardware.
    Verified,
    /// Known from public sources only; never tried with this program.
    Experimental,
}

/// How the battery level of a model is learnt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatterySource {
    /// Asked once when the headset connects, then taken from what the
    /// device announces by itself. Checked on real hardware.
    Query,
    /// Only taken from what the device announces by itself: nothing is sent
    /// to ask. For a model of the same family that nobody tried.
    Listen,
    /// Not known for this model: nothing is asked, nothing is shown.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub product_id: u16,
    pub name: &'static str,
    pub support: Support,
    /// How this model is told its volume.
    pub command: VolumeCommand,
    pub battery: BatterySource,
}

pub const MODELS: &[Model] = &[
    Model {
        product_id: 0x2290,
        name: "Arctis Nova Pro Omni",
        support: Support::Verified,
        command: VolumeCommand::Omni,
        battery: BatterySource::Query,
    },
    Model {
        product_id: 0x2244,
        name: "Arctis Nova Elite",
        support: Support::Experimental,
        command: VolumeCommand::Omni,
        battery: BatterySource::Listen,
    },
    Model {
        product_id: 0x2270,
        name: "Arctis Nova Elite (Sage & Gold)",
        support: Support::Experimental,
        command: VolumeCommand::Omni,
        battery: BatterySource::Listen,
    },
    Model {
        product_id: 0x12E0,
        name: "Arctis Nova Pro Wireless",
        support: Support::Experimental,
        command: VolumeCommand::NovaProWireless,
        battery: BatterySource::Unknown,
    },
    Model {
        product_id: 0x12E5,
        name: "Arctis Nova Pro Wireless X",
        support: Support::Experimental,
        command: VolumeCommand::NovaProWireless,
        battery: BatterySource::Unknown,
    },
    Model {
        product_id: 0x225D,
        name: "Arctis Nova Pro Wireless X",
        support: Support::Experimental,
        command: VolumeCommand::NovaProWireless,
        battery: BatterySource::Unknown,
    },
    Model {
        product_id: 0x12CB,
        name: "Arctis Nova Pro (GameDAC Gen 2)",
        support: Support::Experimental,
        command: VolumeCommand::NovaProWireless,
        battery: BatterySource::Unknown,
    },
    Model {
        product_id: 0x12CD,
        name: "Arctis Nova Pro (GameDAC Gen 2)",
        support: Support::Experimental,
        command: VolumeCommand::NovaProWireless,
        battery: BatterySource::Unknown,
    },
];

/// The model with this product id, if the program may use it: verified
/// models always, experimental ones only when `experimental` is set.
#[must_use]
pub fn find(product_id: u16, experimental: bool) -> Option<&'static Model> {
    MODELS
        .iter()
        .find(|model| model.product_id == product_id)
        .filter(|model| experimental || model.support == Support::Verified)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_checked_headset_is_always_used() {
        let omni = find(0x2290, false).expect("the Omni");
        assert_eq!(omni.support, Support::Verified);
        assert_eq!(omni.command, VolumeCommand::Omni);
    }

    #[test]
    fn unchecked_models_can_be_turned_off() {
        for model in MODELS.iter().filter(|m| m.support == Support::Experimental) {
            assert_eq!(find(model.product_id, false), None, "{}", model.name);
            assert_eq!(find(model.product_id, true), Some(model), "{}", model.name);
        }
    }

    #[test]
    fn only_one_model_is_marked_as_checked() {
        // Marking a model as verified is a claim about real hardware.
        let verified: Vec<_> = MODELS
            .iter()
            .filter(|model| model.support == Support::Verified)
            .map(|model| model.product_id)
            .collect();
        assert_eq!(verified, [0x2290]);
    }

    #[test]
    fn each_family_is_given_its_own_command() {
        for (product_id, command) in [
            (0x2290, VolumeCommand::Omni),
            (0x2244, VolumeCommand::Omni),
            (0x2270, VolumeCommand::Omni),
            (0x12E0, VolumeCommand::NovaProWireless),
            (0x12E5, VolumeCommand::NovaProWireless),
            (0x225D, VolumeCommand::NovaProWireless),
            (0x12CB, VolumeCommand::NovaProWireless),
            (0x12CD, VolumeCommand::NovaProWireless),
        ] {
            let model = find(product_id, true).expect("a listed model");
            assert_eq!(model.command, command, "{}", model.name);
        }
        assert_eq!(MODELS.len(), 8);
    }

    #[test]
    fn only_the_checked_headset_is_asked_for_its_battery() {
        // Asking sends a report: that is only done where it was confirmed.
        for model in MODELS {
            let expected = match (model.support, model.command) {
                (Support::Verified, _) => BatterySource::Query,
                (Support::Experimental, VolumeCommand::Omni) => BatterySource::Listen,
                (Support::Experimental, VolumeCommand::NovaProWireless) => BatterySource::Unknown,
            };
            assert_eq!(model.battery, expected, "{}", model.name);
        }
    }

    #[test]
    fn other_devices_of_the_vendor_are_left_alone() {
        // A mouse or a keyboard of the same brand must never be touched.
        assert_eq!(find(0x1234, true), None);
        assert_eq!(find(0x0000, true), None);
    }

    #[test]
    fn a_product_id_names_one_model_only() {
        for (index, model) in MODELS.iter().enumerate() {
            assert!(
                MODELS[index + 1..]
                    .iter()
                    .all(|other| other.product_id != model.product_id),
                "{:#06x} is listed twice",
                model.product_id
            );
        }
    }
}
