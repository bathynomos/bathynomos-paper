//! What the system of the Kindle is asked and told. Each takes a command of its own,
//! which the reader does not wait for: they are run on another thread, one by one.

use std::cmp::Reverse;
use std::collections::VecDeque;
use std::mem::{self, discriminant};
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SendError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{fmt, io};

use jiff::Timestamp;
use tracing::warn;

use crate::bluetooth::Service;
use crate::cover::{self, Cover};
use crate::finger::Grip;
use crate::hold::Hold;
use crate::lipc::{self, Property, Table, Value, Watch};
use bathynomos_paper::device::{Event, Found, Joining, Light, Network, Status, Tell, Wifi};

const BATTERY: Property = Property::new("com.lab126.powerd", "battLevel");
/// Told for as long as there is a cable, with a battery that is full too.
pub const CHARGING: Property = Property::new("com.lab126.powerd", "isCharging");
const BRIGHTNESS: Property = Property::new("com.lab126.powerd", "flIntensity");
const WARMTH: Property = Property::new("com.lab126.powerd", "currentAmberLevel");
/// Whatever it is set to, the time before the device sleeps starts again.
const STAY_AWAKE: Property = Property::new("com.lab126.powerd", "touchScreenSaverTimeout");
const WIRELESS: Property = Property::new("com.lab126.cmd", "wirelessEnable");
/// The system turns the Wi-Fi on again by itself, unless it is kept from it here:
/// `start.sh` gives it back.
const KEPT_OFF: Property = Property::new("com.lab126.cmd", "disableInterfaces");
const WIFI: Property = Property::new("com.lab126.wifid", "enable");
const CONNECTION: Property = Property::new("com.lab126.wifid", "cmState");
const NETWORK: Property = Property::new("com.lab126.wifid", "currentEssid");
const NETWORKS: Property = Property::new("com.lab126.wifid", "scanList");
const SEARCH: Property = Property::new("com.lab126.wifid", "scan");
const SEARCHING: Property = Property::new("com.lab126.wifid", "scanState");
/// These take the name of a network, but for the first, which also takes its password.
const LEARN: Property = Property::new("com.lab126.wifid", "createProfile");
const FORGET: Property = Property::new("com.lab126.wifid", "deleteProfile");
const JOIN: Property = Property::new("com.lab126.wifid", "cmConnect");
/// How many seconds the device goes on before it stops all that runs.
const GO_ON: Property = Property::new("com.lab126.powerd", "deferSuspend");
/// As if the reader pressed it.
const POWER_BUTTON: Property = Property::new("com.lab126.powerd", "powerButton");
const STATE: Property = Property::new("com.lab126.powerd", "state");
const ACTIVE: &str = "active";
const WAKE: Property = Property::new("com.lab126.powerd", "wakeUp");

/// The strongest light, and the warmest.
pub const MOST_LIGHT: u8 = 24;

/// There when the reader has a code, which the system asks for before it tells that it
/// is awake.
const CODE: &str = "/var/local/system/userpasswdenabled";

/// Unverified: that a real empty battery gives `battLevelCrit`, as `powerd_test` does.
const POWER_EVENTS: &str = "goingToScreenSaver,readyToSuspend,outOfScreenSaver,charging,notCharging,PowerButtonHeld,battLevelCrit";
const NETWORK_EVENTS: &str = "cmStateChange,cmConnected,cmConnectionFailed,scanComplete";
/// How long a network has to let the device in: some never answer.
const JOINING: Duration = Duration::from_secs(40);
/// How long the radio has to turn, and from one time it is told to the next: it may not
/// listen while it starts.
const TURNING: Duration = Duration::from_secs(30);
const TOLD_AGAIN: Duration = Duration::from_secs(3);
/// An event of the Wi-Fi may be about the network that it leaves.
const SETTLING: Duration = Duration::from_secs(5);

/// The system takes away what it showed while it slept, and does not tell when it
/// has.
const WAKING: Duration = Duration::from_millis(1500);

/// Without its password in the log.
#[derive(Clone, PartialEq, Eq)]
struct Password(String);

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Order {
    Look,
    StayAwake,
    /// Asleep, for so many more seconds.
    GoOn(i32),
    Light(Light),
    Switch(Radio),
    Search,
    Join(String, Option<Password>),
    Forget(String),
    /// The Wi-Fi joined a network or was refused by one, which it does not tell.
    Settled {
        has_failed: bool,
    },
    /// Whether the network that the reader wants is joined is to be known.
    Judge,
    Sleep,
    Wake,
    Asleep,
    Awake,
    /// The application ends, once the others are done.
    Stop,
}

