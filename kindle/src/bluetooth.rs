//! The Bluetooth of the Kindle, through the service of its system that plays sounds on
//! headphones. It may take long to answer, or never do: it has a thread of its own.

mod kinds;
mod remotes;
mod told;
mod turners;
mod worker;

use std::io;
use std::path::Path;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::chime::Chime;
use crate::lipc::{self, Property, Table, Value, Watch};
use crate::system::is_airplane;
use crate::volume::{Keeper, Volume};
use bathynomos_paper::device::{Address, Bluetooth, Button, Event, Kind, Link, Tell};
use kinds::Kinds;
use remotes::{Remotes, Said};
use turners::Turners;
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
/// What the log tells of a failure.
const EXPLAINED: [&str; 4] = [
    "currentBTOperatingMode",
    "hasNeverPaired",
    "isAudibleAvailable",
    "isBtchRunning",
];

const EVENTS: &str = "BTstateChanged,Discover_Result,Discover_Complete,Bond_Result,Unbond_Result,\
                      Connect_Result,Disconnect_Result,btConfirmationEvent,BTavrcpCommand";
/// Whether it plays: the button of many headphones asks for the contrary.
const PLAYBACK: Property = Property::new(SERVICE, "BTplaybackData");
const PAUSED: i32 = 2;
const PLAYING: i32 = 3;
/// What the buttons of headphones ask for.
const BUTTONS: &str = "BTavrcpCommand";

/// How long Paper waits for it as it ends.
const LEAVING: Duration = Duration::from_secs(2);

struct Lipc {
    remotes: Remotes,
    turners: Turners,
    /// How much the log of the system held.
    marked: u64,
    volume: Keeper,
    /// Once the system follows it.
    step: Option<u8>,
}

impl Lipc {
    fn new(orders: &Sender<Told>, tell: &Tell, programs: Option<&Path>, volume: Keeper) -> Self {
        let said = orders.clone();
        let hear = move |it| {
            let told = match it {
                Said::Order(order) => Told::Order(order),
                Said::Lost(number) => Told::Lost(number),
            };
            said.send(told).ok();
        };
        let remotes = Remotes::new(programs, Arc::new(hear));
        let turners = Turners::default();
        if remotes.are_possible() {
            let changed = orders.clone();
            let change = move || {
                changed.send(Told::Order(Order::Buttons)).ok();
            };
            if let Err(error) = turners.watch(tell, change) {
                warn!(%error, "no page turner is heard");
            }
        }
        Self {
            remotes,
            turners,
            marked: told::length(),
            volume,
            step: None,
        }
    }
}

/// What the service tells of a button: the others that it knows are those of the volume,
/// which headphones have for themselves, and those that are held to move about.
fn pressed(about: &str) -> Option<Button> {
    match about.split_whitespace().next()? {
        "0" => Some(Button::Play),
        "1" | "2" => Some(Button::Pause),
        "3" => Some(Button::Next),
        "4" => Some(Button::Previous),
        _ => None,
    }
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
        self.remotes.search(is_on);
    }

    fn ask(&mut self, what: Ask, address: &Address, kind: Kind) {
        // The service pairs and forgets any of them.
        match (kind, what) {
            (Kind::PageTurner, Ask::Connect) => return self.remotes.connect(address),
            (Kind::PageTurner, Ask::Disconnect) => return self.remotes.disconnect(address),
            _ => {}
        }
        let property = match what {
            Ask::Pair => PAIR,
            Ask::Forget => FORGET,
            Ask::Connect => CONNECT,
            Ask::Disconnect => DISCONNECT,
        };
        property.set_text(&address.0);
    }

    fn known(&self) -> Vec<Kind> {
        Kinds::read().paired()
    }

    fn are_remotes_asleep(&self) -> bool {
        self.remotes.are_asleep()
    }

    fn wake_remotes(&mut self) {
        self.remotes.wake();
    }

    fn give_up_remotes(&mut self) -> bool {
        self.remotes.give_up()
    }

    fn confirm(&mut self) {
        CONFIRM.set(1);
    }

    fn lists(&self) -> Lists {
        let kinds = Kinds::read();
        let paired = listed(PAIRED, &kinds);
        let turners = paired.iter().filter(|it| {
            let name = it.name.as_deref();
            // Headphones may have a name that begins the same.
            matches!(it.kind, Kind::PageTurner | Kind::Other)
                && name.is_some_and(|name| self.turners.has(name))
        });
        let mut connected: Vec<_> = turners.cloned().collect();
        connected
            .iter_mut()
            .for_each(|it| it.kind = Kind::PageTurner);
        let others = listed(CONNECTED, &kinds).into_iter();
        connected.extend(others.filter(|it| it.kind != Kind::PageTurner));
        Lists {
            heard: listed(HEARD, &kinds),
            paired,
            connected,
        }
    }

    fn volume(&mut self) -> Option<u8> {
        // Only Paper changes it from then on, and the system may tell late what it was given.
        if self.step.is_none() {
            let system = u8::try_from(VOLUME.number()? / 10).ok()?;
            self.set_volume(self.volume.step(system));
        }
        self.step
    }

    fn set_volume(&mut self, step: u8) {
        self.step = Some(step);
        VOLUME.set(self.volume.set(step).into());
    }

    fn tell_playing(&mut self, is_playing: bool) {
        let state = if is_playing { PLAYING } else { PAUSED };
        // Both are needed, and only a screen would show where it is.
        let table = Table::default()
            .with("playbackState", Value::Number(state))
            .with("currentPosition", Value::Number(0));
        PLAYBACK.send(&table);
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
    /// The library of the remotes ended, by the number of its link.
    Lost(u32),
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
}

