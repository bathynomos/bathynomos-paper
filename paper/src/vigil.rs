//! How long the device stays awake without the reader.

use std::time::{Duration, Instant};

const MINUTE: Duration = Duration::from_secs(60);

/// After how many minutes the system of the device has it sleep.
const PATIENCE_OF_DEVICE: u8 = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    StayAwake,
    Sleep,
}

/// From the last time that the reader was there.
pub struct Vigil {
    since: Instant,
    /// Told twice to sleep, the device would wake.
    is_over: bool,
}

impl Vigil {
    pub const fn new(now: Instant) -> Self {
        Self {
            since: now,
            is_over: false,
        }
    }

    /// When the device is to sleep after so many minutes, unless its system sees to it.
    pub fn end(&self, patience: u8) -> Option<Instant> {
        let is_ours = !self.is_over && patience != PATIENCE_OF_DEVICE;
        is_ours.then(|| self.since + u32::from(patience) * MINUTE)
    }

    /// What the device is to be told now, if anything.
    pub fn order(&mut self, patience: u8, now: Instant) -> Option<Order> {
        let end = self.end(patience)?;
        self.is_over = now >= end;
        Some(if self.is_over {
            Order::Sleep
        } else {
            Order::StayAwake
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_told_once_to_sleep() {
        let start = Instant::now();
        let mut vigil = Vigil::new(start);
        assert_eq!(vigil.order(5, start + 4 * MINUTE), Some(Order::StayAwake));
        assert_eq!(vigil.order(5, start + 5 * MINUTE), Some(Order::Sleep));
        assert_eq!(vigil.order(5, start + 6 * MINUTE), None);
        assert_eq!(vigil.end(5), None);
        assert_eq!(
            Vigil::new(start).order(PATIENCE_OF_DEVICE, start + 60 * MINUTE),
            None
        );
    }
}
