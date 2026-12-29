//! What the system of the Kindle is asked and told. Each takes a command of its own,
//! which the reader does not wait for: they are run on another thread, one by one.

use std::collections::VecDeque;
use std::io;
use std::mem::discriminant;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::warn;

use crate::cover::Cover;
use crate::finger::Grip;
use crate::lipc::{self, Property, Watch};
use bathynomos_paper::device::{Event, Light, Network, Status, Tell};

const BATTERY: Property = Property::new("com.lab126.powerd", "battLevel");
const CHARGING: Property = Property::new("com.lab126.powerd", "isCharging");
const BRIGHTNESS: Property = Property::new("com.lab126.powerd", "flIntensity");
/// That a Kindle whose light has one colour tells nothing here is unverified.
const WARMTH: Property = Property::new("com.lab126.powerd", "currentAmberLevel");
/// Whatever it is set to, the time before the device sleeps starts again.
const STAY_AWAKE: Property = Property::new("com.lab126.powerd", "touchScreenSaverTimeout");
const WIRELESS: Property = Property::new("com.lab126.cmd", "wirelessEnable");
const WIFI: Property = Property::new("com.lab126.wifid", "enable");
const CONNECTION: Property = Property::new("com.lab126.wifid", "cmState");
const NETWORK: Property = Property::new("com.lab126.wifid", "currentEssid");
/// As if the reader pressed it.
const POWER_BUTTON: Property = Property::new("com.lab126.powerd", "powerButton");
/// The window manager, which would put other windows above Paper.
const WINDOWS: &str = "awesome";

/// The strongest light, and the warmest.
pub const MOST_LIGHT: u8 = 24;

/// There when the reader has a code, which the system asks for before it tells that it
/// is awake.
const CODE: &str = "/var/local/system/userpasswdenabled";

const POWER_EVENTS: &str = "goingToScreenSaver,outOfScreenSaver,charging,notCharging";
const NETWORK_EVENTS: &str = "cmStateChange";

/// The system takes away what it showed while it slept, and does not tell when it
/// has.
const WAKING: Duration = Duration::from_millis(1500);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Order {
    Look,
    StayAwake,
    Light(Light),
    Airplane(bool),
    Wifi(bool),
    Sleep,
    Asleep,
    Awake,
    /// The application ends, once the others are done.
    Stop,
}

#[derive(Debug, Clone)]
struct Known {
    status: Status,
    light: Light,
}

/// The one that is asked and told.
pub struct System {
    orders: Sender<Order>,
    worker: Option<JoinHandle<()>>,
    known: Arc<Mutex<Known>>,
    _watches: [Watch; 2],
}

/// What the reader asked for last is still done.
impl Drop for System {
    fn drop(&mut self) {
        self.order(Order::Stop);
        if self
            .worker
            .take()
            .is_some_and(|worker| worker.join().is_err())
        {
            warn!("what the system was to be told is lost");
        }
    }
}

fn status() -> Status {
    let network = if WIRELESS.number() == Some(0) {
        Network::Airplane
    } else if WIFI.number() == Some(0) {
        Network::Off
    } else if CONNECTION.text().as_deref() == Some("CONNECTED") {
        Network::Connected
    } else {
        Network::Away
    };
    let battery = BATTERY.number().and_then(|level| u8::try_from(level).ok());
    Status {
        battery: battery.filter(|level| *level <= 100),
        is_charging: CHARGING.number() == Some(1),
        network,
        network_name: (network == Network::Connected)
            .then(|| NETWORK.field("essid"))
            .flatten(),
    }
}

fn light() -> Light {
    let step = |property: Property| {
        let step = property.number()?;
        Some(u8::try_from(step).map_or(0, |step| step.min(MOST_LIGHT)))
    };
    Light {
        brightness: step(BRIGHTNESS).unwrap_or(0),
        warmth: step(WARMTH),
    }
}

fn edit(known: &Mutex<Known>, change: impl FnOnce(&mut Known)) {
    change(&mut known.lock().unwrap_or_else(PoisonError::into_inner));
}

