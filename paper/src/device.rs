//! What the application asks of the device that it runs on.

use std::fmt;
use std::io;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_ink::canvas::{Canvas, Rect};
use bathynomos_ink::touch::Touch;
use jiff::Timestamp;

use crate::player::Output;

/// How the ink moves. The faster it is, the more it leaves of what was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refresh {
    /// What is only there until something else comes: black and white alone.
    Fast,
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

impl Network {
    pub const fn is_on(self) -> bool {
        matches!(self, Self::Away | Self::Connected)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// Out of a hundred, where it is known.
    pub battery: Option<u8>,
    pub is_charging: bool,
    pub network: Network,
    /// Of the one that the device is connected to, where it is known.
    pub network_name: Option<String>,
    pub wifi: Wifi,
    /// `None` where the device has none.
    pub bluetooth: Option<Bluetooth>,
}

impl Status {
    /// Whether the device is connected to the network of this name.
    pub fn is_joined(&self, network: &str) -> bool {
        self.network == Network::Connected && self.network_name.as_deref() == Some(network)
    }
}

impl Wifi {
    /// Leaves each network where the reader saw it, though it may not be heard any
    /// more, and tells the others after them.
    pub fn keep_order(&mut self, seen: Vec<Found>) {
        let mut found = std::mem::take(&mut self.found);
        self.found = seen;
        for old in &mut self.found {
            if let Some(at) = found.iter().position(|it| it.name == old.name) {
                *old = found.remove(at);
            }
        }
        self.found.append(&mut found);
    }
}

/// A network that the device hears.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub name: String,
    /// From 1 to 3.
    pub strength: u8,
    pub is_secured: bool,
    /// The device can join it again by itself.
    pub is_known: bool,
    pub is_supported: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joining {
    UnderWay,
    Refused,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wifi {
    /// What the last search found, each name once.
    pub found: Vec<Found>,
    pub is_searching: bool,
    /// The network that the reader wants last, until it is joined.
    pub joining: Option<(String, Joining)>,
}

/// Of what is reached by Bluetooth. The log leaves it out: it may be that of anybody.
#[derive(Clone, PartialEq, Eq)]
pub struct Address(pub String);

impl fmt::Debug for Address {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Address")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Apart,
    UnderWay,
    Connected,
    Refused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Headphones,
    Speaker,
    Car,
    PageTurner,
    /// Or not known.
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Nearby {
    pub address: Address,
    pub name: String,
    pub kind: Kind,
    /// The device can be connected to it again by itself.
    pub is_known: bool,
    pub link: Link,
}

impl Bluetooth {
    /// What has the sounds of the device.
    pub fn connected(&self) -> Option<&Nearby> {
        self.found
            .iter()
            .find(|it| it.link == Link::Connected && it.kind != Kind::PageTurner)
    }
}

impl Nearby {
    /// Whether there is more to do with it than to connect it.
    pub fn has_card(&self) -> bool {
        match self.link {
            Link::Apart | Link::Refused => self.is_known,
            Link::UnderWay => false,
            Link::Connected => true,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Bluetooth {
    pub is_on: bool,
    /// The reader turned it on, and it did not.
    pub has_failed: bool,
    pub is_searching: bool,
    /// Those that the device knows, then what the last search heard.
    pub found: Vec<Nearby>,
    /// From 1 to [`Device::most_volume`], while something is connected.
    pub volume: Option<u8>,
}

/// In the steps of the device, from 0 to [`Device::most_light`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Light {
    /// `None` where the screen has no light.
    pub brightness: Option<u8>,
    /// `None` where the light has one colour.
    pub warmth: Option<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// And when.
    Touch(Touch, Instant),
    /// Two fingers went apart, or closer, around this place. What the first of them does
    /// until it leaves is of the same gesture.
    Pinch { around: (i32, i32), is_apart: bool },
    /// A button beside the screen turns the page.
    Turn { is_forward: bool },
    /// A button of what the sound is heard with.
    Listen(Button),
    /// The battery, the charger or the network is not what it was.
    Status,
    /// The power button is held.
    Held,
    /// The device sleeps from now on, and shows what is drawn in the next seconds. The
    /// screen is lent to its system where that one asks for a code.
    Asleep { is_lent: bool },
    /// Asleep for a while, the device is about to stop all that runs.
    Stopping,
    /// The screen is the application's again.
    Awake,
    /// A computer wants the drive of the books, for itself alone.
    Computer,
    /// The battery is empty: the system is about to turn the device off.
    Emptied,
    /// What the reader asked of the start of the device is not done.
    Refused(Refusal),
    /// The application can do nothing more for the reader, and is to end.
    Quit,
}

/// What the buttons of headphones ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Play,
    Pause,
    Next,
    Previous,
}

/// Why the start of the device stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// The power could go while the system is written.
    Battery,
    Room,
    /// The system does not let itself be changed.
    System,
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
    /// [`Event::Status`] tells what it found, and what comes of the two others.
    fn search_networks(&mut self);
    /// Without a password, one that is known or has none.
    fn join_network(&mut self, name: &str, password: Option<&str>);
    fn forget_network(&mut self, name: &str);
    /// Leaves airplane mode if need be. [`Event::Status`] tells what comes of it, and of
    /// those below.
    fn set_bluetooth(&mut self, is_on: bool);
    fn search_nearby(&mut self);
    /// Has what is at this address play the sounds of the device.
    fn connect(&mut self, address: &Address);
    fn disconnect(&mut self, address: &Address);
    fn forget_nearby(&mut self, address: &Address);
    fn most_volume(&self) -> u8;
    /// Sets the volume of what is connected.
    fn set_volume(&mut self, step: u8);
    /// Has what is connected know whether the application plays, when that changes.
    fn tell_playing(&mut self, is_playing: bool);
    /// Plays a short sound, for the reader to hear where it comes from.
    fn play_sound(&mut self);
    /// Where what is listened to goes, on a device that plays sounds.
    fn output(&self) -> Option<Arc<dyn Output>>;
    /// Whether the application opens as the device starts. `None` where it cannot.
    fn opens_at_start(&self) -> Option<bool>;
    /// It counts at once. [`Event::Refused`] tells that it does not after all.
    fn set_opens_at_start(&mut self, is_wanted: bool);
    /// Has the device sleep now, which [`Event::Asleep`] tells.
    fn sleep(&mut self);
    /// Has it be awake, whatever it does.
    fn wake(&mut self);
    /// Sets the clock, which it has once this ends.
    fn set_time(&mut self, time: Timestamp);
    /// The reader touched the screen, which was then drawn again without a fault.
    fn has_answered(&mut self);
    /// The reader is there: the device is not to sleep yet.
    fn stay_awake(&mut self);
    /// After [`Event::Stopping`], has the device go on for this long.
    fn put_off_stop(&mut self, time: Duration);
}

/// Hears what happens on the device, from any thread.
pub type Tell = Arc<dyn Fn(Event) + Send + Sync>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_network_stays_where_it_was_seen() {
        let found = |name: &str, strength| Found {
            name: name.to_owned(),
            strength,
            is_secured: true,
            is_known: false,
            is_supported: true,
        };
        let mut wifi = Wifi {
            found: vec![found("Mill", 3), found("Lantern", 3)],
            ..Wifi::default()
        };
        wifi.keep_order(vec![found("Harbour", 2), found("Lantern", 1)]);
        let expected = [found("Harbour", 2), found("Lantern", 3), found("Mill", 3)];
        assert_eq!(wifi.found, expected);
    }
}
