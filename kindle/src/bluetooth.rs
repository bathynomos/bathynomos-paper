//! The Bluetooth of the Kindle, through the service of its system that plays sounds on
//! headphones. It may take long to answer, or never do: it has a thread of its own.

mod kinds;
mod told;
mod worker;

use std::io;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::chime::Chime;
use crate::lipc::{self, Property, Watch};
use crate::listening::Listening;
use crate::system::is_airplane;
use bathynomos_paper::device::{Address, Bluetooth, Event, Link, Tell};
use kinds::Kinds;
use worker::{Ask, Btfd, Listed, Lists, Order, Worker};

const SERVICE: &str = "com.lab126.btfd";
/// 0 when it is off.
const STATE: Property = Property::new(SERVICE, "BTstate");
/// Takes 1 or 0, then the use that it is turned on or off for. It is off once no use
/// wants it.
const SWITCH: Property = Property::new(SERVICE, "BTenable");
const SPOKEN_INTERFACE: &str = "1";
const AUDIOBOOKS: &str = "2";
/// The service refuses that use to a Kindle that has none.
const HAS_AUDIOBOOKS: Property = Property::new(SERVICE, "isAudibleAvailable");
const SEARCH: Property = Property::new(SERVICE, "DiscoverA2DP");
const HEARD: Property = Property::new(SERVICE, "ListDiscovered");
const PAIRED: Property = Property::new(SERVICE, "ListPaired");
const CONNECTED: Property = Property::new(SERVICE, "ListConnected");
/// These take an address.
const PAIR: Property = Property::new(SERVICE, "Bond");
const FORGET: Property = Property::new(SERVICE, "Unbond");
const CONNECT: Property = Property::new(SERVICE, "Connect");
const DISCONNECT: Property = Property::new(SERVICE, "Disconnect");
/// What some ask before they are paired.
const CONFIRM: Property = Property::new(SERVICE, "PairUserConfirmation");
/// Set by its step, and told in tens: 10 for the first. The system keeps it. Unverified:
/// that headphones follow it.
const VOLUME: Property = Property::new("com.lab126.audiomgrd", "speakerVolume");
pub const MOST_VOLUME: u8 = 8;
/// What the log tells of a failure.
const EXPLAINED: [&str; 4] = [
    "currentBTOperatingMode",
    "hasNeverPaired",
    "isAudibleAvailable",
    "isBtchRunning",
];

const EVENTS: &str = "BTstateChanged,Discover_Result,Discover_Complete,Bond_Result,Unbond_Result,\
                      Connect_Result,Disconnect_Result,btConfirmationEvent,BTavrcpCommand";
/// What the buttons of headphones ask for.
const BUTTONS: &str = "BTavrcpCommand";

/// How long Paper waits for it as it ends.
const LEAVING: Duration = Duration::from_secs(2);

struct Lipc {
    /// How much the log of the system held.
    marked: u64,
}

fn listed(list: Property, kinds: &Kinds) -> Vec<Listed> {
    let tables = list.tables();
    let listed = tables.iter().filter_map(|it| {
        let address = Address(it.text("bd_address")?.to_owned());
        Some(Listed {
            kind: kinds.of(&address),
            address,
            name: it.text("bd_name").map(str::to_owned),
        })
    });
    listed.collect()
}

impl Btfd for Lipc {
    fn is_on(&self) -> Option<bool> {
        STATE.number().map(|it| it != 0)
    }

    fn is_airplane(&self) -> bool {
        is_airplane()
    }

    /// The spoken interface has every firmware turn it on, if audiobooks did not.
    fn turn(&mut self, is_on: bool, is_first: bool) {
        if is_on {
            let has_audiobooks = is_first && HAS_AUDIOBOOKS.number() == Some(1);
            info!(has_audiobooks, "Bluetooth: the service is told");
            let used = if has_audiobooks {
                AUDIOBOOKS
            } else {
                SPOKEN_INTERFACE
            };
            SWITCH.set_text(&format!("1:{used}"));
        } else {
            for used in [SPOKEN_INTERFACE, AUDIOBOOKS] {
                SWITCH.set_text(&format!("0:{used}"));
            }
        }
    }

    fn search(&mut self, is_on: bool) {
        SEARCH.set(i32::from(is_on));
    }

    fn ask(&mut self, what: Ask, address: &Address) {
        let property = match what {
            Ask::Pair => PAIR,
            Ask::Forget => FORGET,
            Ask::Connect => CONNECT,
            Ask::Disconnect => DISCONNECT,
        };
        property.set_text(&address.0);
    }

    fn confirm(&mut self) {
        CONFIRM.set(1);
    }

    fn lists(&self) -> Lists {
        let kinds = Kinds::read();
        Lists {
            heard: listed(HEARD, &kinds),
            paired: listed(PAIRED, &kinds),
            connected: listed(CONNECTED, &kinds),
        }
    }

