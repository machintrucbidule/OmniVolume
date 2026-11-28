//! Applies the engine's decisions through the two ports to the outside
//! world, and turns a failed device write into a lost device.

use std::fmt::Display;

use crate::mapping::{Curve, Grid};
use crate::sync::{Clock, Command, Engine, Event};

/// Port to the device's volume.
pub trait Hardware {
    type Error: Display;
    /// Sets the hardware volume to a raw value (0 loudest).
    ///
    /// # Errors
    /// Fails when the device did not accept the write.
    fn set_volume(&mut self, raw: u8) -> Result<(), Self::Error>;
}

/// Port to the Windows endpoint volume.
pub trait WindowsVolume {
    type Error: Display;
    /// Sets the slider position (0.0..=1.0).
    ///
    /// # Errors
    /// Fails when Windows refused the change.
    fn set_scalar(&mut self, scalar: f32) -> Result<(), Self::Error>;
    /// Corrects the slider position (0.0..=1.0) by a hair, as discreetly as
    /// possible.
    ///
    /// # Errors
    /// Fails when Windows refused the change.
    fn snap(&mut self, scalar: f32) -> Result<(), Self::Error>;
}

/// What a call ended up doing, for the caller to log.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    Nothing,
    WindowsSet(f32),
    WindowsSnapped(f32),
    HardwareSet(u8),
    WindowsFailed(String),
    /// The write failed; the device is now considered lost.
    HardwareFailed(String),
}

pub struct Controller<H, W, C> {
    engine: Engine,
    hardware: Option<H>,
    windows: W,
    clock: C,
}

impl<H: Hardware, W: WindowsVolume, C: Clock> Controller<H, W, C> {
    pub fn new(engine: Engine, windows: W, clock: C) -> Self {
        Self {
            engine,
            hardware: None,
            windows,
            clock,
        }
    }

    pub fn device_connected(&mut self, hardware: H) -> Outcome {
        self.hardware = Some(hardware);
        self.dispatch(Event::DeviceConnected)
    }

    pub fn device_lost(&mut self) -> Outcome {
        self.hardware = None;
        self.dispatch(Event::DeviceLost)
    }

    pub fn wheel(&mut self, raw: u8) -> Outcome {
        self.dispatch(Event::Wheel { raw })
    }

    pub fn windows_changed(&mut self, scalar: f32, own: bool) -> Outcome {
        self.dispatch(Event::Windows { scalar, own })
    }

    /// When [`Self::tick`] should next be called, on the injected clock.
    pub fn deadline(&self) -> Option<crate::sync::Millis> {
        self.engine.deadline()
    }

    /// Changes where the slider is placed, from now on.
    pub fn set_grid(&mut self, grid: Grid) {
        self.engine.set_grid(grid, &self.clock);
    }

    /// Changes the curve between slider and hardware; the hardware is given
    /// the value that now goes with the slider.
    pub fn set_curve(&mut self, curve: Curve) -> Outcome {
        let command = self.engine.set_curve(curve, &self.clock);
        self.apply(command)
    }

    /// The Windows port, for settings that live on the caller's side.
    pub fn windows_mut(&mut self) -> &mut W {
        &mut self.windows
    }

    /// Another Windows output is followed from now on, its slider being at
    /// `scalar`; or none at all. The Windows port must already point at it.
    pub fn output_changed(&mut self, scalar: Option<f32>) -> Outcome {
        self.dispatch(Event::OutputChanged { scalar })
    }

    pub fn tick(&mut self) -> Outcome {
        self.dispatch(Event::Tick)
    }

    fn dispatch(&mut self, event: Event) -> Outcome {
        let command = self.engine.handle(event, &self.clock);
        self.apply(command)
    }

