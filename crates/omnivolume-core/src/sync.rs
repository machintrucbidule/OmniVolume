//! The synchronisation engine: turns what happens on either side into the
//! single action, if any, needed to bring the other side in line.
//!
//! Loop prevention rests on three independent guards:
//! 1. changes the program made itself are flagged by the caller and ignored;
//! 2. after a wheel movement, Windows changes are ignored for a short hold
//!    time, so that late or reordered notifications cannot fight the wheel;
//! 3. a Windows change that leaves the slider on the position the hardware
//!    value already corresponds to is a no-op, which makes any echo harmless
//!    even if guards 1 and 2 fail.

use crate::mapping;

/// Milliseconds on a monotonic clock.
pub type Millis = u64;

/// Source of time, injected so that tests never wait.
pub trait Clock {
    fn now(&self) -> Millis;
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// A wheel moved: the device reported its volume.
    Wheel {
        raw: u8,
    },
    /// The Windows endpoint volume changed. `own` is true when the program
    /// itself asked for that change.
    Windows {
        scalar: f32,
        own: bool,
    },
    /// The device became reachable; its current volume is unknown.
    DeviceConnected,
    DeviceLost,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// Always a multiple of 2 %.
    SetWindows(f32),
    SetHardware(u8),
}

#[derive(Debug)]
pub struct Engine {
    hold: Millis,
    /// Last known hardware value.
    hardware: Option<u8>,
    windows: f32,
    connected: bool,
    last_wheel: Option<Millis>,
}

impl Engine {
    /// `hold` is how long Windows changes are ignored after a wheel
    /// movement. `windows` is the endpoint's current slider position.
    #[must_use]
    pub fn new(hold: Millis, windows: f32) -> Self {
        Self {
            hold,
            hardware: None,
            windows,
            connected: false,
            last_wheel: None,
        }
    }

    pub fn handle(&mut self, event: Event, clock: &impl Clock) -> Option<Command> {
        match event {
            Event::Wheel { raw } => {
                self.hardware = Some(raw);
                self.last_wheel = Some(clock.now());
                let step = mapping::raw_to_step(raw);
                if mapping::scalar_to_step(self.windows) == step {
                    return None;
                }
                let scalar = mapping::step_to_scalar(step);
                self.windows = scalar;
                Some(Command::SetWindows(scalar))
            }
            Event::Windows { scalar, own } => {
                let in_hold = self
                    .last_wheel
                    .is_some_and(|at| clock.now().saturating_sub(at) < self.hold);
                if own || in_hold {
                    return None;
                }
                self.windows = scalar;
                self.align_hardware()
            }
            Event::DeviceConnected => {
                self.connected = true;
                self.hardware = None;
                self.last_wheel = None;
                self.align_hardware()
            }
            Event::DeviceLost => {
                self.connected = false;
                self.hardware = None;
                None
            }
        }
    }

    fn align_hardware(&mut self) -> Option<Command> {
        if !self.connected {
            return None;
        }
        let raw = mapping::scalar_to_raw(self.windows);
        let same_position = self.hardware.is_some_and(|hardware| {
            mapping::raw_to_step(hardware) == mapping::scalar_to_step(self.windows)
        });
        if same_position || self.hardware == Some(raw) {
            return None;
        }
        self.hardware = Some(raw);
        Some(Command::SetHardware(raw))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use proptest::prelude::*;

    use super::*;
    use crate::mapping::tests::cases;
    use crate::mapping::{raw_to_step, scalar_to_raw, step_to_scalar};

    struct FakeClock(Cell<Millis>);

    impl FakeClock {
        fn new() -> Self {
            Self(Cell::new(1_000))
        }
        fn advance(&self, ms: Millis) {
            self.0.set(self.0.get() + ms);
        }
    }

    impl Clock for FakeClock {
        fn now(&self) -> Millis {
            self.0.get()
        }
    }

    const HOLD: Millis = 250;

    fn keyboard(step: u8) -> Event {
        Event::Windows {
            scalar: step_to_scalar(step),
            own: false,
        }
    }

    fn device_at(step: u8) -> u8 {
        scalar_to_raw(step_to_scalar(step))
    }

    /// Engine with the device connected and the slider on `step`.
    fn aligned(step: u8, clock: &FakeClock) -> Engine {
        let mut engine = Engine::new(HOLD, step_to_scalar(step));
        assert_eq!(
            engine.handle(Event::DeviceConnected, clock),
            Some(Command::SetHardware(device_at(step)))
        );
        engine
    }

    #[test]
    fn connecting_applies_the_windows_volume_to_the_device() {
        let clock = FakeClock::new();
        let mut engine = Engine::new(HOLD, 0.5);
        assert_eq!(
            engine.handle(Event::DeviceConnected, &clock),
            Some(Command::SetHardware(28))
        );
    }

    #[test]
    fn wheel_movement_puts_the_slider_on_an_even_percentage() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        assert_eq!(
            engine.handle(Event::Wheel { raw: 22 }, &clock),
            Some(Command::SetWindows(0.6))
        );
    }

