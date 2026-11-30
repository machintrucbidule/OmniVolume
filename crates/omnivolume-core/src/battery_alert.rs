//! When to warn that the headset's battery is low: once per discharge.

use crate::protocol::Battery;

/// How far above the threshold the level must come back before a new
/// warning can be given. Without it, a level going back and forth around
/// the threshold would warn each time it crosses it.
pub const REARM_MARGIN: u8 = 5;

/// Decides when a low-battery warning is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LowBatteryAlert {
    /// Warn at this level or below; `None` never warns.
    threshold: Option<u8>,
    /// Whether the next level at or below the threshold warns.
    armed: bool,
}

impl LowBatteryAlert {
    #[must_use]
    pub fn new(threshold: Option<u8>) -> Self {
        Self {
            threshold,
            armed: true,
        }
    }

    /// Takes the levels the device announced, and returns the headset's
    /// level when a warning is due now.
    ///
    /// A warning is given the first time the level is at or below the
    /// threshold, including when the program starts with a low battery.
    /// Then nothing more until the level is back at least
    /// [`REARM_MARGIN`] above the threshold, which takes a charge. Nothing
    /// is said while the headset charges, or while it cannot be reached.
    pub fn update(&mut self, battery: Battery) -> Option<u8> {
        let threshold = self.threshold?;
        if battery.charging() {
            return None;
        }
        let level = battery.headset_percent()?;
        if level >= threshold.saturating_add(REARM_MARGIN) {
            self.armed = true;
            return None;
        }
        if level <= threshold && self.armed {
            self.armed = false;
            return Some(level);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ON_BATTERY: u8 = 0x08;
    const CHARGING: u8 = 0x02;
    const AWAY: u8 = 0x01;

    fn levels(headset: u8, power: u8) -> Battery {
        Battery {
            headset,
            base: 100,
            power,
        }
    }

    /// The warnings given for a sequence of announcements.
    fn warnings(threshold: Option<u8>, sequence: &[(u8, u8)]) -> Vec<u8> {
        let mut alert = LowBatteryAlert::new(threshold);
        sequence
            .iter()
            .filter_map(|&(headset, power)| alert.update(levels(headset, power)))
            .collect()
    }

    #[test]
    fn a_discharge_warns_once_at_the_threshold() {
        let discharge: Vec<_> = (10..=30).rev().map(|level| (level, ON_BATTERY)).collect();
        assert_eq!(warnings(Some(20), &discharge), [20]);
    }

    #[test]
    fn a_level_going_back_and_forth_around_the_threshold_warns_once() {
        let sequence = [
            (21, ON_BATTERY),
            (20, ON_BATTERY),
            (21, ON_BATTERY),
            (20, ON_BATTERY),
            (19, ON_BATTERY),
        ];
        assert_eq!(warnings(Some(20), &sequence), [20]);
    }

    #[test]
    fn a_charge_allows_a_new_warning_on_the_next_discharge() {
        let sequence = [
            (20, ON_BATTERY),
            (20, CHARGING),
            (60, CHARGING),
            (60, ON_BATTERY),
            (20, ON_BATTERY),
        ];
        assert_eq!(warnings(Some(20), &sequence), [20, 20]);
    }

    #[test]
    fn a_short_charge_that_does_not_lift_the_level_does_not_warn_again() {
        let sequence = [
            (18, ON_BATTERY),
            (18, CHARGING),
            (19, CHARGING),
            (19, ON_BATTERY),
        ];
        assert_eq!(warnings(Some(20), &sequence), [18]);
    }

    #[test]
    fn a_program_started_on_a_low_battery_warns_at_once() {
        assert_eq!(warnings(Some(20), &[(12, ON_BATTERY)]), [12]);
    }

    #[test]
    fn nothing_is_said_while_charging_or_away_or_when_turned_off() {
        assert_eq!(warnings(Some(20), &[(10, CHARGING)]), [] as [u8; 0]);
        // A headset switched off is announced with a level of zero.
        assert_eq!(warnings(Some(20), &[(0, AWAY)]), [] as [u8; 0]);
        assert_eq!(warnings(None, &[(5, ON_BATTERY)]), [] as [u8; 0]);
    }
}
