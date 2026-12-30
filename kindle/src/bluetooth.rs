//! The Bluetooth of the Kindle, through the service of its system that plays sounds on
//! headphones. It may take long to answer, or never do: it has a thread of its own.
//! Unverified: all that needs a radio, which the emulator has not.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{self, Read as _, Seek as _, SeekFrom};
use std::mem;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::chime;
use crate::lipc::{self, Property, Table, Watch};
use bathynomos_paper::device::{Address, Bluetooth, Event, Link, Nearby, Tell};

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
/// What some ask before they are paired. The reader chose the one that asks.
const CONFIRM: Property = Property::new(SERVICE, "PairUserConfirmation");

const EVENTS: &str = "BTstateChanged,Discover_Result,Discover_Complete,Bond_Result,Unbond_Result,\
                      Connect_Result,Disconnect_Result,btConfirmationEvent";

/// The service starts with the device, as Paper does.
const STARTING: Duration = Duration::from_secs(120);
const LOOKED_AGAIN: Duration = Duration::from_secs(5);
/// How long it has to turn on or off, and from one time it is told to the next: told too
/// soon, it starts from the beginning.
const TURNING: Duration = Duration::from_secs(40);
const TOLD_AGAIN: Duration = Duration::from_secs(20);
/// Each search takes about ten seconds: the reader may still have to make their
/// headphones heard.
const SEARCHES: u8 = 4;
const SEARCHING: Duration = Duration::from_secs(20);
/// How long each step of a connection has.
const STEP: Duration = Duration::from_secs(30);
/// The system turns it off as it sleeps, and may turn it on again by itself.
const WAKING: Duration = Duration::from_secs(5);

/// How long Paper waits for it as it ends.
const LEAVING: Duration = Duration::from_secs(2);

const PLAYER: &str = "mplay";
const CHIME: &str = "/tmp/bathynomos-paper-chime.wav";
const PLAYING: Duration = Duration::from_secs(20);

const LOG: &str = "/var/log/messages";
const LOG_END: u64 = 64 * 1024;
const LOG_LINES: usize = 60;
/// Those that take part in it, and what one of them tells of each order.
const PROGRAMS: [&str; 4] = ["acsbtfd", "btmanagerd", "audiomgrd", "mplay"];
const NOISE: &str = "Dispatching";

#[derive(Debug)]
enum Order {
    Switch(bool),
    Search,
    Connect(Address),
    Disconnect(Address),
    Forget(Address),
    PlaySound,
    Asleep,
    Awake,
    /// What the service tells.
    Told(String, String),
    Stop,
}

/// What is left to do before the reader hears it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    EndSearch,
    Leave(Address),
    Pair,
    Connect,
}

#[derive(Debug)]
struct Attempt {
    address: Address,
    steps: VecDeque<Step>,
}

impl Attempt {
    /// The service does one thing at a time, and has one connected.
    fn new(address: Address, is_paired: bool, known: &Bluetooth) -> Self {
        let mut steps = VecDeque::new();
        if known.is_searching {
            steps.push_back(Step::EndSearch);
        }
        let other = known.connected().filter(|it| it.address != address);
        steps.extend(other.map(|it| Step::Leave(it.address.clone())));
        if !is_paired {
            steps.push_back(Step::Pair);
        }
        steps.push_back(Step::Connect);
        Self { address, steps }
    }

    /// Whether this ends the step under way, and how.
    fn hear(&self, name: &str, about: &str) -> Option<Result<(), i32>> {
        let is_about = |address: &Address| about.contains(&address.0);
        let is_told = match self.steps.front()? {
            Step::EndSearch => name == "Discover_Complete",
            Step::Leave(other) => name == "Disconnect_Result" && is_about(other),
            Step::Pair => name == "Bond_Result" && is_about(&self.address),
            Step::Connect => name == "Connect_Result" && is_about(&self.address),
        };
        is_told.then(|| match result(about) {
            0 => Ok(()),
            code => Err(code),
        })
    }
}

/// Zero when all went well, or where none is told.
fn result(about: &str) -> i32 {
    let first = about.split_whitespace().next();
    first.and_then(|it| it.parse().ok()).unwrap_or(0)
}

