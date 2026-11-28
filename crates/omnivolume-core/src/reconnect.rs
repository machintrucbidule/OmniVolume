//! When to try reaching the device again after losing it.
//!
//! Attempts are spaced by a delay that doubles after each failure up to a
//! ceiling, so that a device that stays away costs almost nothing, and that
//! comes back to the shortest delay as soon as the device answers.

use crate::sync::Millis;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Connected,
    /// No device; the next attempt is due at this time.
    Waiting {
        until: Millis,
    },
}

#[derive(Debug)]
pub struct Reconnect {
    shortest: Millis,
    longest: Millis,
    next_delay: Millis,
    link: Link,
}

impl Reconnect {
    /// Starts disconnected with an attempt due immediately.
    #[must_use]
    pub fn new(shortest: Millis, longest: Millis, now: Millis) -> Self {
        Self {
            shortest,
            longest: longest.max(shortest),
            next_delay: shortest,
            link: Link::Waiting { until: now },
        }
    }

    #[must_use]
    pub fn link(&self) -> Link {
        self.link
    }

    /// How long to wait before the next attempt; `None` while connected.
    #[must_use]
    pub fn wait(&self, now: Millis) -> Option<Millis> {
        match self.link {
            Link::Connected => None,
            Link::Waiting { until } => Some(until.saturating_sub(now)),
        }
    }

    pub fn opened(&mut self) {
        self.link = Link::Connected;
        self.next_delay = self.shortest;
    }

    /// An attempt failed, or an established link broke.
    pub fn failed(&mut self, now: Millis) {
        self.link = Link::Waiting {
            until: now.saturating_add(self.next_delay),
        };
        self.next_delay = self.next_delay.saturating_mul(2).min(self.longest);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_attempt_is_due_immediately() {
        let reconnect = Reconnect::new(500, 8_000, 10_000);
        assert_eq!(reconnect.wait(10_000), Some(0));
    }

    #[test]
    fn delay_doubles_up_to_the_ceiling() {
        let mut reconnect = Reconnect::new(500, 3_000, 0);
        let mut now = 0;
        let mut delays = Vec::new();
        for _ in 0..6 {
            reconnect.failed(now);
            let wait = reconnect.wait(now).unwrap();
            delays.push(wait);
            now += wait;
        }
        assert_eq!(delays, [500, 1_000, 2_000, 3_000, 3_000, 3_000]);
    }

    #[test]
    fn remaining_wait_shrinks_as_time_passes_and_never_goes_negative() {
        let mut reconnect = Reconnect::new(500, 8_000, 0);
        reconnect.failed(1_000);
        assert_eq!(reconnect.wait(1_200), Some(300));
        assert_eq!(reconnect.wait(9_999), Some(0));
    }

    #[test]
    fn success_resets_the_delay_for_the_next_loss() {
        let mut reconnect = Reconnect::new(500, 8_000, 0);
        reconnect.failed(0);
        reconnect.failed(500);
        reconnect.opened();
        assert_eq!(reconnect.link(), Link::Connected);
        assert_eq!(reconnect.wait(600), None);
        reconnect.failed(5_000);
        assert_eq!(reconnect.wait(5_000), Some(500));
    }
}
