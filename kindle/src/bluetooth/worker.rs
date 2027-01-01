//! What Bluetooth is asked to do, one thing after the other, each with an end of its own.

use std::collections::VecDeque;
use std::mem;
use std::time::{Duration, Instant};

use tracing::{info, warn};

use bathynomos_paper::device::{Address, Bluetooth, Kind, Link, Nearby};

/// The service starts with the device, as Paper does.
const STARTING: Duration = Duration::from_secs(120);
const LOOKED_AGAIN: Duration = Duration::from_secs(5);
/// How long it has to turn on or off, and from one time it is told to the next: told too
/// soon, it starts from the beginning.
const TURNING: Duration = Duration::from_secs(40);
const TOLD_AGAIN: Duration = Duration::from_secs(20);
/// The radio may still be leaving airplane mode.
const LEAVING_AIRPLANE: Duration = Duration::from_secs(1);
/// Each search takes about ten seconds: the reader may still have to make their
/// headphones heard.
const SEARCHES: u8 = 4;
const SEARCHING: Duration = Duration::from_secs(20);
/// How long each step of a connection has.
const STEP: Duration = Duration::from_secs(30);
/// The system turns it off as it sleeps, and may turn it on again by itself.
const SETTLING: Duration = Duration::from_secs(5);

/// One that the service lists.
#[derive(Clone, PartialEq, Eq)]
pub struct Listed {
    pub address: Address,
    pub name: Option<String>,
    pub kind: Kind,
}

#[derive(Clone, Default)]
pub struct Lists {
    pub heard: Vec<Listed>,
    pub paired: Vec<Listed>,
    pub connected: Vec<Listed>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Pair,
    Forget,
    Connect,
    Disconnect,
}

/// The service of the system, and beside it the remotes, which it does not know. They are
/// asked for as the others are.
pub trait Btfd {
    /// `None` when it does not answer.
    fn is_on(&self) -> Option<bool>;
    fn is_airplane(&self) -> bool;
    fn turn(&mut self, is_on: bool, is_first: bool);
    fn search(&mut self, is_on: bool);
    fn ask(&mut self, what: Ask, address: &Address, kind: Kind);
    /// What it can be connected to again, also while it is off.
    fn known(&self) -> Vec<Kind>;
    /// Whether remotes could be heard, and are not.
    fn are_remotes_asleep(&self) -> bool;
    /// It is off meanwhile. Where that fails, it is as before, and remotes are not asleep any
    /// more.
    fn wake_remotes(&mut self);
    /// Has it as before the remotes were woken, if they were, and leaves them asleep from
    /// then on. Tells whether they were woken.
    fn give_up_remotes(&mut self) -> bool;
    /// Accepts the pairing under way.
    fn confirm(&mut self);
    fn lists(&self) -> Lists;
    /// Of what is connected, in steps.
    /// Has the system at the volume that the reader chose, if it is not.
    fn volume(&mut self) -> Option<u8>;
    fn set_volume(&mut self, step: u8);
    /// Has what is connected know whether Paper plays.
    fn tell_playing(&mut self, is_playing: bool);
    /// What [`Self::explain`] tells starts from here.
    fn mark(&mut self);
    /// Has the log tell what the service says, without these names.
    fn explain(&self, names: &[String]);
}

#[derive(Debug)]
pub enum Order {
    Switch(bool),
    Search,
    Connect(Address),
    Disconnect(Address),
    Forget(Address),
    Volume(u8),
    /// Whether Paper plays.
    Playing(bool),
    Asleep,
    Awake,
    /// What the service tells.
    Told(String, String),
    /// A remote is heard, with its name.
    Found(Address, String),
    /// A remote is not connected.
    Apart(Address),
    /// The buttons of a remote came, or left.
    Buttons,
    /// The program that holds the radio ended.
    Lost,
}

#[derive(Debug, Clone, Copy)]
struct Turning {
    is_on: bool,
    /// By the reader, and not after a sleep.
    is_asked: bool,
    is_told: bool,
    again: Instant,
    end: Instant,
}

struct Search {
    /// How many are still to follow the one under way.
    left: u8,
    end: Instant,
}

/// What is left to do before the reader hears it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Step {
    EndSearch,
    Leave(Address),
    Pair,
    Connect,
}

struct Attempt {
    address: Address,
    kind: Kind,
    steps: VecDeque<Step>,
    /// Of its first step.
    end: Instant,
}

impl Attempt {
    /// Whether this ends the step under way, and how.
    fn hear(&self, name: &str, about: &str) -> Option<bool> {
        let is_told = match self.steps.front()? {
            Step::EndSearch => name == "Discover_Complete",
            Step::Leave(other) => name == "Disconnect_Result" && about.contains(&other.0),
            Step::Pair => name == "Bond_Result" && about.contains(&self.address.0),
            Step::Connect => name == "Connect_Result" && about.contains(&self.address.0),
        };
        is_told.then(|| result(about) == 0)
    }

    /// Whether what asks to be paired is not known to be another.
    fn takes(&self, about: &str) -> bool {
        let is_told = super::told::without_addresses(about) != about;
        self.steps.front() == Some(&Step::Pair) && (!is_told || about.contains(&self.address.0))
    }
}

/// Zero when all went well, or where none is told.
fn result(about: &str) -> i32 {
    let first = about.split_whitespace().next();
    first.and_then(|it| it.parse().ok()).unwrap_or(0)
}

/// What this gives, and when it ends: it may take long.
fn after<T>(now: Instant, work: impl FnOnce() -> T) -> (T, Instant) {
    let began = Instant::now();
    (work(), now + began.elapsed())
}

fn is_in(list: &[Listed], address: &Address) -> bool {
    list.iter().any(|it| it.address == *address)
}

/// Each stays where the reader saw it, and those that the device knows come first until
/// then.
fn merge(seen: &[Nearby], lists: &Lists) -> Vec<Nearby> {
    let mut found: Vec<Nearby> = Vec::new();
    for listed in [&lists.connected, &lists.paired, &lists.heard]
        .into_iter()
        .flatten()
    {
        // One without a name cannot be told from the others.
        if let Some(name) = &listed.name
            && !found.iter().any(|it| it.address == listed.address)
        {
            found.push(Nearby {
                address: listed.address.clone(),
                name: name.clone(),
                kind: listed.kind,
                is_known: is_in(&lists.paired, &listed.address),
                link: if is_in(&lists.connected, &listed.address) {
                    Link::Connected
                } else {
                    Link::Apart
                },
            });
        }
    }
    let place = |it: &Nearby| seen.iter().position(|seen| seen.address == it.address);
    found.sort_by_key(|it| place(it).unwrap_or(usize::MAX));
    found
}

