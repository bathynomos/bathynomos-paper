//! The buttons beside the screen of some Kindles, which turn the pages.

use std::sync::Arc;
use std::{io, thread};

use evdev::{Device, EventSummary, KeyCode};
use tracing::warn;

use crate::finger::Grip;
use crate::hold::Hold;
use bathynomos_paper::device::{Event, Tell};

const UPPER: KeyCode = KeyCode::KEY_PAGEUP;
const LOWER: KeyCode = KeyCode::KEY_PAGEDOWN;
/// Those of the Voyage feel how hard they are pressed. On each side, the long one under
/// the thumb goes on, and the short one over it goes back. On the Oasis, it is the upper
/// one that goes on.
const PRESSED: &str = "fsr_keypad";
/// What a key that goes down is worth: held, it repeats.
const DOWN: i32 = 1;

fn goes_on(key: KeyCode, is_pressed: bool, is_upside_down: bool) -> bool {
    let is_upper = (key == UPPER) != is_upside_down;
    is_upper != is_pressed
}

/// Tells what they do, if there are any, on a thread of its own, and only to the application
/// until the grip is released.
pub fn follow(grip: &mut Grip, hold: Hold, tell: &Tell) -> io::Result<()> {
    // A keyboard has them among others.
    let has_only_them = |device: &Device| {
        let keys = device.supported_keys();
        keys.is_some_and(|keys| keys.iter().eq([UPPER, LOWER]))
    };
    let mut devices = evdev::enumerate().map(|(_, device)| device);
    let Some(mut device) = devices.find(has_only_them) else {
        return Ok(());
    };
    grip.hold(&device)?;
    let is_pressed = device.name() == Some(PRESSED);
    let tell = Arc::clone(tell);
    let mut follow = move || -> io::Result<()> {
        loop {
            for event in device.fetch_events()? {
                if let EventSummary::Key(_, key @ (UPPER | LOWER), DOWN) = event.destructure() {
                    let is_forward = goes_on(key, is_pressed, hold.is_upside_down());
                    tell(Event::Turn { is_forward });
                }
            }
        }
    };
    let buttons = thread::Builder::new().name("buttons".to_owned());
    buttons.spawn(move || {
        if let Err(error) = follow() {
            warn!(%error, "the buttons do not turn the pages any more");
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_under_the_same_finger_goes_on_whichever_way_up() {
        for (is_pressed, is_upside_down, on, back) in [
            (false, false, UPPER, LOWER),
            (false, true, LOWER, UPPER),
            (true, false, LOWER, UPPER),
            (true, true, UPPER, LOWER),
        ] {
            assert!(goes_on(on, is_pressed, is_upside_down));
            assert!(!goes_on(back, is_pressed, is_upside_down));
        }
    }
}
