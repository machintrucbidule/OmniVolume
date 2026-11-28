//! Correspondence between the Windows slider and the hardware volume.
//!
//! - The hardware volume is a raw value from 0 (loudest) to
//!   [`VOLUME_RAW_QUIETEST`] (quietest): 57 values.
//! - The Windows slider is a scalar from 0.0 to 1.0. The volume keys move it
//!   by 2 %, so the program only ever places it on a multiple of 2 %: one of
//!   [`SLIDER_STEPS`] + 1 positions.
//!
//! The curve is linear. Because the hardware has more values than the slider
//! has positions, a few neighbouring hardware values share a position.
//!
//! With another [`Curve`] the hardware stays louder than that in the lower
//! part of the slider: the output followed in Windows already gets quieter
//! with its own slider, and both together make the bottom too faint.
//!
//! That is the [`Grid::Windows`] behaviour. With [`Grid::Headset`] the slider
//! is placed instead on the exact position of each hardware value
//! ([`raw_to_scalar`]): 57 positions, most of them not whole percentages.

use crate::protocol::VOLUME_RAW_QUIETEST;

/// Number of 2 % steps between the two ends of the slider.
pub const SLIDER_STEPS: u8 = 50;

/// The positions the program places the Windows slider on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Grid {
    /// Multiples of 2 %, the step of the volume keys. About one wheel notch
    /// in nine then leaves the slider where it is.
    #[default]
    Windows,
    /// One position per hardware value: every wheel notch moves the slider
    /// and every key press moves the hardware by exactly one value.
    Headset,
}

/// How the hardware volume follows the slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Curve {
    /// The same fraction of both ranges.
    #[default]
    Linear,
    /// The hardware stays somewhat louder in the lower part of the slider.
    Gentle,
    /// The same, more markedly.
    Strong,
}

impl Curve {
    /// Hardware fraction = slider fraction raised to this power. Below 1,
    /// the low end is raised while both ends stay where they are.
    fn exponent(self) -> f32 {
        match self {
            Self::Linear => 1.0,
            Self::Gentle => 0.8,
            Self::Strong => 0.6,
        }
    }

    /// Fraction of the hardware range, 0.0 quietest, for a slider scalar.
    fn hardware_fraction(self, scalar: f32) -> f32 {
        let scalar = clean(scalar);
        match self {
            Self::Linear => scalar,
            Self::Gentle | Self::Strong => scalar.powf(self.exponent()),
        }
    }

    /// Slider scalar for a fraction of the hardware range.
    fn slider_fraction(self, fraction: f32) -> f32 {
        match self {
            Self::Linear => fraction,
            Self::Gentle | Self::Strong => fraction.powf(1.0 / self.exponent()),
        }
    }

    /// Hardware value for a slider scalar. Never out of the hardware range.
    #[must_use]
    pub fn scalar_to_raw(self, scalar: f32) -> u8 {
        let up = round_to_u8(
            self.hardware_fraction(scalar) * f32::from(VOLUME_RAW_QUIETEST),
            VOLUME_RAW_QUIETEST,
        );
        VOLUME_RAW_QUIETEST - up
    }

    /// Slider scalar that stands exactly for a hardware value.
    #[must_use]
    pub fn raw_to_scalar(self, raw: u8) -> f32 {
        let up = VOLUME_RAW_QUIETEST - raw.min(VOLUME_RAW_QUIETEST);
        self.slider_fraction(f32::from(up) / f32::from(VOLUME_RAW_QUIETEST))
    }

    /// Slider position, in 2 % steps, for a hardware value.
    #[must_use]
    pub fn raw_to_step(self, raw: u8) -> u8 {
        scalar_to_step(self.raw_to_scalar(raw))
    }
}

/// Windows stores the level in decibels and reports a slightly different
/// scalar than the one it was given. Two scalars closer than this are the
/// same position. Far below the distance between two hardware values (1.8 %).
pub const SCALAR_NOISE: f32 = 0.004;

/// Whether two scalars are the same slider position, rounding aside.
#[must_use]
pub fn same_position(a: f32, b: f32) -> bool {
    (a - b).abs() <= SCALAR_NOISE
}