/// What the reader turns the radio to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Radio {
    Airplane,
    Off,
    On,
}

impl Radio {
    fn turn(self) {
        match self {
            Self::Airplane => {
                WIRELESS.set(0);
                keep_off(false);
            }
            Self::Off => {
                keep_off(true);
                WIRELESS.set(1);
            }
            Self::On => {
                keep_off(false);
                WIRELESS.set(1);
            }
        }
    }

    const fn is_at(self, network: Network) -> bool {
        match self {
            Self::Airplane => matches!(network, Network::Airplane),
            Self::Off => matches!(network, Network::Off),
            Self::On => matches!(network, Network::Away | Network::Connected),
        }
    }

    /// What is told until the system is there.
    const fn shown(self) -> Network {
        match self {
            Self::Airplane => Network::Airplane,
            Self::Off => Network::Off,
            Self::On => Network::Away,
        }
    }
}

fn keep_off(is_off: bool) {
    let wifi = Value::Number(is_off.into());
    KEPT_OFF.send(&Table::default().with("wifi", wifi));
}

/// The radio takes a moment to turn, and tells where it was until then.
#[derive(Debug, Clone, Copy)]
struct Turning {
    to: Radio,
    /// When it is given up. None until the system is told.
    end: Option<Instant>,
}

impl Turning {
    /// Whether what the system tells is to be told, and not what the reader wants.
    fn is_over(self, network: Network, now: Instant) -> bool {
        self.end
            .is_some_and(|end| self.to.is_at(network) || now >= end)
    }
}

#[derive(Debug, Clone)]
struct Known {
    status: Status,
    light: Light,
    turning: Option<Turning>,
}

/// The one that is asked and told.
pub struct System {
    orders: Sender<Order>,
    worker: Option<JoinHandle<()>>,
    known: Arc<Mutex<Known>>,
    pub bluetooth: Service,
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

/// Several points of a network may be heard, and some hide its name.
fn networks(tables: &[Table]) -> Vec<Found> {
    let mut networks: Vec<Found> = Vec::new();
    for table in tables {
        let Some(name) = table.text("essid") else {
            continue;
        };
        let signal = table.number("signal").unwrap_or(0);
        let most = table.number("signal_max").unwrap_or(1).max(1);
        // In thirds.
        let strength = ((3 * signal + most - 1) / most).clamp(1, 3);
        let found = Found {
            name: name.to_owned(),
            strength: u8::try_from(strength).unwrap_or(1),
            is_secured: table.is("secured"),
            is_known: table.is("known"),
            is_supported: table.is("supported") && !table.is("enterprise"),
        };
        match networks.iter_mut().find(|it| it.name == found.name) {
            Some(same) if same.strength >= found.strength => {}
            Some(same) => *same = found,
            None => networks.push(found),
        }
    }
    networks.sort_by_key(|it| (!it.is_known, Reverse(it.strength), it.name.to_lowercase()));
    networks
}

pub fn is_airplane() -> bool {
    WIRELESS.number() == Some(0)
}

fn status() -> Status {
    let network = if is_airplane() {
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
            .then(|| Some(NETWORK.tables().first()?.text("essid")?.to_owned()))
            .flatten(),
        wifi: if matches!(network, Network::Away | Network::Connected) {
            Wifi {
                found: networks(&NETWORKS.tables()),
                is_searching: SEARCHING.text().is_some_and(|it| it != "idle"),
                joining: None,
            }
        } else {
            Wifi::default()
        },
        bluetooth: None,
    }
}

/// Its command also sets the clock that goes on while the device is off.
pub fn set_time(time: Timestamp) {
    lipc::run("/usr/sbin/setdate", &[&time.as_second().to_string()]);
}

fn light() -> Light {
    let step = |property: Property| {
        let step = property.number()?;
        Some(u8::try_from(step).map_or(0, |step| step.min(MOST_LIGHT)))
    };
    Light {
        brightness: step(BRIGHTNESS),
        warmth: step(WARMTH),
    }
}

fn edit<T>(known: &Mutex<Known>, change: impl FnOnce(&mut Known) -> T) -> T {
    change(&mut known.lock().unwrap_or_else(PoisonError::into_inner))
}

/// Leaves out what a later order makes useless: a finger on a slider asks for more
/// than can be done, and the device may sleep again as it wakes.
fn needed(orders: &[Order]) -> VecDeque<Order> {
    let is_followed = |at: usize, by: &Order| {
        let same = |later: &Order| discriminant(later) == discriminant(by);
        orders[at + 1..].iter().any(same)
    };
    let orders = orders.iter().enumerate();
    let orders = orders.filter(|&(at, order)| match order {
        Order::Look | Order::StayAwake | Order::GoOn(_) | Order::Light(_) | Order::Switch(_) => {
            !is_followed(at, order)
        }
        Order::Awake => !is_followed(at, &Order::Asleep),
        Order::Search
        | Order::Join(..)
        | Order::Forget(_)
        | Order::Settled { .. }
        | Order::Judge
        | Order::Sleep
        | Order::Wake
        | Order::Asleep
        | Order::Stop => true,
    });
    orders.map(|(_, order)| order.clone()).collect()
}

/// Where the Wi-Fi is while the reader wants a network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Place {
    /// On another network.
    Elsewhere,
    /// About to join one.
    Between,
    Nowhere,
}