/// What the service lists: each stays where the reader saw it, and those that the device
/// knows come first until then.
fn merge(seen: &[Nearby], heard: &[Table], paired: &[Table], connected: &[Table]) -> Vec<Nearby> {
    let mut found: Vec<Nearby> = Vec::new();
    for (tables, link) in [
        (connected, Link::Connected),
        (paired, Link::Known),
        (heard, Link::Heard),
    ] {
        for table in tables {
            let Some(address) = table.text("bd_address") else {
                continue;
            };
            if found.iter().any(|it| it.address.0 == address) {
                continue;
            }
            // One without a name cannot be told from the others.
            if let Some(name) = table.text("bd_name") {
                found.push(Nearby {
                    address: Address(address.to_owned()),
                    name: name.to_owned(),
                    link,
                });
            }
        }
    }
    let place = |it: &Nearby| seen.iter().position(|seen| seen.address == it.address);
    found.sort_by_key(|it| place(it).unwrap_or(usize::MAX));
    found
}

fn is_in(list: Property, address: &Address) -> bool {
    let tables = list.tables();
    let mut addresses = tables.iter().map(|it| it.text("bd_address"));
    addresses.any(|it| it == Some(&address.0))
}

/// The lines of the system about Bluetooth, without what would tell whose it is.
fn lines_about(log: &str, names: &[&str]) -> Vec<String> {
    let is_private = |line: &str| {
        line.to_lowercase().contains("name") || names.iter().any(|it| line.contains(it))
    };
    // Its time, then the program that wrote it.
    let is_about = |line: &&str| {
        let program = line.split_whitespace().nth(1).unwrap_or_default();
        PROGRAMS.iter().any(|it| program.starts_with(it)) && !line.contains(NOISE)
    };
    let lines = log.lines().rev().filter(is_about);
    let lines = lines.filter(|line| !is_private(line)).take(LOG_LINES);
    let mut lines: Vec<_> = lines.map(without_addresses).collect();
    lines.reverse();
    lines
}

fn without_addresses(line: &str) -> String {
    let is_part = |it: char| it.is_ascii_hexdigit() || it == ':';
    let mut told = String::new();
    let mut rest = line;
    while let Some(start) = rest.find(is_part) {
        let (before, from) = rest.split_at(start);
        let end = from.find(|it| !is_part(it)).unwrap_or(from.len());
        let (run, after) = from.split_at(end);
        told.push_str(before);
        told.push_str(if run.matches(':').count() >= 5 {
            "(address)"
        } else {
            run
        });
        rest = after;
    }
    told.push_str(rest);
    told
}

struct Worker {
    ordered: Receiver<Order>,
    attempt: Option<Attempt>,
    /// The last that could not be connected, until the reader tries again.
    refused: Option<Address>,
    /// How many searches are still to follow the one under way.
    searches: u8,
    turning: Option<Turning>,
    /// Whether it was on when the device went to sleep.
    is_to_return: bool,
    /// When something is to be done without an order.
    due: Option<Instant>,
    /// Until when the service is waited for.
    starting: Option<Instant>,
    player: Option<JoinHandle<()>>,
    known: Arc<Mutex<Option<Bluetooth>>>,
    tell: Tell,
}

#[derive(Debug, Clone, Copy)]
struct Turning {
    is_on: bool,
    end: Instant,
}