pub(crate) fn clean(scalar: f32) -> f32 {
    if scalar.is_nan() {
        0.0
    } else {
        scalar.clamp(0.0, 1.0)
    }
}

/// Rounds a value known to be within `0.0..=max` to the nearest whole number.
fn round_to_u8(value: f32, max: u8) -> u8 {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "callers pass a value in 0.0..=max, and max is a u8"
    )]
    let rounded = value.round() as u8;
    rounded.min(max)
}

/// Slider position, in 2 % steps, nearest to a scalar. Anything that is not
/// a number in 0.0..=1.0 is brought back into range; "not a number" maps to
/// the bottom of the slider.
#[must_use]
pub fn scalar_to_step(scalar: f32) -> u8 {
    round_to_u8(clean(scalar) * f32::from(SLIDER_STEPS), SLIDER_STEPS)
}

#[must_use]
pub fn step_to_scalar(step: u8) -> f32 {
    f32::from(step.min(SLIDER_STEPS)) / f32::from(SLIDER_STEPS)
}

/// Hardware value for a slider scalar, on the linear curve.
#[must_use]
pub fn scalar_to_raw(scalar: f32) -> u8 {
    Curve::Linear.scalar_to_raw(scalar)
}

/// Slider scalar that stands exactly for a hardware value, on the linear
/// curve.
#[must_use]
pub fn raw_to_scalar(raw: u8) -> f32 {
    Curve::Linear.raw_to_scalar(raw)
}

