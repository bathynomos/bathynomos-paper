//! The buttons beside the screen of some Kindles, which turn the pages.

use std::sync::Arc;
use std::{io, thread};

use evdev::{Device, EventSummary, KeyCode};
use tracing::warn;

use bathynomos_paper::device::{Event, Tell};

const UPPER: KeyCode = KeyCode::KEY_PAGEUP;
const LOWER: KeyCode = KeyCode::KEY_PAGEDOWN;
/// Those of the Voyage feel how hard they are pressed. On each side, the long one under
/// the thumb goes on, and the short one over it goes back. On the Oasis, it is the upper
/// one that goes on.
const PRESSED: &str = "fsr_keypad";
/// What a key that goes down is worth: held, it repeats.
const DOWN: i32 = 1;

pub struct Buttons {
    device: Device,
    /// The one that goes on.
    on: KeyCode,
}

impl Buttons {
    pub fn find(is_upside_down: bool) -> Option<Self> {
        let turns = |device: &Device| {
            let keys = device.supported_keys();
            keys.is_some_and(|keys| keys.contains(UPPER) && keys.contains(LOWER))
        };
        let (_, device) = evdev::enumerate().find(|(_, device)| turns(device))?;
        let is_pressed = device.name() == Some(PRESSED);
        let on = if is_pressed == is_upside_down {
            UPPER
        } else {
            LOWER
        };
        Some(Self { device, on })
    }

    pub const fn device(&self) -> &Device {
        &self.device
    }

    /// Tells what they do, on a thread of its own.
    pub fn follow(mut self, tell: &Tell) -> io::Result<()> {
        let tell = Arc::clone(tell);
        let mut follow = move || -> io::Result<()> {
            loop {
                for event in self.device.fetch_events()? {
                    if let EventSummary::Key(_, key @ (UPPER | LOWER), DOWN) = event.destructure() {
                        let is_forward = key == self.on;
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
}