impl Shown {
    /// Tells whether this is something new.
    fn learn(&mut self, mut bluetooth: Option<Bluetooth>) -> bool {
        if let Some(bluetooth) = &mut bluetooth {
            // The reader is ahead of the service.
            bluetooth.volume = bluetooth.volume.map(|it| self.volume.unwrap_or(it));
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

fn follow(orders: &Receiver<Told>, btfd: Lipc, known: &Known, volume: &Volume, tell: &Tell) {
    let mut worker = Worker::new(btfd, Instant::now());
    let mut chime: Option<Chime> = None;
    loop {
        let is_new = lock(known).learn(worker.shown());
        if is_new {
            tell(Event::Status);
        }
        worker.explain();
        let next = [worker.next(), chime.as_ref().map(Chime::next)];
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
            Ok(Told::PlaySound) => match Chime::play(volume.gain()) {
                Ok(played) => chime = Some(played),
                Err(error) => {
                    warn!(%error, "no sound");
                    worker.fail("no sound");
                }
            },
            Ok(Told::Lost(number)) => {
                if worker.btfd().remotes.is_current(number) {
                    worker.obey(Order::Lost, Instant::now());
                }
            }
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
    }
    worker.leave();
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
    pub volume: Volume,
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
    /// `programs` is where what wakes the remotes can be put: without it, they sleep.
    /// `kept` is the directory of what goes from one start to the next.
    pub fn start(tell: &Tell, programs: Option<&Path>, kept: Option<&Path>) -> io::Result<Self> {
        let volume = Volume::default();
        let keeper = Keeper::new(volume.clone(), kept.map(|it| it.join("volume")));
        let known = Known::default();
        let (orders, ordered) = mpsc::channel();
        let told = orders.clone();
        let press = Arc::clone(tell);
        let watch = lipc::watch(SERVICE, EVENTS, move |event| match event {
            Some((BUTTONS, about)) => {
                info!(about, "a button of headphones");
                if let Some(button) = pressed(about) {
                    press(Event::Listen(button));
                }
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
        let (heard, programs) = (orders.clone(), programs.map(Path::to_owned));
        let heard_at = volume.clone();
        let worker = thread::Builder::new()
            .name("bluetooth".to_owned())
            .spawn(move || {
                let btfd = Lipc::new(&heard, &tell, programs.as_deref(), keeper);
                follow(&ordered, btfd, &shown, &heard_at, &tell);
            })?;
        Ok(Self {
            orders,
            worker,
            known,
            volume,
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

    pub fn tell_playing(&self, is_playing: bool) {
        self.tell(Told::Order(Order::Playing(is_playing)));
    }

    pub fn play_sound(&self) {
        self.tell(Told::PlaySound);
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