/// Slider position, in 2 % steps, for a hardware value, on the linear curve.
#[must_use]
pub fn raw_to_step(raw: u8) -> u8 {
    Curve::Linear.raw_to_step(raw)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Bounded number of cases: 64 unless `PROPTEST_CASES` says otherwise.
    pub(crate) fn cases() -> ProptestConfig {
        let cases = std::env::var("PROPTEST_CASES")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(64);
        ProptestConfig::with_cases(cases)
    }

    #[test]
    fn both_ends_of_the_slider_match_both_ends_of_the_device() {
        assert_eq!(scalar_to_raw(1.0), 0);
        assert_eq!(scalar_to_raw(0.0), 0x38);
        assert_eq!(raw_to_step(0), 50);
        assert_eq!(raw_to_step(0x38), 0);
    }

    pub(crate) fn any_curve() -> impl Strategy<Value = Curve> {
        prop_oneof![
            Just(Curve::Linear),
            Just(Curve::Gentle),
            Just(Curve::Strong)
        ]
    }

    #[test]
    fn every_curve_keeps_both_ends_where_they_are() {
        for curve in [Curve::Linear, Curve::Gentle, Curve::Strong] {
            assert_eq!(curve.scalar_to_raw(1.0), 0, "{curve:?}");
            assert_eq!(curve.scalar_to_raw(0.0), 0x38, "{curve:?}");
            assert_eq!(
                curve.raw_to_scalar(0).to_bits(),
                1.0f32.to_bits(),
                "{curve:?}"
            );
            assert_eq!(
                curve.raw_to_scalar(0x38).to_bits(),
                0.0f32.to_bits(),
                "{curve:?}"
            );
        }
    }

    #[test]
    fn stronger_curves_keep_the_device_louder_low_on_the_slider() {
        // Lower raw means louder. At 20 % of the slider:
        let linear = Curve::Linear.scalar_to_raw(0.2);
        let gentle = Curve::Gentle.scalar_to_raw(0.2);
        let strong = Curve::Strong.scalar_to_raw(0.2);
        assert_eq!(linear, 45);
        assert!(gentle < linear, "gentle {gentle}");
        assert!(strong < gentle, "strong {strong}");
    }

    #[test]
    fn wheel_values_land_on_even_percentages() {
        // Raw 22 is 60.7 % of the way up: the slider goes to 60 %, not 61 %.
        assert_eq!(raw_to_step(22), 30);
        assert_eq!(step_to_scalar(30).to_bits(), 0.6f32.to_bits());
    }

    #[test]
    fn garbage_scalars_are_brought_back_into_range() {
        assert_eq!(scalar_to_raw(f32::NAN), 0x38);
        assert_eq!(scalar_to_raw(-3.0), 0x38);
        assert_eq!(scalar_to_raw(f32::NEG_INFINITY), 0x38);
        assert_eq!(scalar_to_raw(f32::INFINITY), 0);
        assert_eq!(scalar_to_step(f32::NAN), 0);
        assert_eq!(scalar_to_step(7.0), 50);
        assert_eq!(raw_to_step(0xff), 0);
    }

    #[test]
    fn every_keyboard_step_changes_the_device() {
        // Otherwise a key press would move the slider but not the sound.
        for step in 0..SLIDER_STEPS {
            assert_ne!(
                scalar_to_raw(step_to_scalar(step)),
                scalar_to_raw(step_to_scalar(step + 1)),
                "steps {step} and {}",
                step + 1
            );
        }
    }

    proptest! {
        #![proptest_config(cases())]

        #[test]
        fn slider_position_survives_a_trip_through_the_device(step in 0u8..=50) {
            // Slider -> device -> slider gives the slider position back, so
            // writing the device for a key press never moves the slider.
            prop_assert_eq!(raw_to_step(scalar_to_raw(step_to_scalar(step))), step);
        }

        #[test]
        fn slider_position_tolerates_the_rounding_windows_applies(
            step in 0u8..=50,
            noise in -0.004f32..0.004,
        ) {
            // Windows stores the level in decibels and gives back a slightly
            // different scalar than the one it was given.
            prop_assert_eq!(scalar_to_step(step_to_scalar(step) + noise), step);
        }

        #[test]
        fn exact_slider_position_names_its_hardware_value(
            raw in 0u8..=0x38,
            noise in -SCALAR_NOISE..SCALAR_NOISE,
        ) {
            prop_assert_eq!(scalar_to_raw(raw_to_scalar(raw) + noise), raw);
        }

        #[test]
        fn a_curve_never_makes_the_device_quieter_than_the_linear_one(
            curve in any_curve(),
            scalar in 0.0f32..=1.0,
        ) {
            prop_assert!(curve.scalar_to_raw(scalar) <= Curve::Linear.scalar_to_raw(scalar));
        }

        #[test]
        fn on_every_curve_a_hardware_value_survives_a_trip_through_the_slider(
            curve in any_curve(),
            raw in 0u8..=0x38,
        ) {
            prop_assert_eq!(curve.scalar_to_raw(curve.raw_to_scalar(raw)), raw);
        }

        #[test]
        fn on_every_curve_louder_never_maps_to_quieter(
            curve in any_curve(),
            a in 0.0f32..=1.0,
            b in 0.0f32..=1.0,
            x in 0u8..=0x38,
            y in 0u8..=0x38,
        ) {
            let (low, high) = if a <= b { (a, b) } else { (b, a) };
            prop_assert!(curve.scalar_to_raw(high) <= curve.scalar_to_raw(low));
            let (loud, quiet) = if x <= y { (x, y) } else { (y, x) };
            prop_assert!(curve.raw_to_scalar(loud) >= curve.raw_to_scalar(quiet));
        }

        #[test]
        fn results_are_always_in_range(scalar in proptest::num::f32::ANY, raw in any::<u8>()) {
            prop_assert!(scalar_to_raw(scalar) <= 0x38);
            prop_assert!(scalar_to_step(scalar) <= 50);
            prop_assert!(raw_to_step(raw) <= 50);
        }

        #[test]
        fn louder_never_maps_to_quieter(a in 0.0f32..=1.0, b in 0.0f32..=1.0, x in 0u8..=0x38, y in 0u8..=0x38) {
            let (low, high) = if a <= b { (a, b) } else { (b, a) };
            // Lower raw means louder.
            prop_assert!(scalar_to_raw(high) <= scalar_to_raw(low));
            let (loud, quiet) = if x <= y { (x, y) } else { (y, x) };
            prop_assert!(raw_to_step(loud) >= raw_to_step(quiet));
        }
    }
}
