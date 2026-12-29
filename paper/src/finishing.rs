//! What is downloaded goes on while the device seems to sleep, until it is there.

use std::time::{Duration, Instant};

/// A page may take this long on a poor network. After that, nothing comes any more.
const SILENT_FOR: Duration = Duration::from_mins(1);
/// How often the device is told to go on, which it does for [`PUT_OFF`].
const EVERY: Duration = Duration::from_secs(30);
/// How long the device goes on each time that it is told to.
pub const PUT_OFF: Duration = Duration::from_mins(1);
/// Under this level, in percent, the battery is left to the reader.
const LEAST_BATTERY: u8 = 30;

#[derive(Debug, Default)]
pub struct Finishing {
    /// When something came last.
    came: Option<Instant>,
    /// When to tell the device to go on, once it is about to stop.
    next: Option<Instant>,
}

impl Finishing {
    /// A part of a book was downloaded.
    pub fn go_on(&mut self, now: Instant) {
        self.came = Some(now);
    }

    /// The device sleeps, and is about to stop all that runs.
    pub fn end_soon(&mut self, now: Instant) {
        self.next = Some(now);
    }

    /// The reader is back.
    pub fn wake(&mut self) {
        self.next = None;
    }

    pub fn next(&self) -> Option<Instant> {
        self.next
    }

    /// Whether the device is to be told now to go on. A charger spares the battery.
    pub fn is_to_go_on(&mut self, now: Instant, battery: Option<u8>, is_charging: bool) -> bool {
        if self.next.is_none_or(|next| now < next) {
            return false;
        }
        let is_coming = self.came.is_some_and(|came| now < came + SILENT_FOR);
        let has_power = is_charging || battery.is_some_and(|level| level >= LEAST_BATTERY);
        let goes_on = is_coming && has_power;
        self.next = goes_on.then(|| now + EVERY);
        goes_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_goes_on_for_as_long_as_something_comes() {
        let start = Instant::now();
        let mut finishing = Finishing::default();
        finishing.go_on(start);
        assert!(!finishing.is_to_go_on(start, Some(80), false));
        finishing.end_soon(start);
        assert!(finishing.is_to_go_on(start, Some(80), false));
        assert!(!finishing.is_to_go_on(start, Some(80), false));
        assert!(finishing.is_to_go_on(start + EVERY, Some(80), false));
        assert!(!finishing.is_to_go_on(start + 2 * EVERY, Some(80), false));
        assert_eq!(finishing.next(), None);
    }

    #[test]
    fn a_low_battery_is_spared() {
        let start = Instant::now();
        let mut finishing = Finishing::default();
        for (battery, is_charging, goes_on) in [
            (Some(LEAST_BATTERY - 1), false, false),
            (Some(LEAST_BATTERY - 1), true, true),
            (None, false, false),
        ] {
            finishing.go_on(start);
            finishing.end_soon(start);
            let told = finishing.is_to_go_on(start, battery, is_charging);
            assert_eq!(told, goes_on);
        }
    }
}