/// The network that the reader wants, until it is joined.
struct Attempt {
    name: String,
    /// Its profile is what the reader just gave, and of no use if it is refused.
    is_given: bool,
    end: Instant,
    /// The Wi-Fi settled somewhere: soon, it tells where.
    settled: Option<Instant>,
    has_failed: bool,
    is_refused: bool,
}

impl Attempt {
    fn new(name: String, is_given: bool, now: Instant) -> Self {
        Self {
            name,
            is_given,
            end: now + JOINING,
            settled: None,
            has_failed: false,
            is_refused: false,
        }
    }

    /// When it is to be judged.
    fn due(&self) -> Option<Instant> {
        let due = self.settled.map_or(self.end, |it| it.min(self.end));
        (!self.is_refused).then_some(due)
    }

    fn settle(&mut self, has_failed: bool, now: Instant) {
        self.settled = Some(now + SETTLING);
        self.has_failed |= has_failed;
    }

    /// Whether it is refused from now on. On no network, the Wi-Fi may only have left
    /// the last one.
    fn judge(&mut self, place: Place, now: Instant) -> bool {
        if self.due().is_none_or(|due| now < due) {
            return false;
        }
        self.settled = None;
        self.is_refused = match place {
            Place::Elsewhere => true,
            Place::Between => now >= self.end,
            Place::Nowhere => self.has_failed || now >= self.end,
        };
        self.is_refused
    }
}