/// Leaves out what a later order makes useless: a finger on a slider asks for more
/// than can be done, and the device may sleep again as it wakes.
fn needed(orders: &[Order]) -> VecDeque<Order> {
    let is_followed = |at: usize, by: Order| {
        let same = |later: &Order| discriminant(later) == discriminant(&by);
        orders[at + 1..].iter().any(same)
    };
    let orders = orders.iter().copied().enumerate();
    let orders = orders.filter(|&(at, order)| match order {
        Order::Look | Order::StayAwake | Order::Light(_) => !is_followed(at, order),
        Order::Awake => !is_followed(at, Order::Asleep),
        Order::Airplane(_) | Order::Wifi(_) | Order::Sleep | Order::Asleep | Order::Stop => true,
    });
    orders.map(|(_, order)| order).collect()
}

struct Worker {
    ordered: Receiver<Order>,
    waiting: VecDeque<Order>,
    grip: Grip,
    cover: Cover,
    /// Whether the system has the screen and the finger.
    is_lent: bool,
    /// What the light was last set to: the reader may already want another.
    light: Light,
    known: Arc<Mutex<Known>>,
    tell: Tell,
}

impl Worker {
    fn follow(mut self) {
        while let Some(order) = self.next() {
            match order {
                Order::Stop => return,
                order => self.obey(order),
            }
        }
    }

    fn next(&mut self) -> Option<Order> {
        if self.waiting.is_empty() {
            self.waiting.push_back(self.ordered.recv().ok()?);
        }
        self.waiting.extend(self.ordered.try_iter());
        self.waiting = needed(self.waiting.make_contiguous());
        self.waiting.pop_front()
    }

    /// False when the screen is to stay with the system after all.
    fn wait_for_waking(&mut self) -> bool {
        let end = Instant::now() + WAKING;
        loop {
            let left = end.saturating_duration_since(Instant::now());
            let Ok(order) = self.ordered.recv_timeout(left) else {
                return true;
            };
            self.waiting.push_back(order);
            if matches!(order, Order::Asleep | Order::Stop) {
                return false;
            }
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Look => self.look(),
            Order::StayAwake => STAY_AWAKE.set(1),
            Order::Light(light) => {
                if light.brightness != self.light.brightness {
                    BRIGHTNESS.set(light.brightness.into());
                }
                if let Some(warmth) = light.warmth.filter(|_| light.warmth != self.light.warmth) {
                    WARMTH.set(warmth.into());
                }
                self.light = light;
            }
            Order::Airplane(true) => {
                WIFI.set(0);
                WIRELESS.set(0);
                self.look();
            }
            Order::Airplane(false) | Order::Wifi(true) => {
                WIRELESS.set(1);
                WIFI.set(1);
                self.look();
            }
            Order::Wifi(false) => {
                WIFI.set(0);
                self.look();
            }
            Order::Sleep => POWER_BUTTON.set(1),
            Order::Asleep => {
                self.is_lent |= Path::new(CODE).exists();
                (self.tell)(Event::Asleep {
                    is_lent: self.is_lent,
                });
                if self.is_lent {
                    self.lend();
                }
            }
            Order::Awake => {
                if self.is_lent && !self.take_back() {
                    return;
                }
                (self.tell)(Event::Awake);
                self.look();
            }
            Order::Stop => {}
        }
    }

    /// Has the system ask for the code of the reader as it wakes. It shows what it wants
    /// until then.
    fn lend(&mut self) {
        if let Err(error) = self.grip.release() {
            warn!(%error, "the system cannot have the finger");
        }
        if let Err(error) = self.cover.lift() {
            warn!(%error, "the system cannot have the screen");
        }
        lipc::run("killall", &["-CONT", WINDOWS]);
    }

    /// False when it is to stay with the system after all.
    fn take_back(&mut self) -> bool {
        if !self.wait_for_waking() {
            return false;
        }
        lipc::run("killall", &["-STOP", WINDOWS]);
        if let Err(error) = self.cover.lay_again() {
            warn!(%error, "the system may draw over the pages");
        }
        if let Err(error) = self.grip.take() {
            warn!(%error, "the system keeps the finger");
        }
        self.is_lent = false;
        true
    }