/// What is left to do once it is on again, as it is only turned off to wake the remotes.
struct Renewal {
    /// What was heard.
    back: Option<Nearby>,
    has_search: bool,
}

pub struct Worker<B> {
    btfd: B,
    /// As it was last seen, once it has answered.
    is_on: Option<bool>,
    /// As the reader left it, or as it was found on.
    wanted: Option<bool>,
    /// Until when a change may be the end of an earlier order. After that, it is a choice
    /// of the service, which saves the battery.
    unsettled: Option<Instant>,
    is_asleep: bool,
    has_failed: bool,
    turning: Option<Turning>,
    search: Option<Search>,
    attempt: Option<Attempt>,
    renewal: Option<Renewal>,
    /// Whether a remote was connected since it was turned on.
    had_remote: bool,
    /// The last that could not be connected, until the reader tries again.
    refused: Option<Address>,
    /// Since the reader began to search.
    heard: Vec<Listed>,
    found: Vec<Nearby>,
    /// While one is connected.
    volume: Option<u8>,
    is_playing: bool,
    /// What the service was told of it, which it also tells to what connects later.
    was_playing: bool,
    /// All those that were seen, for the log to leave them out.
    names: Vec<String>,
    /// When it is asked again, and until when.
    starting: Option<(Instant, Instant)>,
    /// When it is to be as the reader wants it.
    settling: Option<Instant>,
    /// Whether the log is to tell what the service says of a failure.
    is_unexplained: bool,
}

impl<B: Btfd> Worker<B> {
    pub fn new(btfd: B, now: Instant) -> Self {
        let mut worker = Self {
            btfd,
            is_on: None,
            wanted: None,
            unsettled: None,
            is_asleep: false,
            has_failed: false,
            turning: None,
            search: None,
            attempt: None,
            renewal: None,
            had_remote: false,
            refused: None,
            heard: Vec::new(),
            found: Vec::new(),
            volume: None,
            is_playing: false,
            was_playing: false,
            names: Vec::new(),
            starting: Some((now, now + STARTING)),
            settling: None,
            is_unexplained: false,
        };
        worker.pass(now);
        worker
    }

    pub const fn btfd(&self) -> &B {
        &self.btfd
    }

    /// `None` while the service has never answered.
    pub fn shown(&self) -> Option<Bluetooth> {
        let is_renewed = self.renewal.is_some();
        let is_on = is_renewed || self.turning.map_or(self.is_on?, |it| it.is_on);
        Some(Bluetooth {
            is_on,
            has_failed: self.has_failed,
            // The first search follows, unless one that is known comes back.
            is_searching: is_on && (is_renewed || self.search.is_some() || self.turning.is_some()),
            found: if is_on {
                self.found.clone()
            } else {
                Vec::new()
            },
            volume: self.volume.filter(|_| is_on),
        })
    }

    /// When something is to be done without an order.
    pub fn next(&self) -> Option<Instant> {
        [
            self.starting.map(|(next, _)| next),
            self.turning.map(|it| it.again.min(it.end)),
            self.search.as_ref().map(|it| it.end),
            self.attempt.as_ref().map(|it| it.end),
            self.settling,
        ]
        .into_iter()
        .flatten()
        .min()
    }

    /// Does what is due.
    pub fn pass(&mut self, now: Instant) {
        if let Some((_, end)) = self.starting.take_if(|(next, _)| now >= *next) {
            self.look();
            if self.is_on.is_none() && now < end {
                self.starting = Some((now + LOOKED_AGAIN, end));
            } else if self.is_on == Some(true) && self.has_known_remote() {
                // Nothing plays yet.
                self.renew(false, now);
            }
        }
        if self.turning.is_some_and(|it| now >= it.again.min(it.end)) {
            self.turn(now);
        }
        if self.search.as_ref().is_some_and(|it| now >= it.end) {
            // Its end was not told.
            self.search_again(now);
        }
        if self.attempt.as_ref().is_some_and(|it| now >= it.end) {
            warn!("Bluetooth: no answer");
            self.end_step(false, now);
        }
        if self.settling.take_if(|it| now >= *it).is_some() {
            self.settle(now);
        }
    }

    pub fn obey(&mut self, order: Order, now: Instant) {
        match order {
            Order::Switch(is_on) => {
                self.renewal = None;
                self.switch(is_on, true, now);
            }
            Order::Search if self.is_free() && self.btfd.are_remotes_asleep() => {
                self.renew(true, now);
            }
            Order::Search => self.search(now),
            Order::Connect(address) => self.connect(address, now),
            Order::Disconnect(address) => {
                info!("Bluetooth: a disconnection");
                let kind = self.kind(&address);
                self.btfd.ask(Ask::Disconnect, &address, kind);
            }
            Order::Forget(address) => {
                info!("Bluetooth: one is forgotten");
                let was_coming = self.attempt.take_if(|it| it.address == address).is_some();
                if let Some(renewal) = &mut self.renewal {
                    renewal.back.take_if(|it| it.address == address);
                }
                self.refused.take_if(|it| *it == address);
                let kind = self.kind(&address);
                self.btfd.ask(Ask::Forget, &address, kind);
                if was_coming {
                    self.end_renewal(now);
                }
            }
            Order::Volume(step) => {
                self.btfd.set_volume(step);
                self.volume = self.volume.map(|_| step);
            }
            Order::Playing(is_playing) => {
                self.is_playing = is_playing;
                self.tell_playing();
            }
            Order::Asleep => {
                self.stop();
                (self.is_asleep, self.settling, self.renewal) = (true, None, None);
            }
            Order::Awake => {
                (self.is_asleep, self.settling) = (false, Some(now + SETTLING));
            }
            Order::Told(name, about) => self.hear(&name, &about, now),
            Order::Found(address, name) => {
                self.keep(Listed {
                    address,
                    name: Some(name),
                    kind: Kind::PageTurner,
                });
                self.look();
            }
            Order::Apart(address) => {
                let attempt = self.attempt.as_ref();
                let is_refused = attempt.is_some_and(|it| {
                    it.address == address && it.steps.front() == Some(&Step::Connect)
                });
                if is_refused {
                    self.end_step(false, now);
                }
            }
            Order::Buttons => {
                self.look();
                let connected = self.btfd.lists().connected;
                let attempt = self.attempt.as_ref();
                if attempt.is_some_and(|it| is_in(&connected, &it.address)) {
                    self.end_step(true, now);
                }
            }
            Order::Lost => {
                warn!("Bluetooth: the system started again");
                self.was_playing = false;
                let now = after(now, || self.btfd.give_up_remotes()).1;
                (self.renewal, self.settling) = (None, None);
                self.stop();
                if self.wanted == Some(true) && !self.is_asleep {
                    self.switch(true, false, now);
                }
            }
        }
    }