    fn apply(&mut self, command: Option<Command>) -> Outcome {
        match command {
            None => Outcome::Nothing,
            Some(Command::SetWindows(scalar)) => match self.windows.set_scalar(scalar) {
                Ok(()) => Outcome::WindowsSet(scalar),
                Err(err) => Outcome::WindowsFailed(err.to_string()),
            },
            Some(Command::Snap(scalar)) => match self.windows.snap(scalar) {
                Ok(()) => Outcome::WindowsSnapped(scalar),
                Err(err) => Outcome::WindowsFailed(err.to_string()),
            },
            Some(Command::SetHardware(raw)) => {
                let Some(hardware) = self.hardware.as_mut() else {
                    return Outcome::Nothing;
                };
                match hardware.set_volume(raw) {
                    Ok(()) => Outcome::HardwareSet(raw),
                    Err(err) => {
                        let message = err.to_string();
                        self.hardware = None;
                        self.engine.handle(Event::DeviceLost, &self.clock);
                        Outcome::HardwareFailed(message)
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::mapping::{scalar_to_raw, step_to_scalar};
    use crate::sync::Millis;

    struct FixedClock;
    impl Clock for FixedClock {
        fn now(&self) -> Millis {
            0
        }
    }

    /// Records every write; fails them all once `broken` is set.
    #[derive(Clone, Default)]
    struct FakeHardware {
        writes: Rc<RefCell<Vec<u8>>>,
        broken: Rc<RefCell<bool>>,
    }
    impl Hardware for FakeHardware {
        type Error = &'static str;
        fn set_volume(&mut self, raw: u8) -> Result<(), Self::Error> {
            if *self.broken.borrow() {
                return Err("device gone");
            }
            self.writes.borrow_mut().push(raw);
            Ok(())
        }
    }

    #[derive(Clone, Default)]
    struct FakeWindows(Rc<RefCell<Vec<f32>>>);
    impl WindowsVolume for FakeWindows {
        type Error = &'static str;
        fn set_scalar(&mut self, scalar: f32) -> Result<(), Self::Error> {
            self.0.borrow_mut().push(scalar);
            Ok(())
        }
        fn snap(&mut self, scalar: f32) -> Result<(), Self::Error> {
            self.0.borrow_mut().push(scalar);
            Ok(())
        }
    }

    /// Device value for a slider position given in 2 % steps.
    fn device_at(step: u8) -> u8 {
        scalar_to_raw(step_to_scalar(step))
    }

    /// Controller whose Windows slider starts at 50 %.
    fn controller(windows: &FakeWindows) -> Controller<FakeHardware, FakeWindows, FixedClock> {
        let engine = Engine::new(0, step_to_scalar(25));
        Controller::new(engine, windows.clone(), FixedClock)
    }

    #[test]
    fn each_side_is_driven_through_its_port() {
        let (hardware, windows) = (FakeHardware::default(), FakeWindows::default());
        let mut controller = controller(&windows);

        assert_eq!(
            controller.device_connected(hardware.clone()),
            Outcome::HardwareSet(device_at(25))
        );
        assert_eq!(controller.wheel(22), Outcome::WindowsSet(0.6));
        assert_eq!(
            controller.windows_changed(step_to_scalar(10), false),
            Outcome::HardwareSet(device_at(10))
        );
        assert_eq!(*hardware.writes.borrow(), [device_at(25), device_at(10)]);
        assert_eq!(*windows.0.borrow(), [0.6]);
    }

    #[test]
    fn failed_write_drops_the_device_until_it_reconnects() {
        let (hardware, windows) = (FakeHardware::default(), FakeWindows::default());
        let mut controller = controller(&windows);
        controller.device_connected(hardware.clone());

        *hardware.broken.borrow_mut() = true;
        assert_eq!(
            controller.windows_changed(step_to_scalar(10), false),
            Outcome::HardwareFailed("device gone".to_owned())
        );
        // Device considered lost: further changes are not even attempted.
        assert_eq!(
            controller.windows_changed(step_to_scalar(15), false),
            Outcome::Nothing
        );

        // Back again: the Windows volume, which kept moving, is applied.
        *hardware.broken.borrow_mut() = false;
        assert_eq!(
            controller.device_connected(hardware.clone()),
            Outcome::HardwareSet(device_at(15))
        );
        assert_eq!(*hardware.writes.borrow(), [device_at(25), device_at(15)]);
    }
}