    #[test]
    fn wheel_notch_within_the_same_slider_position_sends_nothing() {
        // 57 hardware values share 51 slider positions, so some neighbours
        // sit on the same one.
        let (a, b) = (0u8..0x38)
            .map(|raw| (raw, raw + 1))
            .find(|&(a, b)| raw_to_step(a) == raw_to_step(b))
            .expect("two neighbours on one position");
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        engine.handle(Event::Wheel { raw: a }, &clock);
        assert_eq!(engine.handle(Event::Wheel { raw: b }, &clock), None);
    }

    #[test]
    fn own_windows_change_is_ignored() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        clock.advance(10_000);
        let own = Event::Windows {
            scalar: 0.1,
            own: true,
        };
        assert_eq!(engine.handle(own, &clock), None);
    }

    #[test]
    fn every_key_press_is_written_to_the_device() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        for step in [26, 27, 28, 27, 26] {
            assert_eq!(
                engine.handle(keyboard(step), &clock),
                Some(Command::SetHardware(device_at(step))),
                "slider step {step}"
            );
        }
    }

    #[test]
    fn windows_change_that_stays_on_the_same_position_sends_nothing() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        let nudge = Event::Windows {
            scalar: step_to_scalar(25) + 0.003,
            own: false,
        };
        assert_eq!(engine.handle(nudge, &clock), None);
    }

    #[test]
    fn stale_windows_notification_cannot_fight_the_wheel() {
        // The wheel went to 28 then 26. The notification for the first
        // slider move arrives late and unflagged: it must not pull the
        // device back.
        let clock = FakeClock::new();
        let mut engine = aligned(23, &clock);
        engine.handle(Event::Wheel { raw: 28 }, &clock);
        clock.advance(20);
        engine.handle(Event::Wheel { raw: 26 }, &clock);
        clock.advance(20);
        let stale = keyboard(raw_to_step(28));
        assert_eq!(engine.handle(stale, &clock), None);
    }

    #[test]
    fn windows_changes_count_again_once_the_hold_is_over() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        engine.handle(Event::Wheel { raw: 20 }, &clock);
        clock.advance(HOLD);
        assert_eq!(
            engine.handle(keyboard(10), &clock),
            Some(Command::SetHardware(device_at(10)))
        );
    }

    #[test]
    fn nothing_is_written_while_the_device_is_gone_then_windows_wins() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        engine.handle(Event::DeviceLost, &clock);
        assert_eq!(engine.handle(keyboard(10), &clock), None);
        assert_eq!(
            engine.handle(Event::DeviceConnected, &clock),
            Some(Command::SetHardware(device_at(10)))
        );
    }

    fn any_event() -> impl Strategy<Value = Event> {
        prop_oneof![
            4 => (0u8..=0x38).prop_map(|raw| Event::Wheel { raw }),
            4 => (proptest::num::f32::ANY, any::<bool>())
                .prop_map(|(scalar, own)| Event::Windows { scalar, own }),
            1 => Just(Event::DeviceConnected),
            1 => Just(Event::DeviceLost),
        ]
    }

    proptest! {
        #![proptest_config(cases())]

        #[test]
        fn no_sequence_of_events_writes_outside_the_device_range(
            events in proptest::collection::vec((any_event(), 0u64..600), 0..40),
        ) {
            let clock = FakeClock::new();
            let mut engine = Engine::new(HOLD, 0.5);
            for (event, delay) in events {
                clock.advance(delay);
                if let Some(Command::SetHardware(raw)) = engine.handle(event, &clock) {
                    prop_assert!(raw <= 0x38);
                }
            }
        }

        #[test]
        fn an_unflagged_echo_of_any_command_ends_the_exchange(
            events in proptest::collection::vec((any_event(), 0u64..600), 0..40),
        ) {
            // Worst case for loop prevention: Windows reports the program's
            // own slider change without the flag, after the hold time.
            let clock = FakeClock::new();
            let mut engine = Engine::new(HOLD, 0.5);
            for (event, delay) in events {
                clock.advance(delay);
                if let Some(Command::SetWindows(scalar)) = engine.handle(event, &clock) {
                    clock.advance(HOLD);
                    let echo = Event::Windows { scalar, own: false };
                    prop_assert_eq!(engine.handle(echo, &clock), None);
                }
            }
        }

        #[test]
        fn the_slider_is_only_ever_placed_on_an_even_percentage(
            events in proptest::collection::vec((any_event(), 0u64..600), 0..40),
        ) {
            let clock = FakeClock::new();
            let mut engine = Engine::new(HOLD, 0.5);
            for (event, delay) in events {
                clock.advance(delay);
                if let Some(Command::SetWindows(scalar)) = engine.handle(event, &clock) {
                    let step = crate::mapping::scalar_to_step(scalar);
                    prop_assert_eq!(scalar.to_bits(), step_to_scalar(step).to_bits());
                }
            }
        }
    }
}