impl Worker {
    fn follow(mut self) {
        self.look();
        loop {
            let order = match self.due {
                None => self.ordered.recv().ok(),
                Some(due) => {
                    let left = due.saturating_duration_since(Instant::now());
                    match self.ordered.recv_timeout(left) {
                        Ok(order) => Some(order),
                        Err(RecvTimeoutError::Timeout) => {
                            self.due = None;
                            self.go_on();
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => None,
                    }
                }
            };
            match order {
                None | Some(Order::Stop) => break,
                Some(order) => self.obey(order),
            }
        }
        if self.edit(|known| known.is_searching) == Some(true) {
            SEARCH.set(0);
        }
    }

    fn known(&self) -> Bluetooth {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone().unwrap_or_default()
    }

    /// Nothing where the device has none.
    fn edit<T>(&self, change: impl FnOnce(&mut Bluetooth) -> T) -> Option<T> {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.as_mut().map(change)
    }

    fn wait(&mut self, time: Duration) {
        self.due = Some(Instant::now() + time);
    }

    fn obey(&mut self, order: Order) {
        match order {
            Order::Switch(is_on) => self.switch(is_on),
            Order::Search => self.search(),
            Order::Connect(address) => self.connect(address),
            Order::Disconnect(address) => {
                info!("Bluetooth: a disconnection");
                DISCONNECT.set_text(&address.0);
            }
            Order::Forget(address) => {
                info!("Bluetooth: one is forgotten");
                self.attempt.take_if(|it| it.address == address);
                FORGET.set_text(&address.0);
            }
            Order::PlaySound => self.play(),
            Order::Asleep => {
                self.is_to_return = self.known().is_on;
                self.searches = 0;
            }
            Order::Awake => self.wait(WAKING),
            Order::Told(name, about) => self.hear(&name, &about),
            Order::Stop => {}
        }
    }

    /// What was waited for did not come.
    fn go_on(&mut self) {
        if let Some(turning) = self.turning {
            self.turn(turning);
        } else if self.attempt.is_some() {
            warn!("Bluetooth: no answer");
            self.end_step(false);
        } else if self.known().is_searching {
            // Its end was not told.
            self.search_again();
        } else {
            self.look();
            if mem::take(&mut self.is_to_return) && !self.known().is_on {
                info!("Bluetooth: it did not come back with the device");
                self.switch(true);
            }
        }
    }

    fn hear(&mut self, name: &str, about: &str) {
        info!(name, result = result(about), "Bluetooth");
        let step = self.attempt.as_ref().and_then(|it| it.hear(name, about));
        match name {
            "btConfirmationEvent" if self.attempt.is_some() => CONFIRM.set(1),
            "BTstateChanged" => match self.turning {
                Some(turning) => self.turn(turning),
                None if result(about) == 0 => self.drop_all(),
                None => {}
            },
            _ => {}
        }
        self.look();
        match step {
            Some(Ok(())) => self.end_step(true),
            Some(Err(_)) => self.end_step(false),
            None if name == "Discover_Complete" && self.attempt.is_none() => self.search_again(),
            None => {}
        }
    }

    /// It was turned off: nothing is under way any more.
    fn drop_all(&mut self) {
        self.attempt = None;
        self.searches = 0;
        self.due = None;
        self.edit(|known| known.is_searching = false);
    }

    fn switch(&mut self, is_on: bool) {
        info!(is_on, "Bluetooth is turned");
        if !is_on {
            if self.known().is_searching {
                SEARCH.set(0);
            }
            if let Some(connected) = self.known().connected() {
                DISCONNECT.set_text(&connected.address.0);
            }
            self.is_to_return = false;
        }
        self.drop_all();
        let turning = Turning {
            is_on,
            end: Instant::now() + TURNING,
        };
        self.turning = Some(turning);
        // The first search follows, unless one that is known comes back.
        self.edit(|known| known.is_searching = is_on);
        self.ask_for(is_on, true);
        self.turn(turning);
    }

    /// The spoken interface has every firmware turn it on, if audiobooks did not.
    fn ask_for(&mut self, is_on: bool, is_first: bool) {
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
        self.wait(TOLD_AGAIN);
    }

    /// Whether it is where the reader wants it.
    fn turn(&mut self, turning: Turning) {
        let is_there = STATE.number().is_some_and(|it| (it != 0) == turning.is_on);
        let is_late = Instant::now() >= turning.end;
        if !is_there && !is_late {
            if self.due.is_none() {
                self.ask_for(turning.is_on, false);
            }
            return;
        }
        self.turning = None;
        self.due = None;
        if !is_there {
            self.explain("it did not turn");
            // Late, it would come with nobody waiting for it.
            if turning.is_on {
                self.ask_for(false, true);
            }
        }
        self.edit(|known| {
            known.has_failed = !is_there && turning.is_on;
            known.is_searching = false;
        });
        self.look();
        // One that the device knows comes back by itself.
        let known = self.known();
        if is_there && turning.is_on && known.found.is_empty() {
            self.search();
        }
    }

    fn search(&mut self) {
        if !self.known().is_on || self.attempt.is_some() {
            self.edit(|known| known.is_searching = false);
            self.tell_all();
            return;
        }
        self.searches = SEARCHES;
        self.refused = None;
        self.search_again();
    }

    fn search_again(&mut self) {
        let is_over = self.searches == 0;
        self.edit(|known| known.is_searching = !is_over);
        if is_over {
            self.due = None;
            let heard = self.known().found.len();
            info!(heard, "Bluetooth: the search is over");
        } else {
            self.searches -= 1;
            SEARCH.set(1);
            self.wait(SEARCHING);
        }
        self.tell_all();
    }

    fn connect(&mut self, address: Address) {
        if !self.known().is_on {
            return;
        }
        let is_paired = is_in(PAIRED, &address);
        let attempt = Attempt::new(address, is_paired, &self.known());
        info!(steps = ?attempt.steps, "Bluetooth: a connection");
        self.refused = None;
        self.searches = 0;
        self.attempt = Some(attempt);
        self.start_step();
    }

    fn start_step(&mut self) {
        let Some(attempt) = &self.attempt else {
            return;
        };
        match attempt.steps.front() {
            Some(Step::EndSearch) => SEARCH.set(0),
            Some(Step::Leave(other)) => DISCONNECT.set_text(&other.0),
            Some(Step::Pair) => PAIR.set_text(&attempt.address.0),
            Some(Step::Connect) => CONNECT.set_text(&attempt.address.0),
            None => self.attempt = None,
        }
        self.due = None;
        if self.attempt.is_some() {
            self.wait(STEP);
        }
        self.look();
    }

    fn end_step(&mut self, is_done: bool) {
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        let step = attempt.steps.pop_front();
        info!(?step, is_done, "Bluetooth: a step ends");
        // It may have come by itself in the meantime.
        if is_in(CONNECTED, &attempt.address) {
            attempt.steps.clear();
        } else if !is_done && matches!(step, Some(Step::Pair | Step::Connect)) {
            self.refused = self.attempt.take().map(|it| it.address);
            self.due = None;
            self.look();
            self.explain("no connection");
            return;
        }
        if matches!(step, Some(Step::EndSearch)) {
            self.edit(|known| known.is_searching = false);
        }
        self.start_step();
    }

    /// Asks the service what it knows.
    fn look(&mut self) {
        let Some(state) = STATE.number() else {
            let now = Instant::now();
            let end = *self.starting.get_or_insert(now + STARTING);
            if now < end {
                self.wait(LOOKED_AGAIN);
            }
            return;
        };
        let is_on = match self.turning {
            Some(turning) => turning.is_on,
            None => state != 0,
        };
        let seen = self.known();
        let mut found = Vec::new();
        if state != 0 {
            let (paired, connected) = (PAIRED.tables(), CONNECTED.tables());
            found = merge(&seen.found, &HEARD.tables(), &paired, &connected);
        }
        for it in &mut found {
            if self
                .attempt
                .as_ref()
                .is_some_and(|attempt| attempt.address == it.address)
            {
                it.link = Link::UnderWay;
            } else if it.link != Link::Connected && self.refused.as_ref() == Some(&it.address) {
                it.link = Link::Refused;
            }
        }
        let known = Bluetooth {
            is_on,
            has_failed: seen.has_failed && !is_on,
            is_searching: seen.is_searching && is_on,
            found,
        };
        *self.known.lock().unwrap_or_else(PoisonError::into_inner) = Some(known);
        self.tell_all();
    }

    fn tell_all(&self) {
        (self.tell)(Event::Status);
    }

    fn play(&mut self) {
        if self.player.as_ref().is_some_and(|it| !it.is_finished()) {
            return;
        }
        let known = self.known();
        let player = thread::Builder::new().name("sound".to_owned());
        let player = player.spawn(move || match play() {
            Ok(()) => info!("a sound was played"),
            Err(error) => {
                warn!(%error, "no sound");
                explain(&known);
            }
        });
        match player {
            Ok(player) => self.player = Some(player),
            Err(error) => warn!(%error, "no sound"),
        }
    }

    /// Has the log tell what the service says of it.
    fn explain(&self, what: &str) {
        warn!("Bluetooth: {what}");
        explain(&self.known());
    }
}

fn explain(known: &Bluetooth) {
    for name in [
        "BTstate",
        "currentBTOperatingMode",
        "hasNeverPaired",
        "isAudibleAvailable",
        "isBtchRunning",
    ] {
        info!(name, value = ?Property::new(SERVICE, name).number(), "Bluetooth");
    }
    let names: Vec<_> = known.found.iter().map(|it| &*it.name).collect();
    match end_of_log() {
        Ok(log) => {
            for line in lines_about(&log, &names) {
                info!("the system: {line}");
            }
        }
        Err(error) => warn!(%error, "the log of the system cannot be read"),
    }
}

fn end_of_log() -> io::Result<String> {
    let mut file = File::open(LOG)?;
    let length = file.metadata()?.len();
    file.seek(SeekFrom::Start(length.saturating_sub(LOG_END)))?;
    let mut end = Vec::new();
    file.take(LOG_END).read_to_end(&mut end)?;
    Ok(String::from_utf8_lossy(&end).into_owned())
}

fn play() -> io::Result<()> {
    fs::write(CHIME, chime::wave())?;
    let mut player = Command::new(PLAYER)
        .arg(CHIME)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let end = Instant::now() + PLAYING;
    let status = loop {
        if let Some(status) = player.try_wait()? {
            break status;
        }
        if Instant::now() >= end {
            player.kill()?;
            player.wait()?;
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(100));
    };
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(status.to_string()))
    }
}