    fn volume(&self) -> Option<u8> {
        let told = VOLUME.number()?;
        let step = u8::try_from(told / 10).ok()?;
        Some(step.clamp(1, MOST_VOLUME))
    }

    fn set_volume(&mut self, step: u8) {
        VOLUME.set(step.into());
    }

    fn mark(&mut self) {
        self.marked = told::length();
    }

    fn explain(&self, names: &[String]) {
        let state = STATE.number();
        info!(state, "Bluetooth");
        // Each takes long where the service does not answer.
        for name in EXPLAINED.iter().filter(|_| state.is_some()) {
            info!(
                name,
                value = Property::new(SERVICE, name).number(),
                "Bluetooth"
            );
        }
        match told::since(self.marked, names) {
            Ok(lines) => {
                for line in lines {
                    info!("the system: {line}");
                }
            }
            Err(error) => warn!(%error, "the log of the system cannot be read"),
        }
    }
}

enum Told {
    Order(Order),
    /// The one that is wanted now.
    Volume,
    PlaySound,
    /// Starts or ends an hour of sound.
    Listen(bool),
    /// The events of the service do not come any more.
    Unheard,
    Stop,
}

/// What the reader sees of it.
#[derive(Default)]
struct Shown {
    bluetooth: Option<Bluetooth>,
    /// The last volume that the reader set, until the service is told.
    volume: Option<u8>,
    is_listening: bool,
}

impl Shown {
    /// Tells whether this is something new.
    fn learn(&mut self, mut bluetooth: Option<Bluetooth>) -> bool {
        if let Some(bluetooth) = &mut bluetooth {
            // The reader is ahead of the service.
            bluetooth.volume = bluetooth.volume.map(|it| self.volume.unwrap_or(it));
            bluetooth.is_listening = self.is_listening;
        }
        let is_new = self.bluetooth != bluetooth;
        self.bluetooth = bluetooth;
        is_new
    }

    fn want(&mut self, volume: u8) {
        self.volume = Some(volume);
        if let Some(bluetooth) = &mut self.bluetooth {
            bluetooth.volume = bluetooth.volume.map(|_| volume);
        }
    }
}

type Known = Arc<Mutex<Shown>>;

fn lock(known: &Known) -> MutexGuard<'_, Shown> {
    known.lock().unwrap_or_else(PoisonError::into_inner)
}

fn follow(orders: &Receiver<Told>, known: &Known, tell: &Tell) {
    let mut worker = Worker::new(
        Lipc {
            marked: told::length(),
        },
        Instant::now(),
    );
    let mut chime: Option<Chime> = None;
    let mut listening: Option<Listening> = None;
    loop {
        let is_new = {
            let mut known = lock(known);
            known.is_listening = listening.is_some();
            known.learn(worker.shown())
        };
        if is_new {
            tell(Event::Status);
        }
        worker.explain();
        let next = [
            worker.next(),
            chime.as_ref().map(Chime::next),
            listening.as_ref().map(Listening::next),
        ];
        let told = match next.into_iter().flatten().min() {
            None => orders.recv().map_err(RecvTimeoutError::from),
            Some(next) => orders.recv_timeout(next.saturating_duration_since(Instant::now())),
        };
        match told {
            Ok(Told::Order(order)) => worker.obey(order, Instant::now()),
            Ok(Told::Volume) => {
                // None is left where a later one was told already.
                let volume = lock(known).volume.take();
                if let Some(volume) = volume {
                    worker.obey(Order::Volume(volume), Instant::now());
                }
            }
            Ok(Told::PlaySound) if chime.is_some() => {}
            Ok(Told::PlaySound) => match Chime::play() {
                Ok(played) => chime = Some(played),
                Err(error) => {
                    warn!(%error, "no sound");
                    worker.fail("no sound");
                }
            },
            Ok(Told::Listen(false)) => listening = None,
            Ok(Told::Listen(true)) if listening.is_some() => {}
            Ok(Told::Listen(true)) => match Listening::start() {
                Ok(started) => listening = Some(started),
                Err(error) => {
                    warn!(%error, "no sound");
                    worker.fail("no sound");
                }
            },
            Ok(Told::Unheard) => warn!("Bluetooth is not heard any more"),
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Told::Stop) | Err(RecvTimeoutError::Disconnected) => break,
        }
        worker.pass(Instant::now());
        if let Some(end) = chime.as_mut().and_then(Chime::end) {
            chime = None;
            match end {
                Ok(()) => info!("a sound was played"),
                Err(error) => {
                    warn!(%error, "no sound");
                    worker.fail("no sound");
                }
            }
        }
        let is_due = |it: &Listening| it.next() <= Instant::now();
        if listening.as_ref().is_some_and(is_due) && !worker.is_heard() {
            // A service that did not answer looks as if nothing was connected.
            worker.look();
            if !worker.is_heard() {
                info!("nothing is connected any more");
                listening = None;
            }
        }
        if let Some(end) = listening.as_mut().and_then(Listening::end) {
            listening = None;
            match end {
                Ok(()) => info!("listening went on to its end"),
                Err(error) => {
                    warn!(%error, "listening was cut");
                    worker.fail("listening was cut");
                }
            }
        }
    }
    worker.stop();
}

