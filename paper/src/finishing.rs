//! What is downloaded or listened to goes on while the device seems to sleep, until it is
//! over.

use std::time::{Duration, Instant};

/// How often the device is told to go on, which it does for [`PUT_OFF`].
const EVERY: Duration = Duration::from_secs(30);
/// How long the device goes on each time that it is told to. It tells again that it is
/// about to stop before it does.
pub const PUT_OFF: Duration = Duration::from_mins(1);
/// Under this level, in percent, the battery is left to the reader.
const LEAST_BATTERY: u8 = 30;

/// When to look next at what goes on, once the device is about to stop.
#[derive(Debug, Default)]
pub struct Finishing(Option<Instant>);

impl Finishing {
    /// The device sleeps, and is about to stop all that runs.
    pub fn end_soon(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    /// The reader is back.
    pub fn wake(&mut self) {
        self.0 = None;
    }

    pub fn next(&self) -> Option<Instant> {
        self.0
    }

    pub fn is_due(&self, now: Instant) -> bool {
        self.0.is_some_and(|next| now >= next)
    }

    /// Whether the device is to go on, now that it is due. A charger spares the
    /// battery.
    pub fn goes_on(
        &mut self,
        now: Instant,
        is_busy: bool,
        battery: Option<u8>,
        is_charging: bool,
    ) -> bool {
        let has_power = is_charging || battery.is_some_and(|level| level >= LEAST_BATTERY);
        let goes_on = is_busy && has_power;
        self.0 = goes_on.then(|| now + EVERY);
        goes_on
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_device_goes_on_for_as_long_as_a_book_is_copied() {
        let start = Instant::now();
        let mut finishing = Finishing::default();
        assert!(!finishing.is_due(start));
        finishing.end_soon(start);
        assert!(finishing.is_due(start));
        assert!(finishing.goes_on(start, true, Some(80), false));
        assert!(!finishing.is_due(start) && finishing.is_due(start + EVERY));
        assert!(!finishing.goes_on(start + EVERY, false, Some(80), false));
        assert_eq!(finishing.next(), None);
    }

    #[test]
    fn a_low_battery_is_spared() {
        let start = Instant::now();
        for (battery, is_charging, goes_on) in [
            (Some(LEAST_BATTERY - 1), false, false),
            (Some(LEAST_BATTERY - 1), true, true),
            (None, false, false),
        ] {
            let mut finishing = Finishing::default();
            let told = finishing.goes_on(start, true, battery, is_charging);
            assert_eq!(told, goes_on);
        }
    }
}