    fn kind(&self, address: &Address) -> Kind {
        let found = self.found.iter().find(|it| it.address == *address);
        found.map_or(Kind::Other, |it| it.kind)
    }

    fn is_free(&self) -> bool {
        let is_idle = self.search.is_none() && self.attempt.is_none() && self.turning.is_none();
        self.is_on == Some(true) && is_idle
    }

    fn has_known_remote(&self) -> bool {
        self.btfd.are_remotes_asleep() && self.btfd.known().contains(&Kind::PageTurner)
    }

    /// Turns it off, then on with the remotes.
    fn renew(&mut self, has_search: bool, now: Instant) {
        // A remote comes back by itself.
        let mut heard = self.found.iter().filter(|it| it.kind != Kind::PageTurner);
        let renewal = Renewal {
            back: heard.find(|it| it.link == Link::Connected).cloned(),
            has_search,
        };
        self.renewal = Some(renewal);
        self.switch(false, false, now);
        self.wanted = Some(true);
    }

    /// What was heard comes first.
    fn end_renewal(&mut self, now: Instant) {
        if let Some(back) = self.renewal.as_mut().and_then(|it| it.back.take())
            && !is_in(&self.btfd.lists().connected, &back.address)
        {
            self.connect(back.address, now);
        }
        if self.attempt.is_none() && self.renewal.take().is_some_and(|it| it.has_search) {
            self.search(now);
        }
    }

    /// Ends what is under way.
    pub fn stop(&mut self) {
        if self.search.take().is_some() {
            self.btfd.search(false);
        }
        (self.turning, self.attempt) = (None, None);
    }

    /// Leaves Bluetooth on if it was only turned off to wake the remotes.
    pub fn leave(&mut self) {
        self.stop();
        if self.renewal.take().is_some() {
            self.btfd.turn(true, true);
        }
    }

    pub fn fail(&mut self, what: &str) {
        warn!("Bluetooth: {what}");
        self.is_unexplained = true;
    }

    /// Has the log explain what failed. It may take long: the reader is told first.
    pub fn explain(&mut self) {
        if mem::take(&mut self.is_unexplained) {
            self.btfd.explain(&self.names);
        }
    }

    fn hear(&mut self, name: &str, about: &str, now: Instant) {
        info!(name, result = result(about), "Bluetooth");
        let is_done = self.attempt.as_ref().and_then(|it| it.hear(name, about));
        let is_taken = self.attempt.as_ref().is_some_and(|it| it.takes(about));
        if name == "btConfirmationEvent" && is_taken {
            self.btfd.confirm();
        }
        if name == "BTstateChanged" && self.turning.is_some() {
            self.turn(now);
        }
        self.look();
        let is_late = self.turning.is_none() && self.is_on != self.wanted;
        // The service saves the battery for want of a sound, and forgets the remotes.
        let is_kept = self.had_remote || self.unsettled.is_some_and(|it| now < it);
        if is_late && !self.is_asleep && is_kept {
            self.settling.get_or_insert(now + SETTLING);
        }
        if self.is_on == Some(false) && self.turning.is_none() {
            // Nothing is under way any more.
            (self.search, self.attempt, self.renewal) = (None, None, None);
        } else if let Some(is_done) = is_done {
            self.end_step(is_done, now);
        } else if name == "Discover_Complete" && self.search.is_some() {
            self.search_again(now);
        }
    }

    /// The device may have turned it off as it slept, or the service have gone on with an
    /// earlier order.
    fn settle(&mut self, now: Instant) {
        self.look();
        if let (Some(wanted), Some(is_on)) = (self.wanted, self.is_on)
            && wanted != is_on
            && self.turning.is_none()
            && !self.btfd.is_airplane()
        {
            info!("Bluetooth: it is not as the reader left it");
            self.switch(wanted, false, now);
        }
    }

    fn switch(&mut self, is_on: bool, is_asked: bool, now: Instant) {
        info!(is_on, "Bluetooth is turned");
        self.stop();
        let connected = self.found.iter().filter(|it| it.link == Link::Connected);
        for connected in connected.filter(|_| !is_on) {
            self.btfd
                .ask(Ask::Disconnect, &connected.address, connected.kind);
        }
        let is_first = is_asked && self.btfd.known().is_empty();
        let is_needed = is_first || self.renewal.is_some() || self.has_known_remote();
        let now = if is_on && is_needed && self.btfd.are_remotes_asleep() {
            self.was_playing = false;
            after(now, || self.btfd.wake_remotes()).1
        } else {
            now
        };
        self.had_remote = false;
        (self.has_failed, self.refused, self.settling) = (false, None, None);
        self.wanted = Some(is_on);
        if is_asked {
            self.unsettled = Some(now + TURNING);
        }
        self.btfd.mark();
        self.turning = Some(Turning {
            is_on,
            is_asked,
            is_told: false,
            again: now,
            end: now + TURNING,
        });
        self.turn(now);
    }