/// Tells it that the device sleeps, and that it is awake.
#[derive(Clone)]
pub struct Sleeper(Sender<Told>);

impl Sleeper {
    pub fn tell(&self, is_awake: bool) {
        let order = if is_awake {
            Order::Awake
        } else {
            Order::Asleep
        };
        // The worker only ends with the application.
        self.0.send(Told::Order(order)).ok();
    }
}

pub struct Service {
    orders: Sender<Told>,
    worker: JoinHandle<()>,
    known: Known,
    _watch: Watch,
}

impl Drop for Service {
    fn drop(&mut self) {
        self.tell(Told::Stop);
        // The service may never answer.
        let end = Instant::now() + LEAVING;
        while !self.worker.is_finished() {
            if Instant::now() >= end {
                warn!("Bluetooth does not end");
                break;
            }
            thread::sleep(Duration::from_millis(20));
        }
    }
}

impl Service {
    pub fn start(tell: &Tell) -> io::Result<Self> {
        let known = Known::default();
        let (orders, ordered) = mpsc::channel();
        let told = orders.clone();
        let watch = lipc::watch(SERVICE, EVENTS, move |event| match event {
            Some((BUTTONS, about)) => {
                info!(
                    about = told::without_addresses(about),
                    "a button of headphones"
                );
            }
            // A name may hold what looks like a line.
            Some((name, about)) if EVENTS.split(',').any(|it| it == name) => {
                let order = Order::Told(name.to_owned(), about.to_owned());
                told.send(Told::Order(order)).ok();
            }
            Some(_) => {}
            // It also ends with Paper, when nobody is left to be told.
            None => {
                told.send(Told::Unheard).ok();
            }
        })?;
        let (shown, tell) = (Arc::clone(&known), Arc::clone(tell));
        let worker = thread::Builder::new()
            .name("bluetooth".to_owned())
            .spawn(move || follow(&ordered, &shown, &tell))?;
        Ok(Self {
            orders,
            worker,
            known,
            _watch: watch,
        })
    }

    pub fn sleeper(&self) -> Sleeper {
        Sleeper(self.orders.clone())
    }

    fn tell(&self, told: Told) {
        if self.orders.send(told).is_err() {
            warn!("Bluetooth is not told any more");
        }
    }

    /// Shows what the reader asks for until it is there.
    fn show(&self, change: impl FnOnce(&mut Bluetooth)) {
        if let Some(known) = lock(&self.known).bluetooth.as_mut() {
            change(known);
        }
    }

    pub fn known(&self) -> Option<Bluetooth> {
        lock(&self.known).bluetooth.clone()
    }

    pub fn switch(&self, is_on: bool) {
        self.show(|known| {
            *known = Bluetooth {
                is_on,
                is_searching: is_on,
                ..Bluetooth::default()
            };
        });
        self.tell(Told::Order(Order::Switch(is_on)));
    }

    pub fn search(&self) {
        self.show(|known| known.is_searching = true);
        self.tell(Told::Order(Order::Search));
    }

    pub fn connect(&self, address: &Address) {
        self.show(|known| {
            let mut found = known.found.iter_mut();
            if let Some(wanted) = found.find(|it| it.address == *address) {
                wanted.link = Link::UnderWay;
            }
        });
        self.tell(Told::Order(Order::Connect(address.clone())));
    }

    pub fn disconnect(&self, address: &Address) {
        self.tell(Told::Order(Order::Disconnect(address.clone())));
    }

    pub fn forget(&self, address: &Address) {
        self.tell(Told::Order(Order::Forget(address.clone())));
    }

    pub fn set_volume(&self, step: u8) {
        lock(&self.known).want(step);
        self.tell(Told::Volume);
    }

    pub fn play_sound(&self) {
        self.tell(Told::PlaySound);
    }

    pub fn listen(&self, is_on: bool) {
        self.show(|known| known.is_listening = is_on);
        self.tell(Told::Listen(is_on));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_that_is_set_is_not_taken_back_by_an_earlier_one() {
        let heard = |volume| {
            Some(Bluetooth {
                is_on: true,
                volume,
                ..Bluetooth::default()
            })
        };
        let mut shown = Shown::default();
        assert!(shown.learn(heard(Some(4))));
        shown.want(5);
        // The service is told of the first while the reader goes on.
        assert_eq!(shown.volume.take(), Some(5));
        shown.want(6);
        assert!(!shown.learn(heard(Some(5))));
        assert_eq!(shown.bluetooth, heard(Some(6)));
        assert_eq!(shown.volume.take(), Some(6));
        assert!(!shown.learn(heard(Some(6))));
        // Nothing is connected any more.
        shown.want(7);
        assert!(shown.learn(heard(None)));
        assert_eq!(shown.bluetooth, heard(None));
    }
}
