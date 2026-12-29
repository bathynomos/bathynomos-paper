//! A Kindle, through FBInk for its screen, evdev for the finger, and lipc, the
//! service of its own system, for all the rest.

use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_ink::canvas::{Canvas, Rect};

use crate::finger;
use crate::screen::Screen;
use crate::system::{MOST_LIGHT, System};
use bathynomos_paper::device::{Device, Light, Refresh, Status, Tell};

/// The system only sleeps after minutes without a finger.
const STAY_AWAKE_EVERY: Duration = Duration::from_secs(30);

pub struct Kindle {
    screen: Screen,
    system: System,
    has_stayed_awake: Option<Instant>,
}

impl Kindle {
    /// Takes the screen and the finger until it ends, and tells what happens.
    pub fn open(tell: &Tell) -> io::Result<Self> {
        let screen = Screen::open()?;
        let grip = finger::follow(screen.size(), Arc::clone(tell))?;
        Ok(Self {
            screen,
            system: System::start(grip, tell)?,
            has_stayed_awake: None,
        })
    }
}

impl Device for Kindle {
    fn size(&self) -> (u16, u16) {
        self.screen.size()
    }

    fn show(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        self.screen.show(canvas, area, refresh)
    }

    fn status(&self) -> Status {
        self.system.status()
    }

    fn light(&self) -> Light {
        self.system.light()
    }

    fn most_light(&self) -> u8 {
        MOST_LIGHT
    }

    fn look(&mut self) {
        self.system.look();
    }

    fn set_light(&mut self, light: Light) {
        self.system.set_light(light);
    }

    fn set_airplane(&mut self, is_on: bool) {
        self.system.set_airplane(is_on);
    }

    fn stay_awake(&mut self) {
        let is_recent = |last: Instant| last.elapsed() < STAY_AWAKE_EVERY;
        if !self.has_stayed_awake.is_some_and(is_recent) {
            self.has_stayed_awake = Some(Instant::now());
            self.system.stay_awake();
        }
    }
}