/// Tells it that the device sleeps, and that it is awake.
#[derive(Clone)]
pub struct Sleeper(Sender<Order>);

impl Sleeper {
    pub fn tell(&self, is_awake: bool) {
        let order = if is_awake {
            Order::Awake
        } else {
            Order::Asleep
        };
        // The worker only ends with the application.
        self.0.send(order).ok();
    }
}

pub struct Service {
    orders: Sender<Order>,
    worker: JoinHandle<()>,
    known: Arc<Mutex<Option<Bluetooth>>>,
    _watch: Watch,
}

impl Drop for Service {
    fn drop(&mut self) {
        self.order(Order::Stop);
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
        let known = Arc::new(Mutex::new(None));
        let (orders, ordered) = mpsc::channel();
        let told = orders.clone();
        let watch = lipc::watch(SERVICE, EVENTS, move |event| {
            if let Some((name, about)) = event {
                let order = Order::Told(name.to_owned(), about.to_owned());
                told.send(order).ok();
            }
        })?;
        let worker = Worker {
            ordered,
            attempt: None,
            refused: None,
            searches: 0,
            turning: None,
            is_to_return: false,
            due: None,
            starting: None,
            player: None,
            known: Arc::clone(&known),
            tell: Arc::clone(tell),
        };
        let worker = thread::Builder::new()
            .name("bluetooth".to_owned())
            .spawn(move || worker.follow())?;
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

    fn order(&self, order: Order) {
        if self.orders.send(order).is_err() {
            warn!("Bluetooth is not told any more");
        }
    }

    /// Shows what the reader asks for until it is there.
    fn show(&self, change: impl FnOnce(&mut Bluetooth)) {
        let mut known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(known) = known.as_mut() {
            change(known);
        }
    }

    pub fn known(&self) -> Option<Bluetooth> {
        let known = self.known.lock().unwrap_or_else(PoisonError::into_inner);
        known.clone()
    }

    pub fn switch(&self, is_on: bool) {
        self.show(|known| {
            *known = Bluetooth {
                is_on,
                is_searching: is_on,
                ..Bluetooth::default()
            };
        });
        self.order(Order::Switch(is_on));
    }

    pub fn search(&self) {
        self.show(|known| known.is_searching = true);
        self.order(Order::Search);
    }

    pub fn connect(&self, address: &Address) {
        self.show(|known| {
            let mut found = known.found.iter_mut();
            if let Some(wanted) = found.find(|it| it.address == *address) {
                wanted.link = Link::UnderWay;
            }
        });
        self.order(Order::Connect(address.clone()));
    }

    pub fn disconnect(&self, address: &Address) {
        self.order(Order::Disconnect(address.clone()));
    }

    pub fn forget(&self, address: &Address) {
        self.order(Order::Forget(address.clone()));
    }

    pub fn play_sound(&self) {
        self.order(Order::PlaySound);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lipc::Value;

    fn table(address: &str, name: &str) -> Table {
        Table::default()
            .with("bd_address", Value::Text(address.to_owned()))
            .with("bd_name", Value::Text(name.to_owned()))
    }

    fn known(links: &[(&str, Link)]) -> Bluetooth {
        let found = links.iter().map(|(address, link)| Nearby {
            address: Address((*address).to_owned()),
            name: "Headphones".to_owned(),
            link: *link,
        });
        Bluetooth {
            is_on: true,
            found: found.collect(),
            ..Bluetooth::default()
        }
    }

    #[test]
    fn what_is_known_comes_first_and_nothing_moves_after() {
        let heard = [
            table("A", "Speaker"),
            table("B", "Headphones"),
            table("D", ""),
        ];
        let paired = [table("B", "Headphones"), table("C", "Radio")];
        let told = |found: &[Nearby]| {
            let told = found.iter().map(|it| (it.address.0.clone(), it.link));
            told.collect::<Vec<_>>()
        };
        let first = merge(&[], &heard, &paired, &[]);
        let expected = [("B", Link::Known), ("C", Link::Known), ("A", Link::Heard)];
        assert_eq!(
            told(&first),
            expected.map(|(it, link)| (it.to_owned(), link))
        );
        let then = merge(&first, &heard, &paired, &[table("A", "Speaker")]);
        let expected = [
            ("B", Link::Known),
            ("C", Link::Known),
            ("A", Link::Connected),
        ];
        assert_eq!(
            told(&then),
            expected.map(|(it, link)| (it.to_owned(), link))
        );
    }

    #[test]
    fn a_connection_first_ends_what_is_in_its_way() {
        let address = || Address("A".to_owned());
        let mut before = known(&[("A", Link::Heard), ("B", Link::Connected)]);
        before.is_searching = true;
        let mut attempt = Attempt::new(address(), false, &before);
        let other = Address("B".to_owned());
        let expected = [
            Step::EndSearch,
            Step::Leave(other),
            Step::Pair,
            Step::Connect,
        ];
        assert_eq!(attempt.steps, expected);
        assert_eq!(attempt.hear("Bond_Result", "0 \"\" \"A\""), None);
        assert_eq!(attempt.hear("Discover_Complete", ""), Some(Ok(())));
        attempt.steps.drain(..2);
        assert_eq!(attempt.hear("Bond_Result", "0 \"\" \"B\""), None);
        assert_eq!(attempt.hear("Bond_Result", "5 \"\" \"A\""), Some(Err(5)));

        let attempt = Attempt::new(address(), true, &known(&[("A", Link::Refused)]));
        assert_eq!(attempt.steps, [Step::Connect]);
    }

    #[test]
    fn the_log_does_not_tell_whose_they_are() {
        let log = "261230:213118 acsbtfd[52]: I btfdUtils:pair:11:22:33:44:AA:55: state=2\n\
                   261230:213118 acsbtfd[52]: I btfd:deviceDiscoveredCb: name: Radio\n\
                   261230:213118 acsbtfd[52]: I btfd:Attic is there\n\
                   261230:213119 powerd[9]: nothing\n";
        let told = lines_about(log, &["Attic"]);
        let expected = "261230:213118 acsbtfd[52]: I btfdUtils:pair(address) state=2";
        assert_eq!(told, [expected]);
    }
}