struct Worker {
    ordered: Receiver<Order>,
    waiting: VecDeque<Order>,
    grip: Grip,
    cover: Cover,
    hold: Hold,
    /// Whether the system has the screen and the finger.
    is_lent: bool,
    /// The button that has it sleep would then wake it.
    is_asleep: bool,
    /// What the light was last set to: the reader may already want another.
    light: Light,
    attempt: Option<Attempt>,
    /// When the radio, which did not turn yet, is told again.
    again: Option<Instant>,
    /// The networks are to be searched once it has.
    is_search_due: bool,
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
            let due = self.attempt.as_ref().and_then(Attempt::due);
            let end = due.into_iter().chain(self.again).min();
            let order = match end {
                None => self.ordered.recv().ok()?,
                Some(end) => {
                    let left = end.saturating_duration_since(Instant::now());
                    match self.ordered.recv_timeout(left) {
                        Ok(order) => order,
                        Err(RecvTimeoutError::Timeout) => Order::Judge,
                        Err(RecvTimeoutError::Disconnected) => return None,
                    }
                }
            };
            self.waiting.push_back(order);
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
            let is_over = matches!(order, Order::Asleep | Order::Stop);
            self.waiting.push_back(order);
            if is_over {
                return false;
            }
        }
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Look => {
                self.look();
            }
            Order::StayAwake => STAY_AWAKE.set(1),
            Order::GoOn(seconds) => GO_ON.set(seconds),
            Order::Light(light) => {
                for (property, step, last) in [
                    (BRIGHTNESS, light.brightness, self.light.brightness),
                    (WARMTH, light.warmth, self.light.warmth),
                ] {
                    if let Some(step) = step.filter(|_| step != last) {
                        property.set(step.into());
                    }
                }
                self.light = light;
            }
            Order::Switch(radio) => {
                self.turn(radio);
                edit(&self.known, |known| {
                    // The reader may want another since.
                    if let Some(turning) = known.turning.as_mut().filter(|it| it.to == radio) {
                        turning.end = Some(Instant::now() + TURNING);
                    }
                });
                self.look();
            }
            Order::Search => {
                self.is_search_due = true;
                self.look();
            }
            Order::Join(name, password) => self.join(name, password),
            Order::Forget(name) => {
                self.attempt.take_if(|it| it.name == name);
                FORGET.set_text(&name);
                // It is not known any more once the networks are searched again.
                SEARCH.set_text("");
                self.look();
            }
            Order::Settled { has_failed } => {
                if let Some(attempt) = &mut self.attempt {
                    attempt.settle(has_failed, Instant::now());
                }
                self.look();
            }
            Order::Judge => self.judge(),
            Order::Sleep if self.is_asleep => {}
            Order::Sleep => POWER_BUTTON.set(1),
            Order::Wake => {
                if STATE.text().is_some_and(|state| state != ACTIVE) {
                    WAKE.set(1);
                }
            }
            Order::Asleep => {
                self.is_asleep = true;
                self.is_lent |= Path::new(CODE).exists();
                (self.tell)(Event::Asleep {
                    is_lent: self.is_lent,
                });
                if self.is_lent {
                    self.lend();
                }
            }
            Order::Awake => {
                self.is_asleep = false;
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
        cover::thaw();
    }

    /// False when it is to stay with the system after all.
    fn take_back(&mut self) -> bool {
        if !self.wait_for_waking() {
            return false;
        }
        self.hold.look();
        let laid = self.cover.freeze().and_then(|()| self.cover.lay_again());
        if let Err(error) = laid {
            warn!(%error, "the system may draw over the pages");
        }
        if let Err(error) = self.grip.take() {
            warn!(%error, "the system keeps the finger");
        }
        self.is_lent = false;
        true
    }

    fn join(&mut self, name: String, password: Option<Password>) {
        let known = networks(&NETWORKS.tables());
        let is_known = known.iter().any(|it| it.name == name && it.is_known);
        let is_given = password.is_some() || !is_known;
        if is_given {
            let text = |text: &str| Value::Text(text.to_owned());
            let profile = Table::default().with("essid", text(&name));
            let profile = match password {
                Some(Password(password)) => profile
                    .with("secured", text("yes"))
                    .with("psk", Value::Text(password)),
                None => profile.with("secured", text("no")),
            };
            // The password stays on the device.
            LEARN.send(&profile.with("store_nw_user_pref", Value::Number(0)));
        }
        JOIN.set_text(&name);
        self.attempt = Some(Attempt::new(name, is_given, Instant::now()));
        self.look();
    }

    fn judge(&mut self) {
        if self.again.is_some_and(|again| Instant::now() >= again) {
            let turning = edit(&self.known, |known| known.turning);
            if let Some(turning) = turning {
                self.turn(turning.to);
            }
        }
        let place = self.look();
        if let Some(attempt) = &mut self.attempt
            && attempt.judge(place, Instant::now())
        {
            if attempt.is_given {
                FORGET.set_text(&attempt.name);
                SEARCH.set_text("");
            }
            self.look();
        }
    }

    fn turn(&mut self, radio: Radio) {
        radio.turn();
        self.again = Some(Instant::now() + TOLD_AGAIN);
    }

    /// Tells where the Wi-Fi is, if not on the network that is wanted.
    fn look(&mut self) -> Place {
        let (mut status, light) = (status(), light());
        let is_between = CONNECTION.text().is_some_and(|it| it == "PENDING");
        // The reader may turn the radio at any time: what they want is not lost between
        // here and the end.
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        known.turning.take_if(|it| it.is_over(status.network, now));
        let mut is_search = false;
        if let Some(turning) = known.turning {
            status.network = turning.to.shown();
            status.network_name = None;
            status.wifi = Wifi::default();
        } else {
            self.again = None;
            is_search = mem::take(&mut self.is_search_due) && Radio::On.is_at(status.network);
            status.wifi.is_searching |= is_search;
        }
        self.attempt.take_if(|it| {
            let is_off = matches!(status.network, Network::Airplane | Network::Off);
            is_off || status.network_name.as_ref() == Some(&it.name)
        });
        status.wifi.joining = self.attempt.as_ref().map(|it| {
            let joining = if it.is_refused {
                Joining::Refused
            } else {
                Joining::UnderWay
            };
            (it.name.clone(), joining)
        });
        let place = if status.network_name.is_some() {
            Place::Elsewhere
        } else if is_between {
            Place::Between
        } else {
            Place::Nowhere
        };
        known.status = status;
        if known.light == self.light {
            known.light = light;
        }
        drop(known);
        self.light = light;
        if is_search {
            SEARCH.set_text("");
        }
        (self.tell)(Event::Status);
        place
    }
}

