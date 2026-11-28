//! The headsets the program knows about.
//!
//! Only a model whose behaviour was checked on real hardware is written to.
//! The others are listed from public sources (see `docs/protocol.md`): they
//! are reported to send the same wheel report, so the program can follow
//! their wheel, but it never sends them anything, and it only looks at them
//! at all when the user asks for experimental models.

/// USB vendor id of every model below.
pub const VENDOR_ID: u16 = 0x1038;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Support {
    /// Reading the wheel and writing the volume were both checked on real
    /// hardware.
    Verified,
    /// Known from public sources only. Wheel to Windows, nothing sent.
    Experimental,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Model {
    pub product_id: u16,
    pub name: &'static str,
    pub support: Support,
}

impl Model {
    /// Whether the volume may be written to this model.
    #[must_use]
    pub fn writable(&self) -> bool {
        self.support == Support::Verified
    }
}

pub const MODELS: &[Model] = &[
    Model {
        product_id: 0x2290,
        name: "Arctis Nova Pro Omni",
        support: Support::Verified,
    },
    Model {
        product_id: 0x2244,
        name: "Arctis Nova Elite",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x2270,
        name: "Arctis Nova Elite (Sage & Gold)",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x12E0,
        name: "Arctis Nova Pro Wireless",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x12E5,
        name: "Arctis Nova Pro Wireless X",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x225D,
        name: "Arctis Nova Pro Wireless X",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x12CB,
        name: "Arctis Nova Pro (GameDAC Gen 2)",
        support: Support::Experimental,
    },
    Model {
        product_id: 0x12CD,
        name: "Arctis Nova Pro (GameDAC Gen 2)",
        support: Support::Experimental,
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
        assert!(omni.writable());
    }

    #[test]
    fn unchecked_models_need_to_be_asked_for() {
        for model in MODELS.iter().filter(|m| m.support == Support::Experimental) {
            assert_eq!(find(model.product_id, false), None, "{}", model.name);
            assert_eq!(find(model.product_id, true), Some(model), "{}", model.name);
        }
    }

    #[test]
    fn nothing_is_ever_written_to_an_unchecked_model() {
        for model in MODELS {
            assert_eq!(
                model.writable(),
                model.support == Support::Verified,
                "{}",
                model.name
            );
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
