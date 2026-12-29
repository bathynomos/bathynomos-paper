//! What the application asks of the device that it runs on.

use std::io;
use std::sync::Arc;

use bathynomos_ink::canvas::{Canvas, Rect};
use bathynomos_ink::touch::Touch;

use crate::action::Gauge;

/// How the ink moves. The faster it is, the more it leaves of what was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// A part of the screen: a button, a menu.
    Part,
    /// Another page.
    Page,
    /// All black, then all that is to be seen: nothing is left of what was there.
    Clean,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Network {
    Airplane,
    /// The Wi-Fi alone is off.
    Off,
    Away,
    Connected,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Out of a hundred, where it is known.
    pub battery: Option<u8>,
    pub is_charging: bool,
    pub network: Network,
    /// Of the one that the device is connected to, where it is known.
    pub network_name: Option<String>,
}

/// In the steps of the device, from 0 to [`Device::most_light`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Light {
    pub brightness: u8,
    /// `None` where the light has one colour.
    pub warmth: Option<u8>,
}

impl Light {
    pub const fn step(self, gauge: Gauge) -> Option<u8> {
        match gauge {
            Gauge::Brightness => Some(self.brightness),
            Gauge::Warmth => self.warmth,
        }
    }

    /// The same with another step, where this can be changed.
    pub fn with(mut self, gauge: Gauge, step: u8) -> Self {
        match gauge {
            Gauge::Brightness => self.brightness = step,
            Gauge::Warmth => self.warmth = self.warmth.map(|_| step),
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Touch(Touch),
    /// The battery, the charger or the network is not what it was.
    Status,
    /// The device sleeps from now on, and shows what is drawn in the next seconds. The
    /// screen is lent to its system where that one asks for a code.
    Asleep {
        is_lent: bool,
    },
    /// The screen is the application's again.
    Awake,
    /// A computer copies a file to the device: told about once a second meanwhile.
    Copying,
    /// The books of the device may not be what they were.
    Books,
    /// The application can do nothing more for the reader, and is to end.
    Quit,
}

pub trait Device {
    /// The width and the height of the screen, in pixels.
    fn size(&self) -> (u16, u16);
    /// Shows this area of a picture that is as large as the screen.
    fn show(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()>;
    /// What was last known of these.
    fn status(&self) -> Status;
    fn light(&self) -> Light;
    /// The strongest light, and the warmest.
    fn most_light(&self) -> u8;
    /// Has the status looked at, which [`Event::Status`] tells once it is.
    fn look(&mut self);
    fn set_light(&mut self, light: Light);
    /// [`Event::Status`] tells that it is done, as for [`Self::set_wifi`].
    fn set_airplane(&mut self, is_on: bool);
    /// Leaves airplane mode if need be.
    fn set_wifi(&mut self, is_on: bool);
    /// Has the device sleep now, which [`Event::Asleep`] tells.
    fn sleep(&mut self);
    /// The reader touched the screen, which was then drawn again without a fault.
    fn has_answered(&mut self);
    /// The reader is there: the device is not to sleep yet.
    fn stay_awake(&mut self);
}

/// Hears what happens on the device, from any thread.
pub type Tell = Arc<dyn Fn(Event) + Send + Sync>;