    fn look(&mut self) {
        let (status, light) = (status(), light());
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.status = status;
        if known.light == self.light {
            known.light = light;
        }
        drop(known);
        self.light = light;
        (self.tell)(Event::Status);
    }
}

impl System {
    /// Lends it the screen and the finger while it sleeps, for a reader with a code.
    pub fn start(grip: Grip, cover: Cover, tell: &Tell) -> io::Result<Self> {
        let first = Known {
            status: status(),
            light: light(),
        };
        let light = first.light;
        let known = Arc::new(Mutex::new(first));
        let (orders, ordered) = mpsc::channel();
        let worker = Worker {
            ordered,
            waiting: VecDeque::new(),
            grip,
            cover,
            is_lent: false,
            light,
            known: Arc::clone(&known),
            tell: Arc::clone(tell),
        };
        let worker = thread::Builder::new()
            .name("orders".to_owned())
            .spawn(move || worker.follow())?;
        let order = orders.clone();
        let quit = Arc::clone(tell);
        let power = lipc::watch("com.lab126.powerd", POWER_EVENTS, move |event| {
            let what = match event {
                Some("goingToScreenSaver") => Order::Asleep,
                Some("outOfScreenSaver") => Order::Awake,
                Some(_) => Order::Look,
                None => {
                    // Asleep, the system would not get the finger back.
                    quit(Event::Quit);
                    return;
                }
            };
            // The worker only ends with the application.
            order.send(what).ok();
        })?;
        let order = orders.clone();
        let network = lipc::watch("com.lab126.wifid", NETWORK_EVENTS, move |_| {
            order.send(Order::Look).ok();
        })?;
        Ok(Self {
            orders,
            worker: Some(worker),
            known,
            _watches: [power, network],
        })
    }

    fn order(&self, order: Order) {
        if self.orders.send(order).is_err() {
            warn!(?order, "the system is not told any more");
        }
    }

    fn known(&self) -> Known {
        self.known
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn status(&self) -> Status {
        self.known().status
    }

    pub fn light(&self) -> Light {
        self.known().light
    }

    pub fn look(&self) {
        self.order(Order::Look);
    }

    pub fn set_light(&self, light: Light) {
        edit(&self.known, |known| known.light = light);
        self.order(Order::Light(light));
    }

    pub fn set_airplane(&self, is_on: bool) {
        self.set_network(if is_on {
            Network::Airplane
        } else {
            Network::Away
        });
        self.order(Order::Airplane(is_on));
    }

    pub fn set_wifi(&self, is_on: bool) {
        self.set_network(if is_on { Network::Away } else { Network::Off });
        self.order(Order::Wifi(is_on));
    }

    /// Until the system tells what came of it.
    fn set_network(&self, network: Network) {
        edit(&self.known, |known| known.status.network = network);
    }

    pub fn sleep(&self) {
        self.order(Order::Sleep);
    }

    pub fn stay_awake(&self) {
        self.order(Order::StayAwake);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn light(brightness: u8) -> Order {
        Order::Light(Light {
            brightness,
            warmth: None,
        })
    }

    #[test]
    fn only_the_last_light_is_set() {
        let orders = [light(1), Order::Look, light(2), Order::Stop];
        assert_eq!(needed(&orders), [Order::Look, light(2), Order::Stop]);
        let orders = [Order::Airplane(true), Order::Airplane(false)];
        assert_eq!(needed(&orders), orders);
    }

    #[test]
    fn a_device_that_sleeps_again_was_not_awake() {
        let orders = [Order::Asleep, Order::Awake, Order::Asleep];
        assert_eq!(needed(&orders), [Order::Asleep, Order::Asleep]);
        let orders = [Order::Asleep, Order::Awake];
        assert_eq!(needed(&orders), orders);
    }
}