    /// Whether it is where the reader wants it.
    fn turn(&mut self, now: Instant) {
        let Some(mut turning) = self.turning.take() else {
            return;
        };
        if now >= turning.again && now < turning.end {
            if turning.is_on && self.btfd.is_airplane() {
                turning.again = now + LEAVING_AIRPLANE;
            } else {
                self.btfd.turn(turning.is_on, !turning.is_told);
                (turning.is_told, turning.again) = (true, now + TOLD_AGAIN);
            }
        }
        let is_there = turning.is_told && self.btfd.is_on() == Some(turning.is_on);
        if !is_there && now < turning.end {
            self.turning = Some(turning);
            return;
        }
        self.is_on = Some(is_there == turning.is_on);
        if !is_there && turning.is_on && !self.btfd.are_remotes_asleep() {
            let (were_awake, now) = after(now, || self.btfd.give_up_remotes());
            if were_awake {
                return self.switch(true, turning.is_asked, now);
            }
        }
        if !is_there && !turning.is_on && self.renewal.is_some() {
            self.fail("it did not turn off");
            self.btfd.give_up_remotes();
            // It may still do.
            self.unsettled = Some(now + TURNING);
            self.look();
            return self.end_renewal(now);
        }
        if !is_there {
            self.renewal = None;
            self.fail("it did not turn");
            if turning.is_on {
                // Late, it would come with nobody waiting for it.
                self.btfd.turn(false, true);
                (self.has_failed, self.wanted) = (true, Some(false));
                self.unsettled = Some(now + TURNING);
            }
            return;
        }
        if self.renewal.is_some() && !turning.is_on {
            return self.switch(true, false, now);
        }
        self.look();
        if self.renewal.is_some() {
            return self.end_renewal(now);
        }
        // One that the device knows comes back by itself.
        if turning.is_asked && turning.is_on && self.found.is_empty() {
            self.search(now);
        }
    }

    fn search(&mut self, now: Instant) {
        if self.is_free() {
            self.heard.clear();
            self.refused = None;
            self.search = Some(Search {
                left: SEARCHES,
                end: now,
            });
            self.search_again(now);
        }
    }

    fn search_again(&mut self, now: Instant) {
        let Some(mut search) = self.search.take() else {
            return;
        };
        if search.left == 0 {
            let heard = self.heard.len();
            info!(heard, "Bluetooth: the search is over");
            return;
        }
        self.btfd.search(true);
        (search.left, search.end) = (search.left - 1, now + SEARCHING);
        self.search = Some(search);
    }

    /// The service does one thing at a time, and has one connected. A remote is beside it.
    fn connect(&mut self, address: Address, now: Instant) {
        if self.is_on != Some(true) || self.attempt.is_some() || self.turning.is_some() {
            return;
        }
        let lists = self.btfd.lists();
        let mut steps = VecDeque::new();
        if self.search.take().is_some() {
            steps.push_back(Step::EndSearch);
        }
        let kind = self.kind(&address);
        if kind != Kind::PageTurner {
            let others = lists.connected.iter();
            let others = others.filter(|it| it.address != address && it.kind != Kind::PageTurner);
            steps.extend(others.map(|it| Step::Leave(it.address.clone())));
        }
        if !is_in(&lists.paired, &address) {
            steps.push_back(Step::Pair);
        }
        steps.push_back(Step::Connect);
        info!(?steps, "Bluetooth: a connection");
        self.refused = None;
        self.btfd.mark();
        self.attempt = Some(Attempt {
            address,
            kind,
            steps,
            end: now,
        });
        self.start_step(now);
    }

    fn start_step(&mut self, now: Instant) {
        if let Some(attempt) = &mut self.attempt {
            attempt.end = now + STEP;
            match attempt.steps.front() {
                Some(Step::EndSearch) => self.btfd.search(false),
                Some(Step::Leave(other)) => self.btfd.ask(Ask::Disconnect, other, Kind::Other),
                Some(Step::Pair) => self.btfd.ask(Ask::Pair, &attempt.address, attempt.kind),
                Some(Step::Connect) => {
                    self.btfd.ask(Ask::Connect, &attempt.address, attempt.kind);
                }
                None => self.attempt = None,
            }
        }
        self.look();
        if self.attempt.is_none() && self.renewal.is_some() {
            self.end_renewal(now);
        }
    }

    fn end_step(&mut self, is_done: bool, now: Instant) {
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        let step = attempt.steps.pop_front();
        info!(?step, is_done, "Bluetooth: a step ends");
        if is_in(&self.btfd.lists().connected, &attempt.address) {
            // It may have come by itself in the meantime.
            attempt.steps.clear();
        } else if !is_done && matches!(step, Some(Step::Pair | Step::Connect)) {
            self.refused = self.attempt.take().map(|it| it.address);
            self.look();
            self.fail("no connection");
            return self.end_renewal(now);
        }
        self.start_step(now);
    }

    /// Asks the service what it knows. What it does not answer stays as it was.
    fn look(&mut self) {
        let Some(is_on) = self.btfd.is_on() else {
            self.mark_links();
            return;
        };
        self.is_on = Some(is_on);
        if !is_on {
            self.heard.clear();
            self.found.clear();
            self.volume = None;
            return;
        }
        self.has_failed = false;
        self.wanted.get_or_insert(true);
        let mut lists = self.btfd.lists();
        for listed in [&lists.connected, &lists.paired, &lists.heard]
            .into_iter()
            .flatten()
        {
            if let Some(name) = &listed.name
                && !self.names.contains(name)
            {
                self.names.push(name.clone());
            }
        }
        // Each search of the service starts its list again.
        for listed in mem::take(&mut lists.heard) {
            self.keep(listed);
        }
        lists.heard = self.heard.clone();
        // The system may write what it is long after it is paired.
        for listed in lists.connected.iter_mut().chain(&mut lists.paired) {
            if listed.kind == Kind::Other {
                listed.kind = self.kind(&listed.address);
            }
        }
        let mut connected = lists.connected.iter();
        self.had_remote |= connected.any(|it| it.kind == Kind::PageTurner);
        let mut connected = lists.connected.iter();
        let is_heard = connected.any(|it| it.kind != Kind::PageTurner);
        self.volume = is_heard.then(|| self.btfd.volume()).flatten();
        self.refused.take_if(|it| is_in(&lists.connected, it));
        self.found = merge(&self.found, &lists);
        self.mark_links();
        self.tell_playing();
    }

    /// The service takes it only while something is connected.
    fn tell_playing(&mut self) {
        let mut found = self.found.iter();
        let is_heard = found.any(|it| it.link == Link::Connected && it.kind != Kind::PageTurner);
        if is_heard && self.was_playing != self.is_playing {
            self.btfd.tell_playing(self.is_playing);
            self.was_playing = self.is_playing;
        }
    }

    /// One that is heard, if it has a name.
    fn keep(&mut self, listed: Listed) {
        if listed.name.is_none() {
            return;
        }
        let mut heard = self.heard.iter_mut();
        match heard.find(|it| it.address == listed.address) {
            // The service hears the remotes too, and does not know what they are.
            Some(heard) if listed.kind == Kind::Other => heard.name = listed.name,
            // The system may learn what it is after its name.
            Some(heard) => *heard = listed,
            None => self.heard.push(listed),
        }
    }

