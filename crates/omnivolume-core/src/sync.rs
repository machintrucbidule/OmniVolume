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
//!
//! With [`Grid::Headset`] the slider rests on the exact position of the
//! hardware value. A volume key moves it by 2 %, a little more than one
//! hardware value: the hardware follows by exactly one value, and once the
//! slider has been left alone for the hold time it is put back on the exact
//! position ([`Command::Snap`]). The caller learns when to come back from
//! [`Engine::deadline`] and then sends [`Event::Tick`]. The slider is never
//! corrected while it is still moving, so a mouse drag is not fought.
//!
//! The engine only works while an output is followed. When the followed
//! output changes ([`Event::OutputChanged`]) the two sides usually disagree:
//! the quieter one wins, so that the sound never gets louder by itself.

use crate::mapping::{self, Curve, Grid};
use crate::protocol::VOLUME_RAW_QUIETEST;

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
    /// The time given by [`Engine::deadline`] has come.
    Tick,
    /// Another Windows output is followed from now on, its slider being at
    /// `scalar`; or none at all (`None`), and everything waits.
    OutputChanged {
        scalar: Option<f32>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Command {
    /// Follow a wheel movement. A multiple of 2 % with [`Grid::Windows`].
    SetWindows(f32),
    SetHardware(u8),
    /// Place the slider without drawing attention to it: back on the exact
    /// position of the hardware value ([`Grid::Headset`]), or down to the
    /// hardware's level when a louder output starts being followed.
    Snap(f32),
}

#[derive(Debug)]
pub struct Engine {
    grid: Grid,
    curve: Curve,
    hold: Millis,
    /// Last known hardware value.
    hardware: Option<u8>,
    windows: f32,
    connected: bool,
    /// Whether a Windows output is followed at the moment.
    following: bool,
    last_wheel: Option<Millis>,
    /// When the slider is due to be checked against the hardware value.
    settle_at: Option<Millis>,
}

impl Engine {
    /// `hold` is how long Windows changes are ignored after a wheel
    /// movement. `windows` is the endpoint's current slider position.
    #[must_use]
    pub fn new(hold: Millis, windows: f32) -> Self {
        Self::with_grid(Grid::Windows, hold, windows)
    }

    #[must_use]
    pub fn with_grid(grid: Grid, hold: Millis, windows: f32) -> Self {
        Self {
            grid,
            curve: Curve::Linear,
            hold,
            hardware: None,
            windows: mapping::clean(windows),
            connected: false,
            following: true,
            last_wheel: None,
            settle_at: None,
        }
    }

    /// The same engine with another curve between slider and hardware.
    #[must_use]
    pub fn with_curve(mut self, curve: Curve) -> Self {
        self.curve = curve;
        self
    }

    /// Changes the curve. The slider stays where it is and the hardware is
    /// given the value that now goes with it, which may be louder: this is
    /// only ever done at the user's request.
    pub fn set_curve(&mut self, curve: Curve, clock: &impl Clock) -> Option<Command> {
        self.curve = curve;
        if !self.following || !self.connected {
            return None;
        }
        if self.grid == Grid::Headset {
            self.settle_at = Some(clock.now().saturating_add(self.hold));
        }
        let raw = self.curve.scalar_to_raw(self.windows);
        if self.hardware == Some(raw) {
            return None;
        }
        self.hardware = Some(raw);
        Some(Command::SetHardware(raw))
    }

    /// When [`Event::Tick`] is next wanted, if at all. `None` whenever
    /// nothing is pending: the caller can then wait without a time limit.
    #[must_use]
    pub fn deadline(&self) -> Option<Millis> {
        self.settle_at
    }

    /// Changes where the slider is placed, from now on. Nothing moves at
    /// once; on the headset grid the slider is brought to the exact position
    /// of the hardware value after the hold time.
    pub fn set_grid(&mut self, grid: Grid, clock: &impl Clock) {
        self.grid = grid;
        self.settle_at = match grid {
            Grid::Headset if self.connected => Some(clock.now().saturating_add(self.hold)),
            Grid::Headset | Grid::Windows => None,
        };
    }

    pub fn handle(&mut self, event: Event, clock: &impl Clock) -> Option<Command> {
        if let Event::OutputChanged { scalar } = event {
            return self.output_changed(scalar, clock);
        }
        if !self.following {
            // Only keep track of the device; touch nothing.
            match event {
                Event::Wheel { raw } => self.hardware = Some(raw.min(VOLUME_RAW_QUIETEST)),
                Event::DeviceConnected => {
                    self.connected = true;
                    self.hardware = None;
                }
                Event::DeviceLost => {
                    self.connected = false;
                    self.hardware = None;
                }
                Event::Windows { .. } | Event::Tick | Event::OutputChanged { .. } => {}
            }
            return None;
        }
        match self.grid {
            Grid::Windows => self.handle_on_windows_grid(event, clock),
            Grid::Headset => self.handle_on_headset_grid(event, clock),
        }
    }

    /// Slider position that stands for a hardware value on the current grid.
    fn position_of(&self, raw: u8) -> f32 {
        match self.grid {
            Grid::Windows => mapping::step_to_scalar(self.curve.raw_to_step(raw)),
            Grid::Headset => self.curve.raw_to_scalar(raw),
        }
    }

    fn output_changed(&mut self, scalar: Option<f32>, clock: &impl Clock) -> Option<Command> {
        self.last_wheel = None;
        self.settle_at = None;
        let Some(scalar) = scalar else {
            self.following = false;
            return None;
        };
        self.following = true;
        self.windows = mapping::clean(scalar);
        if !self.connected {
            return None;
        }
        if self.grid == Grid::Headset {
            self.settle_at = Some(clock.now().saturating_add(self.hold));
        }
        let wanted = self.curve.scalar_to_raw(self.windows);
        match self.hardware {
            // Lower raw means louder: the slider asks for more than the
            // device plays, so the slider comes down.
            Some(hardware) if wanted < hardware => {
                let position = self.position_of(hardware);
                if mapping::same_position(self.windows, position) {
                    return None;
                }
                self.windows = position;
                Some(Command::Snap(position))
            }
            Some(hardware) if wanted == hardware => None,
            // The device is louder than the slider, or its volume is not
            // known: the device follows the slider.
            _ => {
                self.hardware = Some(wanted);
                Some(Command::SetHardware(wanted))
            }
        }
    }

    fn in_hold(&self, now: Millis) -> bool {
        self.last_wheel
            .is_some_and(|at| now.saturating_sub(at) < self.hold)
    }

    fn handle_on_headset_grid(&mut self, event: Event, clock: &impl Clock) -> Option<Command> {
        let now = clock.now();
        match event {
            Event::Wheel { raw } => {
                let raw = raw.min(VOLUME_RAW_QUIETEST);
                self.hardware = Some(raw);
                self.last_wheel = Some(now);
                self.settle_at = Some(now.saturating_add(self.hold));
                let scalar = self.curve.raw_to_scalar(raw);
                if mapping::same_position(self.windows, scalar) {
                    return None;
                }
                self.windows = scalar;
                Some(Command::SetWindows(scalar))
            }
            Event::Windows { scalar, own } => {
                let scalar = mapping::clean(scalar);
                let before = self.windows;
                // Always remembered, so that the check made once things are
                // quiet sees where the slider really is.
                self.windows = scalar;
                if own || !self.connected {
                    return None;
                }
                if self.in_hold(now) {
                    // Right after a wheel movement the wheel wins. What
                    // arrives now is the volume key pressed to show the
                    // indicator, which rarely lands exactly on the position:
                    // put it right at once, before the eye can catch it.
                    let rest = self.curve.raw_to_scalar(self.hardware?);
                    if mapping::same_position(scalar, rest) {
                        return None;
                    }
                    self.windows = rest;
                    return Some(Command::Snap(rest));
                }
                self.settle_at = Some(now.saturating_add(self.hold));
                let nearest = self.curve.scalar_to_raw(scalar);
                let raw = match self.hardware {
                    None => nearest,
                    Some(hardware) => {
                        let rest = self.curve.raw_to_scalar(hardware);
                        if mapping::same_position(scalar, rest) {
                            return None;
                        }
                        if nearest == hardware && mapping::same_position(before, rest) {
                            // The slider left its resting position without
                            // reaching the next one: a key press, which must
                            // always be heard.
                            if scalar > rest {
                                hardware.saturating_sub(1)
                            } else {
                                (hardware + 1).min(VOLUME_RAW_QUIETEST)
                            }
                        } else {
                            nearest
                        }
                    }
                };
                if self.hardware == Some(raw) {
                    return None;
                }
                self.hardware = Some(raw);
                Some(Command::SetHardware(raw))
            }
            Event::Tick => {
                if !self.settle_at.is_some_and(|at| now >= at) {
                    return None;
                }
                self.settle_at = None;
                let rest = self.curve.raw_to_scalar(self.hardware?);
                if !self.connected || mapping::same_position(self.windows, rest) {
                    return None;
                }
                self.windows = rest;
                Some(Command::Snap(rest))
            }
            Event::DeviceConnected => {
                self.connected = true;
                self.last_wheel = None;
                self.settle_at = Some(now.saturating_add(self.hold));
                let raw = self.curve.scalar_to_raw(self.windows);
                self.hardware = Some(raw);
                Some(Command::SetHardware(raw))
            }
            Event::DeviceLost => {
                self.connected = false;
                self.hardware = None;
                self.settle_at = None;
                None
            }
            Event::OutputChanged { .. } => None,
        }
    }

    fn handle_on_windows_grid(&mut self, event: Event, clock: &impl Clock) -> Option<Command> {
        match event {
            Event::Wheel { raw } => {
                self.hardware = Some(raw);
                self.last_wheel = Some(clock.now());
                let step = self.curve.raw_to_step(raw);
                if mapping::scalar_to_step(self.windows) == step {
                    return None;
                }
                let scalar = mapping::step_to_scalar(step);
                self.windows = scalar;
                Some(Command::SetWindows(scalar))
            }
            Event::Windows { scalar, own } => {
                if own || self.in_hold(clock.now()) {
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
            Event::Tick | Event::OutputChanged { .. } => None,
        }
    }

    fn align_hardware(&mut self) -> Option<Command> {
        if !self.connected {
            return None;
        }
        let raw = self.curve.scalar_to_raw(self.windows);
        let same_position = self.hardware.is_some_and(|hardware| {
            self.curve.raw_to_step(hardware) == mapping::scalar_to_step(self.windows)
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
    use crate::mapping::tests::{any_curve, cases};
    use crate::mapping::{
        SCALAR_NOISE, raw_to_scalar, raw_to_step, same_position, scalar_to_raw, step_to_scalar,
    };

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

    /// Headset-grid engine, device connected, slider resting on `raw`.
    fn resting(raw: u8, clock: &FakeClock) -> Engine {
        let mut engine = Engine::with_grid(Grid::Headset, HOLD, raw_to_scalar(raw));
        assert_eq!(
            engine.handle(Event::DeviceConnected, clock),
            Some(Command::SetHardware(raw))
        );
        clock.advance(HOLD);
        assert_eq!(engine.handle(Event::Tick, clock), None);
        assert_eq!(engine.deadline(), None);
        engine
    }

    fn moved_to(scalar: f32) -> Event {
        Event::Windows { scalar, own: false }
    }

    #[test]
    fn windows_grid_never_asks_to_be_called_back() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        engine.handle(Event::Wheel { raw: 22 }, &clock);
        engine.handle(keyboard(10), &clock);
        assert_eq!(engine.deadline(), None);
        assert_eq!(engine.handle(Event::Tick, &clock), None);
    }

    #[test]
    fn on_the_headset_grid_every_wheel_notch_moves_the_slider() {
        let clock = FakeClock::new();
        let mut engine = resting(0x38, &clock);
        for raw in (0..0x38).rev() {
            assert_eq!(
                engine.handle(Event::Wheel { raw }, &clock),
                Some(Command::SetWindows(raw_to_scalar(raw))),
                "raw {raw}"
            );
        }
    }

    #[test]
    fn on_the_headset_grid_the_slider_is_snapped_once_it_is_quiet() {
        let clock = FakeClock::new();
        let mut engine = resting(28, &clock);
        // A small move up, short of the next hardware value's position.
        assert_eq!(
            engine.handle(moved_to(0.508), &clock),
            Some(Command::SetHardware(27))
        );
        let due = engine.deadline().expect("a snap is pending");
        clock.advance(HOLD - 1);
        assert!(clock.now() < due);
        assert_eq!(engine.handle(Event::Tick, &clock), None, "too early");
        clock.advance(1);
        assert_eq!(
            engine.handle(Event::Tick, &clock),
            Some(Command::Snap(raw_to_scalar(27)))
        );
        assert_eq!(engine.deadline(), None);
    }

    #[test]
    fn on_the_headset_grid_a_drag_is_followed_and_not_corrected_on_the_way() {
        let clock = FakeClock::new();
        let mut engine = resting(28, &clock);
        let mut written = Vec::new();
        for percent in [51u8, 52, 53, 54, 55, 56, 57] {
            clock.advance(15);
            match engine.handle(moved_to(f32::from(percent) / 100.0), &clock) {
                Some(Command::SetHardware(raw)) => written.push(raw),
                Some(other) => panic!("unexpected {other:?}"),
                None => {}
            }
            assert_eq!(engine.handle(Event::Tick, &clock), None, "at {percent} %");
        }
        // Ever louder, never back and forth.
        assert!(
            written.windows(2).all(|pair| pair[1] < pair[0]),
            "{written:?}"
        );
        assert_eq!(written.last(), Some(&scalar_to_raw(0.57)));
    }

    #[test]
    fn on_the_headset_grid_the_key_echo_after_a_wheel_move_is_corrected_at_once() {
        // The wheel went to 30. The slider was placed, then the volume key
        // pressed to show the indicator left it slightly off. Waiting for
        // the slider to be quiet would let the wrong figure be seen.
        let clock = FakeClock::new();
        let mut engine = resting(28, &clock);
        engine.handle(Event::Wheel { raw: 30 }, &clock);
        clock.advance(20);
        assert_eq!(
            engine.handle(moved_to(0.48), &clock),
            Some(Command::Snap(raw_to_scalar(30)))
        );
        // Nothing is left to do once things are quiet, and the device was
        // never written to.
        clock.advance(HOLD);
        assert_eq!(engine.handle(Event::Tick, &clock), None);
    }

    #[test]
    fn on_the_headset_grid_a_key_echo_that_lands_right_is_left_alone() {
        let clock = FakeClock::new();
        let mut engine = resting(28, &clock);
        engine.handle(Event::Wheel { raw: 30 }, &clock);
        clock.advance(20);
        assert_eq!(
            engine.handle(moved_to(raw_to_scalar(30) + 0.002), &clock),
            None
        );
    }

    #[test]
    fn switching_to_the_headset_grid_brings_the_slider_to_the_exact_position() {
        let clock = FakeClock::new();
        // Slider on 60 %, device on the value that goes with it.
        let mut engine = aligned(30, &clock);
        let device = device_at(30);
        engine.set_grid(Grid::Headset, &clock);
        clock.advance(HOLD);
        // The device is not touched: only the slider moves, by a hair.
        assert_eq!(
            engine.handle(Event::Tick, &clock),
            Some(Command::Snap(raw_to_scalar(device)))
        );
        // And from then on every wheel notch moves the slider.
        assert_eq!(
            engine.handle(Event::Wheel { raw: device + 1 }, &clock),
            Some(Command::SetWindows(raw_to_scalar(device + 1)))
        );
    }

    #[test]
    fn switching_back_to_the_windows_grid_cancels_the_pending_correction() {
        let clock = FakeClock::new();
        let mut engine = resting(28, &clock);
        engine.handle(moved_to(0.508), &clock);
        assert!(engine.deadline().is_some());
        engine.set_grid(Grid::Windows, &clock);
        assert_eq!(engine.deadline(), None);
        clock.advance(HOLD);
        assert_eq!(engine.handle(Event::Tick, &clock), None);
    }

    #[test]
    fn nothing_is_touched_while_no_output_is_followed() {
        let clock = FakeClock::new();
        for grid in [Grid::Windows, Grid::Headset] {
            let mut engine = Engine::with_grid(grid, HOLD, 0.5);
            engine.handle(Event::DeviceConnected, &clock);
            assert_eq!(
                engine.handle(Event::OutputChanged { scalar: None }, &clock),
                None
            );
            clock.advance(10_000);
            for event in [
                Event::Wheel { raw: 10 },
                moved_to(0.9),
                Event::Tick,
                Event::DeviceLost,
                Event::DeviceConnected,
            ] {
                assert_eq!(engine.handle(event, &clock), None, "{grid:?} {event:?}");
            }
            assert_eq!(engine.deadline(), None);
        }
    }

    #[test]
    fn a_louder_new_output_is_brought_down_to_the_device() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        let device = device_at(25);
        engine.handle(Event::OutputChanged { scalar: None }, &clock);
        // The new output's slider is at 100 %.
        assert_eq!(
            engine.handle(Event::OutputChanged { scalar: Some(1.0) }, &clock),
            Some(Command::Snap(step_to_scalar(raw_to_step(device))))
        );
    }

    #[test]
    fn a_quieter_new_output_brings_the_device_down() {
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        assert_eq!(
            engine.handle(Event::OutputChanged { scalar: Some(0.1) }, &clock),
            Some(Command::SetHardware(scalar_to_raw(0.1)))
        );
    }

    #[test]
    fn the_wheel_is_remembered_while_paused() {
        // Paused at 50 %, the wheel then goes quieter; the output that comes
        // back at 50 % must come down to the wheel's level.
        let clock = FakeClock::new();
        let mut engine = aligned(25, &clock);
        engine.handle(Event::OutputChanged { scalar: None }, &clock);
        engine.handle(Event::Wheel { raw: 40 }, &clock);
        assert_eq!(
            engine.handle(Event::OutputChanged { scalar: Some(0.5) }, &clock),
            Some(Command::Snap(step_to_scalar(raw_to_step(40))))
        );
    }

    #[test]
    fn an_output_followed_before_the_device_is_there_wins_at_connection() {
        let clock = FakeClock::new();
        let mut engine = Engine::new(HOLD, 0.5);
        engine.handle(Event::OutputChanged { scalar: None }, &clock);
        assert_eq!(
            engine.handle(Event::OutputChanged { scalar: Some(0.3) }, &clock),
            None
        );
        assert_eq!(
            engine.handle(Event::DeviceConnected, &clock),
            Some(Command::SetHardware(scalar_to_raw(0.3)))
        );
    }

    #[test]
    fn changing_the_curve_gives_the_device_its_new_value_and_leaves_the_slider() {
        let clock = FakeClock::new();
        // Slider on 20 %.
        let mut engine = aligned(10, &clock);
        assert_eq!(
            engine.set_curve(Curve::Strong, &clock),
            Some(Command::SetHardware(Curve::Strong.scalar_to_raw(0.2)))
        );
        // Same curve again: nothing to do.
        assert_eq!(engine.set_curve(Curve::Strong, &clock), None);
        // The wheel is then read through the new curve.
        let raw = Curve::Strong.scalar_to_raw(0.5);
        assert_eq!(
            engine.handle(Event::Wheel { raw }, &clock),
            Some(Command::SetWindows(0.5))
        );
    }

    #[test]
    fn changing_the_curve_while_paused_or_unplugged_touches_nothing() {
        let clock = FakeClock::new();
        let mut engine = aligned(10, &clock);
        engine.handle(Event::OutputChanged { scalar: None }, &clock);
        assert_eq!(engine.set_curve(Curve::Strong, &clock), None);
        let mut engine = Engine::new(HOLD, 0.2);
        assert_eq!(engine.set_curve(Curve::Gentle, &clock), None);
    }

    fn any_grid() -> impl Strategy<Value = Grid> {
        prop_oneof![Just(Grid::Windows), Just(Grid::Headset)]
    }

    fn any_event() -> impl Strategy<Value = Event> {
        prop_oneof![
            1 => Just(Event::Tick),
            1 => proptest::option::of(0.0f32..=1.0)
                .prop_map(|scalar| Event::OutputChanged { scalar }),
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
            grid in any_grid(),
            curve in any_curve(),
            events in proptest::collection::vec((any_event(), 0u64..600), 0..40),
        ) {
            let clock = FakeClock::new();
            let mut engine = Engine::with_grid(grid, HOLD, 0.5).with_curve(curve);
            for (event, delay) in events {
                clock.advance(delay);
                if let Some(Command::SetHardware(raw)) = engine.handle(event, &clock) {
                    prop_assert!(raw <= 0x38);
                }
            }
        }

        #[test]
        fn an_unflagged_echo_of_any_command_ends_the_exchange(
            grid in any_grid(),
            curve in any_curve(),
            noise in -SCALAR_NOISE..SCALAR_NOISE,
            events in proptest::collection::vec((any_event(), 0u64..600), 0..40),
        ) {
            // Worst case for loop prevention: Windows reports the program's
            // own slider change without the flag, after the hold time, and
            // with its usual rounding.
            let clock = FakeClock::new();
            let mut engine = Engine::with_grid(grid, HOLD, 0.5).with_curve(curve);
            for (event, delay) in events {
                clock.advance(delay);
                if let Some(Command::SetWindows(scalar) | Command::Snap(scalar)) =
                    engine.handle(event, &clock)
                {
                    clock.advance(HOLD);
                    let echo = Event::Windows { scalar: scalar + noise, own: false };
                    prop_assert_eq!(engine.handle(echo, &clock), None);
                    prop_assert_eq!(engine.handle(Event::Tick, &clock), None);
                }
            }
        }

        #[test]
        fn following_a_new_output_never_makes_anything_louder(
            grid in any_grid(),
            device in 0u8..=0x38,
            slider in 0.0f32..=1.0,
        ) {
            let clock = FakeClock::new();
            let mut engine = Engine::with_grid(grid, HOLD, raw_to_scalar(device));
            engine.handle(Event::DeviceConnected, &clock);
            engine.handle(Event::OutputChanged { scalar: None }, &clock);
            clock.advance(5_000);
            match engine.handle(Event::OutputChanged { scalar: Some(slider) }, &clock) {
                // Higher raw means quieter.
                Some(Command::SetHardware(raw)) => prop_assert!(raw > device),
                Some(Command::Snap(scalar)) => prop_assert!(scalar < slider),
                Some(Command::SetWindows(_)) => prop_assert!(false, "indicator shown"),
                None => {}
            }
        }

        #[test]
        fn on_the_headset_grid_a_key_press_from_rest_moves_exactly_one_value(
            start in 1u8..0x38,
            presses in proptest::collection::vec(
                (any::<bool>(), SCALAR_NOISE * 1.01..0.02f32),
                1..30,
            ),
        ) {
            // Whether Windows adds a full 2 % or stops at its own next
            // position (anything from just off the resting place to 2 %).
            let clock = FakeClock::new();
            let mut engine = resting(start, &clock);
            let mut raw = start;
            for (up, travel) in presses {
                let rest = raw_to_scalar(raw);
                let (scalar, expected) = if up {
                    (rest + travel, raw - 1)
                } else {
                    (rest - travel, raw + 1)
                };
                prop_assert_eq!(
                    engine.handle(moved_to(scalar), &clock),
                    Some(Command::SetHardware(expected))
                );
                raw = expected;
                clock.advance(HOLD);
                match engine.handle(Event::Tick, &clock) {
                    Some(Command::Snap(snapped)) => {
                        prop_assert_eq!(snapped.to_bits(), raw_to_scalar(raw).to_bits());
                    }
                    None => prop_assert!(same_position(scalar, raw_to_scalar(raw))),
                    other => prop_assert!(false, "unexpected {:?}", other),
                }
                if raw == 0 || raw == 0x38 {
                    break;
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