impl System {
    /// Lends it the screen and the finger while it sleeps, for a reader with a code.
    pub fn start(
        grip: Grip,
        cover: Cover,
        hold: Hold,
        programs: Option<&Path>,
        kept: Option<&Path>,
        tell: &Tell,
    ) -> io::Result<Self> {
        let first = Known {
            status: status(),
            light: light(),
            turning: None,
        };
        let light = first.light;
        let known = Arc::new(Mutex::new(first));
        let (orders, ordered) = mpsc::channel();
        let worker = Worker {
            ordered,
            waiting: VecDeque::new(),
            grip,
            cover,
            hold,
            is_lent: false,
            is_asleep: false,
            light,
            attempt: None,
            again: None,
            is_search_due: false,
            known: Arc::clone(&known),
            tell: Arc::clone(tell),
        };
        let worker = thread::Builder::new()
            .name("orders".to_owned())
            .spawn(move || worker.follow())?;
        let order = orders.clone();
        let tell_power = Arc::clone(tell);
        let bluetooth = Service::start(tell, programs, kept)?;
        let sleeper = bluetooth.sleeper();
        let power = lipc::watch("com.lab126.powerd", POWER_EVENTS, move |event| {
            let what = match event.map(|(name, _)| name) {
                Some("goingToScreenSaver") => {
                    sleeper.tell(false);
                    Order::Asleep
                }
                Some("PowerButtonHeld") => return tell_power(Event::Held),
                Some("battLevelCrit") => return tell_power(Event::Emptied),
                Some("readyToSuspend") => return tell_power(Event::Stopping),
                Some("outOfScreenSaver") => {
                    sleeper.tell(true);
                    Order::Awake
                }
                Some(_) => Order::Look,
                None => {
                    // Asleep, the system would not get the finger back.
                    return tell_power(Event::Quit);
                }
            };
            // The worker only ends with the application.
            order.send(what).ok();
        })?;
        let order = orders.clone();
        let network = lipc::watch("com.lab126.wifid", NETWORK_EVENTS, move |event| {
            let what = match event.map(|(name, _)| name) {
                Some("cmConnected") => Order::Settled { has_failed: false },
                Some("cmConnectionFailed") => Order::Settled { has_failed: true },
                Some(_) => Order::Look,
                None => {
                    // It also ends with the application.
                    if order.send(Order::Look).is_ok() {
                        warn!("the changes of the network are not told any more");
                    }
                    return;
                }
            };
            order.send(what).ok();
        })?;
        Ok(Self {
            orders,
            worker: Some(worker),
            known,
            bluetooth,
            _watches: [power, network],
        })
    }