    fn mark_links(&mut self) {
        let under_way = self.attempt.as_ref().map(|it| &it.address);
        for it in &mut self.found {
            if under_way == Some(&it.address) {
                it.link = Link::UnderWay;
            } else if self.refused.as_ref() == Some(&it.address) {
                it.link = Link::Refused;
            } else if it.link != Link::Connected {
                it.link = Link::Apart;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;

    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    enum Remotes {
        #[default]
        Never,
        Asleep,
        Awake,
    }

    /// What it was asked is told in a word each.
    #[derive(Default)]
    struct Fake {
        is_silent: bool,
        is_on: bool,
        /// Whether it does as it is told to turn.
        is_willing: bool,
        is_airplane: bool,
        lists: Lists,
        volume: u8,
        remotes: Remotes,
        /// What they are once they were woken.
        woken: Remotes,
        asked: Vec<String>,
    }

    impl Btfd for Rc<RefCell<Fake>> {
        fn is_on(&self) -> Option<bool> {
            let fake = self.borrow();
            (!fake.is_silent).then_some(fake.is_on)
        }

        fn is_airplane(&self) -> bool {
            self.borrow().is_airplane
        }

        fn turn(&mut self, is_on: bool, is_first: bool) {
            let mut fake = self.borrow_mut();
            fake.asked.push(format!("turn {is_on} {is_first}"));
            if fake.is_willing {
                fake.is_on = is_on;
            }
        }

        fn search(&mut self, is_on: bool) {
            self.borrow_mut().asked.push(format!("search {is_on}"));
        }

        fn ask(&mut self, what: Ask, address: &Address, _: Kind) {
            let asked = format!("{what:?} {}", address.0);
            self.borrow_mut().asked.push(asked);
        }

        fn known(&self) -> Vec<Kind> {
            let fake = self.borrow();
            fake.lists.paired.iter().map(|it| it.kind).collect()
        }

        fn are_remotes_asleep(&self) -> bool {
            self.borrow().remotes == Remotes::Asleep
        }

        fn wake_remotes(&mut self) {
            let mut fake = self.borrow_mut();
            fake.asked.push("wake".to_owned());
            fake.remotes = fake.woken;
        }

        fn give_up_remotes(&mut self) -> bool {
            let mut fake = self.borrow_mut();
            let were_awake = fake.remotes == Remotes::Awake;
            if were_awake {
                fake.asked.push("give up".to_owned());
                fake.is_willing = true;
            }
            fake.remotes = Remotes::Never;
            were_awake
        }

        fn confirm(&mut self) {
            self.borrow_mut().asked.push("confirm".to_owned());
        }

        fn lists(&self) -> Lists {
            self.borrow().lists.clone()
        }

        fn volume(&mut self) -> Option<u8> {
            Some(self.borrow().volume)
        }

        fn set_volume(&mut self, step: u8) {
            self.borrow_mut().volume = step;
        }

        fn tell_playing(&mut self, is_playing: bool) {
            let asked = format!("playing {is_playing}");
            self.borrow_mut().asked.push(asked);
        }

        fn mark(&mut self) {}

        fn explain(&self, _: &[String]) {}
    }

    struct Run {
        worker: Worker<Rc<RefCell<Fake>>>,
        fake: Rc<RefCell<Fake>>,
        now: Instant,
    }

    impl Run {
        fn new(fake: Fake) -> Self {
            let (fake, now) = (Rc::new(RefCell::new(fake)), Instant::now());
            Self {
                worker: Worker::new(Rc::clone(&fake), now),
                fake,
                now,
            }
        }

        /// One that is on, near these.
        fn near(heard: &[&str], paired: &[&str], connected: &[&str]) -> Self {
            Self::new(Fake {
                is_on: true,
                is_willing: true,
                lists: Lists {
                    heard: listed(heard),
                    paired: listed(paired),
                    connected: listed(connected),
                },
                ..Fake::default()
            })
        }

        fn obey(&mut self, order: Order) {
            self.worker.obey(order, self.now);
        }

        fn hear(&mut self, name: &str, about: &str) {
            self.obey(Order::Told(name.to_owned(), about.to_owned()));
        }

        /// Lets this time pass, with all that is due in it.
        fn wait(&mut self, seconds: u64) {
            let end = self.now + Duration::from_secs(seconds);
            while let Some(next) = self.worker.next().filter(|it| *it <= end) {
                self.now = self.now.max(next);
                self.worker.pass(self.now);
            }
            self.now = end;
        }

        fn asked(&self) -> Vec<String> {
            mem::take(&mut self.fake.borrow_mut().asked)
        }

        fn shown(&self) -> Bluetooth {
            self.worker.shown().unwrap_or_default()
        }

        fn links(&self) -> Vec<(String, bool, Link)> {
            let found = self.shown().found.into_iter();
            found
                .map(|it| (it.address.0, it.is_known, it.link))
                .collect()
        }
    }

    fn address(address: &str) -> Address {
        Address(address.to_owned())
    }

    fn listed(addresses: &[&str]) -> Vec<Listed> {
        let listed = addresses.iter().map(|it| Listed {
            address: address(it),
            name: Some(format!("Headphones {it}")),
            kind: Kind::Headphones,
        });
        listed.collect()
    }

    fn link(address: &str, is_known: bool, link: Link) -> (String, bool, Link) {
        (address.to_owned(), is_known, link)
    }

    #[test]
    fn it_is_shown_once_the_service_answers() {
        let mut run = Run::new(Fake {
            is_silent: true,
            ..Fake::default()
        });
        assert_eq!(run.worker.shown(), None);
        run.wait(20);
        run.fake.borrow_mut().is_silent = false;
        run.wait(5);
        assert_eq!(run.worker.shown(), Some(Bluetooth::default()));
        assert_eq!(run.worker.next(), None);
    }

    #[test]
    fn turned_on_it_searches_until_all_searches_end() {
        let mut run = Run::new(Fake {
            is_willing: true,
            ..Fake::default()
        });
        run.obey(Order::Switch(true));
        assert_eq!(run.asked(), ["turn true true", "search true"]);
        run.fake.borrow_mut().lists.heard = listed(&["B"]);
        run.fake.borrow_mut().lists.heard[0].kind = Kind::Other;
        run.hear("Discover_Result", "\"Headphones B\" \"B\"");
        assert_eq!(run.shown().found[0].kind, Kind::Other);
        run.fake.borrow_mut().lists.heard = listed(&["B"]);
        run.hear("Discover_Result", "\"Headphones B\" \"B\"");
        assert_eq!(run.shown().found[0].kind, Kind::Headphones);
        // The list of the service starts again with each search.
        run.fake.borrow_mut().lists.heard = listed(&["A"]);
        run.hear("Discover_Complete", "");
        let both = [link("B", false, Link::Apart), link("A", false, Link::Apart)];
        assert_eq!(run.links(), both);
        run.wait(100);
        assert_eq!(run.asked(), ["search true"; 3]);
        assert!(!run.shown().is_searching);
        assert_eq!(run.links(), both);
        assert_eq!(run.worker.next(), None);
    }

    #[test]
    fn one_that_does_not_turn_on_says_so_and_is_left_off() {
        let mut run = Run::new(Fake::default());
        run.obey(Order::Switch(true));
        run.hear("BTstateChanged", "0");
        assert!(run.shown().is_searching);
        assert_eq!(run.asked(), ["turn true true"]);
        // It may stop answering on the way.
        run.fake.borrow_mut().is_silent = true;
        run.wait(40);
        assert_eq!(run.asked(), ["turn true false", "turn false true"]);
        let failed = Bluetooth {
            has_failed: true,
            ..Bluetooth::default()
        };
        assert_eq!(run.shown(), failed);
        assert!(run.worker.is_unexplained);
        assert_eq!(run.worker.next(), None);
    }

    #[test]
    fn turned_off_as_it_searches_it_is_told_until_it_is_off() {
        let mut run = Run::near(&["A"], &[], &["C"]);
        run.obey(Order::Search);
        run.fake.borrow_mut().is_willing = false;
        run.asked();
        run.obey(Order::Switch(false));
        run.hear("Discover_Complete", "");
        let asked = ["search false", "Disconnect C", "turn false true"];
        assert_eq!(run.asked(), asked);
        run.fake.borrow_mut().is_willing = true;
        run.wait(20);
        assert_eq!(run.asked(), ["turn false false"]);
        assert_eq!(run.shown(), Bluetooth::default());
        run.wait(100);
        assert_eq!(run.asked(), [""; 0]);
    }

    #[test]
    fn what_comes_late_of_an_earlier_order_is_put_right() {
        for is_on in [false, true] {
            let mut run = Run::new(Fake {
                is_on,
                ..Fake::default()
            });
            run.obey(Order::Switch(!is_on));
            run.obey(Order::Switch(is_on));
            run.wait(10);
            run.fake.borrow_mut().is_on = !is_on;
            run.fake.borrow_mut().is_willing = true;
            run.hear("BTstateChanged", "");
            run.asked();
            run.wait(5);
            assert_eq!(run.asked(), [format!("turn {is_on} true")]);
            assert_eq!(run.shown().is_on, is_on);
            // Later, the service has its reasons.
            run.wait(60);
            run.fake.borrow_mut().is_on = !is_on;
            run.hear("BTstateChanged", "");
            run.wait(60);
            assert_eq!(run.asked(), [""; 0]);
        }
    }

    #[test]
    fn it_is_only_turned_on_once_out_of_airplane_mode() {
        let mut run = Run::new(Fake {
            is_willing: true,
            is_airplane: true,
            ..Fake::default()
        });
        run.obey(Order::Switch(true));
        run.wait(3);
        assert_eq!(run.asked(), [""; 0]);
        run.fake.borrow_mut().is_airplane = false;
        run.wait(1);
        assert_eq!(run.asked(), ["turn true true", "search true"]);
    }

    #[test]
    fn it_comes_back_after_any_sleep() {
        let mut run = Run::near(&[], &[], &[]);
        run.obey(Order::Asleep);
        run.fake.borrow_mut().is_on = false;
        run.hear("BTstateChanged", "0");
        run.obey(Order::Awake);
        run.wait(2);
        run.obey(Order::Asleep);
        run.wait(60);
        assert_eq!(run.asked(), [""; 0]);
        run.obey(Order::Awake);
        // Told late.
        run.hear("BTstateChanged", "0");
        run.wait(5);
        // The reader did not ask for a search.
        assert_eq!(run.asked(), ["turn true true"]);
        assert!(run.shown().is_on);
        assert_eq!(run.worker.next(), None);
    }

    #[test]
    fn nothing_is_told_to_turn_as_the_device_sleeps() {
        let mut run = Run::new(Fake::default());
        run.obey(Order::Switch(true));
        run.asked();
        run.obey(Order::Asleep);
        run.wait(600);
        assert_eq!(run.asked(), [""; 0]);
        run.fake.borrow_mut().is_willing = true;
        run.obey(Order::Awake);
        run.wait(5);
        assert_eq!(run.asked(), ["turn true true"]);
    }

    #[test]
    fn what_plays_is_heard_until_it_leaves() {
        let mut run = Run::near(&["A"], &["A"], &["A"]);
        assert_eq!(run.links(), [link("A", true, Link::Connected)]);
        run.fake.borrow_mut().is_silent = true;
        run.worker.look();
        assert_eq!(run.links(), [link("A", true, Link::Connected)]);
        run.fake.borrow_mut().is_silent = false;
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("Disconnect_Result", "0 A");
        assert_eq!(run.links(), [link("A", true, Link::Apart)]);
    }

    #[test]
    fn a_connection_first_ends_what_is_in_its_way() {
        let mut run = Run::near(&["A"], &["B"], &["B"]);
        run.obey(Order::Search);
        run.asked();
        run.obey(Order::Connect(address("A")));
        // Another waits for the end of this one.
        run.obey(Order::Connect(address("B")));
        run.hear("Bond_Result", "0 \"\" \"A\"");
        assert_eq!(run.asked(), ["search false"]);
        run.hear("Discover_Complete", "");
        assert_eq!(run.asked(), ["Disconnect B"]);
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("Disconnect_Result", "0 \"\" \"B\"");
        assert_eq!(run.asked(), ["Pair A"]);
        run.hear("btConfirmationEvent", "\"\" \"11:22:33:44:55:66\"");
        assert_eq!(run.asked(), [""; 0]);
        run.hear("btConfirmationEvent", "");
        assert_eq!(run.asked(), ["confirm"]);
        run.fake.borrow_mut().lists.paired = listed(&["B", "A"]);
        run.hear("Bond_Result", "0 \"\" \"A\"");
        assert_eq!(run.asked(), ["Connect A"]);
        run.hear("btConfirmationEvent", "");
        assert_eq!(run.asked(), [""; 0]);
        let under_way = [
            link("B", true, Link::Apart),
            link("A", true, Link::UnderWay),
        ];
        assert_eq!(run.links(), under_way);
        run.fake.borrow_mut().lists.connected = listed(&["A"]);
        run.hear("Connect_Result", "0 \"\" \"A\"");
        let connected = [
            link("B", true, Link::Apart),
            link("A", true, Link::Connected),
        ];
        assert_eq!(run.links(), connected);
        assert_eq!(run.worker.next(), None);
    }

    #[test]
    fn the_volume_is_that_of_the_system_while_one_is_connected() {
        let mut run = Run::near(&[], &["A"], &[]);
        run.fake.borrow_mut().volume = 3;
        assert_eq!(run.shown().volume, None);
        run.fake.borrow_mut().lists.connected = listed(&["A"]);
        run.hear("Connect_Result", "0 \"\" \"A\"");
        assert_eq!(run.shown().volume, Some(3));
        run.obey(Order::Volume(5));
        assert_eq!(run.shown().volume, Some(5));
        assert_eq!(run.fake.borrow().volume, 5);
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("Disconnect_Result", "0 \"\" \"A\"");
        assert_eq!(run.shown().volume, None);
    }

    #[test]
    fn what_comes_is_told_whether_it_plays() {
        let mut run = Run::near(&[], &["A"], &[]);
        run.asked();
        run.obey(Order::Playing(true));
        assert!(run.asked().is_empty());
        for is_playing in [true, false] {
            run.fake.borrow_mut().lists.connected = listed(&["A"]);
            run.hear("Connect_Result", "0 \"\" \"A\"");
            assert_eq!(run.asked(), [format!("playing {is_playing}")]);
            run.fake.borrow_mut().lists.connected.clear();
            run.hear("Disconnect_Result", "0 \"\" \"A\"");
            run.obey(Order::Playing(false));
            assert!(run.asked().is_empty());
        }
    }

    #[test]
    fn one_that_refuses_is_still_known_and_can_be_forgotten() {
        let mut run = Run::near(&[], &["A"], &[]);
        run.obey(Order::Connect(address("A")));
        run.hear("Connect_Result", "5 \"\" \"A\"");
        assert_eq!(run.links(), [link("A", true, Link::Refused)]);
        run.asked();
        run.obey(Order::Forget(address("A")));
        run.fake.borrow_mut().lists.paired.clear();
        run.hear("Unbond_Result", "0 \"\" \"A\"");
        assert_eq!(run.asked(), ["Forget A"]);
        assert_eq!(run.links(), []);
    }

    #[test]
    fn a_service_that_stops_answering_ends_a_connection() {
        let mut run = Run::near(&[], &["A"], &[]);
        run.obey(Order::Connect(address("A")));
        run.fake.borrow_mut().is_silent = true;
        run.wait(30);
        assert_eq!(run.links(), [link("A", true, Link::Refused)]);
        run.fake.borrow_mut().is_silent = false;
        run.fake.borrow_mut().lists.connected = listed(&["A"]);
        // It comes by itself.
        run.hear("Connect_Result", "0 \"\" \"A\"");
        assert_eq!(run.links(), [link("A", true, Link::Connected)]);
    }

    #[test]
    fn one_without_a_name_is_not_shown() {
        let mut run = Run::near(&["A"], &[], &[]);
        run.fake.borrow_mut().lists.heard.push(Listed {
            address: address("B"),
            name: None,
            kind: Kind::Other,
        });
        run.hear("Discover_Result", "\"\" \"B\"");
        assert_eq!(run.links(), [link("A", false, Link::Apart)]);
    }

    fn remote(address: &str) -> Vec<Listed> {
        let mut remote = listed(&[address]);
        remote[0].kind = Kind::PageTurner;
        remote
    }

    #[test]
    fn a_search_first_wakes_the_remotes_and_what_was_heard_comes_back() {
        let mut run = Run::near(&[], &["A"], &["A"]);
        run.fake.borrow_mut().remotes = Remotes::Asleep;
        run.fake.borrow_mut().woken = Remotes::Awake;
        run.fake.borrow_mut().is_willing = false;
        run.obey(Order::Search);
        assert_eq!(run.asked(), ["Disconnect A", "turn false true"]);
        assert!(run.shown().is_on && run.shown().is_searching);
        run.fake.borrow_mut().is_willing = true;
        run.fake.borrow_mut().is_on = false;
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("BTstateChanged", "0");
        assert_eq!(run.asked(), ["wake", "turn true true", "Connect A"]);
        run.fake.borrow_mut().lists.connected = listed(&["A"]);
        run.hear("Connect_Result", "0 \"\" \"A\"");
        assert_eq!(run.asked(), ["search true"]);
        run.obey(Order::Found(address("R"), "Remote".to_owned()));
        // The service hears it too.
        run.fake.borrow_mut().lists.heard = listed(&["R"]);
        run.fake.borrow_mut().lists.heard[0].kind = Kind::Other;
        run.hear("Discover_Result", "\"Remote\" \"R\"");
        let found = [
            link("A", true, Link::Connected),
            link("R", false, Link::Apart),
        ];
        assert_eq!(run.links(), found);
        assert_eq!(run.shown().found[1].kind, Kind::PageTurner);
        // Another search has them already.
        run.wait(100);
        run.asked();
        run.obey(Order::Search);
        assert_eq!(run.asked(), ["search true"]);
    }

    #[test]
    fn a_remote_is_connected_beside_what_is_heard() {
        let mut run = Run::near(&[], &["A"], &["A"]);
        run.fake.borrow_mut().volume = 3;
        run.obey(Order::Search);
        run.obey(Order::Found(address("R"), "Remote".to_owned()));
        run.asked();
        run.obey(Order::Connect(address("R")));
        run.hear("Discover_Complete", "");
        assert_eq!(run.asked(), ["search false", "Pair R"]);
        // The system does not tell what it is yet.
        run.fake.borrow_mut().lists.paired.extend(listed(&["R"]));
        run.fake.borrow_mut().lists.paired[1].kind = Kind::Other;
        run.hear("Bond_Result", "0 \"\" \"R\"");
        assert_eq!(run.asked(), ["Connect R"]);
        assert_eq!(run.shown().found[1].kind, Kind::PageTurner);
        run.fake.borrow_mut().lists.connected.extend(remote("R"));
        run.obey(Order::Buttons);
        let both = [
            link("A", true, Link::Connected),
            link("R", true, Link::Connected),
        ];
        assert_eq!(run.links(), both);
        assert_eq!(run.worker.next(), None);
        // Alone, it has no sound.
        run.fake.borrow_mut().lists.connected = remote("R");
        run.hear("Disconnect_Result", "0 \"\" \"A\"");
        assert_eq!(run.shown().volume, None);
        // What is heard next leaves it there.
        run.asked();
        run.obey(Order::Connect(address("A")));
        assert_eq!(run.asked(), ["Connect A"]);
    }

    #[test]
    fn a_remote_that_does_not_answer_is_refused() {
        let mut run = Run::near(&[], &[], &[]);
        run.fake.borrow_mut().lists.paired = remote("R");
        run.worker.look();
        run.obey(Order::Connect(address("R")));
        run.obey(Order::Apart(address("R")));
        assert_eq!(run.links(), [link("R", true, Link::Refused)]);
    }

    #[test]
    fn a_known_remote_is_heard_from_the_start_and_what_is_not_needed_is_left_asleep() {
        for (paired, woken) in [(remote("R"), true), (listed(&["A"]), false)] {
            let mut run = Run::new(Fake {
                is_on: true,
                is_willing: true,
                lists: Lists {
                    paired,
                    ..Lists::default()
                },
                remotes: Remotes::Asleep,
                woken: Remotes::Awake,
                ..Fake::default()
            });
            let asked: &[&str] = if woken {
                &["turn false true", "wake", "turn true true"]
            } else {
                &[]
            };
            assert_eq!(run.asked(), asked);
            assert!(run.shown().is_on && !run.shown().is_searching);
            run.obey(Order::Switch(false));
            run.obey(Order::Switch(true));
            assert_eq!(run.asked(), ["turn false true", "turn true true"]);
        }
    }

    #[test]
    fn bluetooth_comes_back_without_the_remotes_when_they_fail() {
        for is_late in [false, true] {
            let mut run = Run::new(Fake {
                remotes: Remotes::Asleep,
                woken: if is_late {
                    Remotes::Awake
                } else {
                    Remotes::Never
                },
                is_willing: !is_late,
                ..Fake::default()
            });
            run.obey(Order::Switch(true));
            if is_late {
                assert_eq!(run.asked(), ["wake", "turn true true"]);
                // The time to wake them comes on top.
                run.wait(41);
                let asked = [
                    "turn true false",
                    "give up",
                    "turn true true",
                    "search true",
                ];
                assert_eq!(run.asked(), asked);
            } else {
                assert_eq!(run.asked(), ["wake", "turn true true", "search true"]);
            }
            assert!(run.shown().is_on && !run.shown().has_failed);
        }
    }

    #[test]
    fn what_ends_under_the_remotes_is_started_again_without_them() {
        let mut run = Run::near(&[], &["A"], &[]);
        run.fake.borrow_mut().remotes = Remotes::Awake;
        run.fake.borrow_mut().is_on = false;
        run.obey(Order::Lost);
        assert_eq!(run.asked(), ["give up", "turn true true"]);
        assert!(run.shown().is_on);
        // Off, it stays so.
        run.obey(Order::Switch(false));
        run.fake.borrow_mut().remotes = Remotes::Awake;
        run.asked();
        run.obey(Order::Lost);
        assert_eq!(run.asked(), ["give up"]);
        assert!(!run.shown().is_on);
    }

    #[test]
    fn a_search_goes_on_without_the_remotes_when_it_cannot_be_turned_off() {
        let mut run = Run::near(&[], &["A"], &["A"]);
        run.fake.borrow_mut().remotes = Remotes::Asleep;
        run.fake.borrow_mut().is_willing = false;
        run.obey(Order::Search);
        run.fake.borrow_mut().lists.connected.clear();
        run.asked();
        run.wait(40);
        assert_eq!(run.asked(), ["turn false false", "Connect A"]);
        run.fake.borrow_mut().lists.connected = listed(&["A"]);
        run.hear("Connect_Result", "0 \"\" \"A\"");
        assert_eq!(run.asked(), ["search true"]);
        // Late, it is turned on again.
        run.fake.borrow_mut().is_on = false;
        run.fake.borrow_mut().is_willing = true;
        run.hear("BTstateChanged", "0");
        run.wait(5);
        assert_eq!(run.asked(), ["turn true true"]);
    }

    #[test]
    fn what_is_left_or_forgotten_as_the_remotes_wake_leaves_bluetooth_as_it_was() {
        let renewed = || {
            let mut run = Run::near(&[], &["A"], &["A"]);
            run.fake.borrow_mut().remotes = Remotes::Asleep;
            run.fake.borrow_mut().woken = Remotes::Awake;
            run.fake.borrow_mut().is_willing = false;
            run.obey(Order::Search);
            run.asked();
            run
        };
        let mut run = renewed();
        run.worker.leave();
        assert_eq!(run.asked(), ["turn true true"]);

        let mut run = renewed();
        run.fake.borrow_mut().is_willing = true;
        run.fake.borrow_mut().is_on = false;
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("BTstateChanged", "0");
        run.asked();
        run.obey(Order::Forget(address("A")));
        assert_eq!(run.asked(), ["Forget A", "search true"]);
    }

    #[test]
    fn all_that_is_connected_is_disconnected_as_it_is_turned_off() {
        let mut run = Run::near(&[], &["A"], &["A"]);
        run.fake.borrow_mut().lists.connected.extend(remote("R"));
        run.obey(Order::Buttons);
        run.obey(Order::Switch(false));
        let mut asked = run.asked();
        asked.sort();
        assert_eq!(asked, ["Disconnect A", "Disconnect R", "turn false true"]);
    }

    #[test]
    fn it_stays_on_for_a_remote() {
        let mut run = Run::near(&[], &[], &[]);
        run.fake.borrow_mut().lists.paired = remote("R");
        run.fake.borrow_mut().lists.connected = remote("R");
        run.obey(Order::Buttons);
        run.wait(1200);
        run.fake.borrow_mut().is_on = false;
        run.hear("BTstateChanged", "0");
        run.wait(5);
        assert_eq!(run.asked(), ["turn true true"]);
    }
}