    fn order(&self, order: Order) {
        if let Err(SendError(order)) = self.orders.send(order) {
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
        Status {
            bluetooth: self.bluetooth.known(),
            ..self.known().status
        }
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
        self.turn(if is_on { Radio::Airplane } else { Radio::On });
    }

    pub fn set_wifi(&self, is_on: bool) {
        self.turn(if is_on { Radio::On } else { Radio::Off });
    }

    pub fn set_bluetooth(&self, is_on: bool) {
        if is_on && self.known().status.network == Network::Airplane {
            self.turn(Radio::Off);
        }
        self.bluetooth.switch(is_on);
    }

    fn turn(&self, to: Radio) {
        edit(&self.known, |known| {
            known.status.network = to.shown();
            known.turning = Some(Turning { to, end: None });
        });
        self.order(Order::Switch(to));
    }

    pub fn search_networks(&self) {
        edit(&self.known, |known| known.status.wifi.is_searching = true);
        self.order(Order::Search);
    }

    pub fn join_network(&self, name: &str, password: Option<&str>) {
        let joining = Some((name.to_owned(), Joining::UnderWay));
        edit(&self.known, |known| known.status.wifi.joining = joining);
        let password = password.map(|it| Password(it.to_owned()));
        self.order(Order::Join(name.to_owned(), password));
    }

    pub fn forget_network(&self, name: &str) {
        self.order(Order::Forget(name.to_owned()));
    }

    pub fn sleep(&self) {
        self.order(Order::Sleep);
    }

    pub fn wake(&self) {
        self.order(Order::Wake);
    }

    pub fn stay_awake(&self) {
        self.order(Order::StayAwake);
    }

    pub fn put_off_stop(&self, time: Duration) {
        let seconds = i32::try_from(time.as_secs()).unwrap_or(i32::MAX);
        self.order(Order::GoOn(seconds));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn light(brightness: u8) -> Order {
        Order::Light(Light {
            brightness: Some(brightness),
            warmth: None,
        })
    }

    #[test]
    fn only_the_last_light_is_set() {
        let orders = [light(1), Order::Look, light(2), Order::Stop];
        assert_eq!(needed(&orders), [Order::Look, light(2), Order::Stop]);
        let orders = [Radio::Airplane, Radio::On].map(Order::Switch);
        assert_eq!(needed(&orders), [Order::Switch(Radio::On)]);
    }

    #[test]
    fn what_the_radio_was_is_not_told_while_it_turns() {
        let start = Instant::now();
        let mut turning = Turning {
            to: Radio::On,
            end: None,
        };
        // Not told yet, it may be on for the last time.
        assert!(!turning.is_over(Network::Away, start));
        turning.end = Some(start + TURNING);
        assert!(!turning.is_over(Network::Airplane, start));
        assert!(!turning.is_over(Network::Off, start));
        assert!(turning.is_over(Network::Connected, start));
        assert!(turning.is_over(Network::Off, start + TURNING));
    }

    #[test]
    fn a_network_is_told_once_and_those_that_are_known_first() {
        let table = |name: &str, known: &str, signal| {
            let text = |text: &str| Value::Text(text.to_owned());
            Table::default()
                .with("essid", text(name))
                .with("known", text(known))
                .with("supported", text("yes"))
                .with("signal", Value::Number(signal))
                .with("signal_max", Value::Number(5))
        };
        let tables = [
            table("", "no", 5),
            table("Harbour", "no", 1),
            table("Lantern", "no", 4),
            table("Harbour", "no", 5),
            table("Home", "yes", 0),
        ];
        let found = networks(&tables);
        let found: Vec<_> = found.iter().map(|it| (&*it.name, it.strength)).collect();
        assert_eq!(found, [("Home", 1), ("Harbour", 3), ("Lantern", 3)]);
    }

    #[test]
    fn a_network_is_refused_once_the_wifi_stays_elsewhere() {
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        let attempt = || Attempt::new("Harbour".to_owned(), true, start);

        // Told of the last network, then nothing until the end.
        let mut slow = attempt();
        slow.settle(false, after(1));
        assert!(!slow.judge(Place::Elsewhere, after(2)));
        assert_eq!(slow.due(), Some(after(6)));
        assert!(!slow.judge(Place::Nowhere, after(6)));
        assert_eq!(slow.due(), Some(after(40)));
        assert!(slow.judge(Place::Between, after(40)));
        assert_eq!(slow.due(), None);

        let mut elsewhere = attempt();
        elsewhere.settle(false, after(3));
        assert!(elsewhere.judge(Place::Elsewhere, after(8)));

        let mut wrong_password = attempt();
        wrong_password.settle(true, after(3));
        assert!(!wrong_password.judge(Place::Between, after(8)));
        wrong_password.settle(true, after(9));
        assert!(wrong_password.judge(Place::Nowhere, after(14)));
    }

    #[test]
    fn a_device_that_sleeps_again_was_not_awake() {
        let orders = [Order::Asleep, Order::Awake, Order::Asleep];
        assert_eq!(needed(&orders), [Order::Asleep, Order::Asleep]);
        let orders = [Order::Asleep, Order::Awake];
        assert_eq!(needed(&orders), orders);
    }
}
