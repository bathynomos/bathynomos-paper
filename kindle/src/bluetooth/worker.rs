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

/// The service of the system.
pub trait Btfd {
    /// `None` when it does not answer.
    fn is_on(&self) -> Option<bool>;
    fn is_airplane(&self) -> bool;
    fn turn(&mut self, is_on: bool, is_first: bool);
    fn search(&mut self, is_on: bool);
    fn ask(&mut self, what: Ask, address: &Address);
    /// Accepts the pairing under way.
    fn confirm(&mut self);
    fn lists(&self) -> Lists;
    /// Of what is connected, in steps.
    fn volume(&self) -> Option<u8>;
    fn set_volume(&mut self, step: u8);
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
    Asleep,
    Awake,
    /// What the service tells.
    Told(String, String),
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
    /// The last that could not be connected, until the reader tries again.
    refused: Option<Address>,
    /// Since the reader began to search.
    heard: Vec<Listed>,
    found: Vec<Nearby>,
    /// While one is connected.
    volume: Option<u8>,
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
            refused: None,
            heard: Vec::new(),
            found: Vec::new(),
            volume: None,
            names: Vec::new(),
            starting: Some((now, now + STARTING)),
            settling: None,
            is_unexplained: false,
        };
        worker.pass(now);
        worker
    }

    /// `None` while the service has never answered.
    pub fn shown(&self) -> Option<Bluetooth> {
        let is_on = self.turning.map_or(self.is_on?, |it| it.is_on);
        Some(Bluetooth {
            is_on,
            has_failed: self.has_failed,
            // The first search follows, unless one that is known comes back.
            is_searching: is_on && (self.search.is_some() || self.turning.is_some()),
            found: if is_on {
                self.found.clone()
            } else {
                Vec::new()
            },
            volume: self.volume.filter(|_| is_on),
            is_listening: false,
        })
    }

    /// Whether something that plays sounds is connected.
    pub fn is_heard(&self) -> bool {
        self.is_on == Some(true) && self.found.iter().any(|it| it.link == Link::Connected)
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
            Order::Switch(is_on) => self.switch(is_on, true, now),
            Order::Search => self.search(now),
            Order::Connect(address) => self.connect(address, now),
            Order::Disconnect(address) => {
                info!("Bluetooth: a disconnection");
                self.btfd.ask(Ask::Disconnect, &address);
            }
            Order::Forget(address) => {
                info!("Bluetooth: one is forgotten");
                self.attempt.take_if(|it| it.address == address);
                self.refused.take_if(|it| *it == address);
                self.btfd.ask(Ask::Forget, &address);
            }
            Order::Volume(step) => {
                self.btfd.set_volume(step);
                self.volume = self.volume.map(|_| step);
            }
            Order::Asleep => {
                self.stop();
                (self.is_asleep, self.settling) = (true, None);
            }
            Order::Awake => {
                (self.is_asleep, self.settling) = (false, Some(now + SETTLING));
            }
            Order::Told(name, about) => self.hear(&name, &about, now),
        }
    }

    /// Ends what is under way.
    pub fn stop(&mut self) {
        if self.search.take().is_some() {
            self.btfd.search(false);
        }
        (self.turning, self.attempt) = (None, None);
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
        if is_late && !self.is_asleep && self.unsettled.is_some_and(|it| now < it) {
            self.settling.get_or_insert(now + SETTLING);
        }
        if self.is_on == Some(false) && self.turning.is_none() {
            // Nothing is under way any more.
            (self.search, self.attempt) = (None, None);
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
        let connected = self.found.iter().find(|it| it.link == Link::Connected);
        if let Some(connected) = connected.filter(|_| !is_on) {
            self.btfd.ask(Ask::Disconnect, &connected.address);
        }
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
        if !is_there {
            self.fail("it did not turn");
            if turning.is_on {
                // Late, it would come with nobody waiting for it.
                self.btfd.turn(false, true);
                (self.has_failed, self.wanted) = (true, Some(false));
                self.unsettled = Some(now + TURNING);
            }
            return;
        }
        self.look();
        // One that the device knows comes back by itself.
        if turning.is_asked && turning.is_on && self.found.is_empty() {
            self.search(now);
        }
    }

    fn search(&mut self, now: Instant) {
        let is_free = self.search.is_none() && self.attempt.is_none() && self.turning.is_none();
        if self.is_on == Some(true) && is_free {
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

    /// The service does one thing at a time, and has one connected.
    fn connect(&mut self, address: Address, now: Instant) {
        if self.is_on != Some(true) || self.attempt.is_some() || self.turning.is_some() {
            return;
        }
        let lists = self.btfd.lists();
        let mut steps = VecDeque::new();
        if self.search.take().is_some() {
            steps.push_back(Step::EndSearch);
        }
        let others = lists.connected.iter().filter(|it| it.address != address);
        steps.extend(others.map(|it| Step::Leave(it.address.clone())));
        if !is_in(&lists.paired, &address) {
            steps.push_back(Step::Pair);
        }
        steps.push_back(Step::Connect);
        info!(?steps, "Bluetooth: a connection");
        self.refused = None;
        self.btfd.mark();
        self.attempt = Some(Attempt {
            address,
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
                Some(Step::Leave(other)) => self.btfd.ask(Ask::Disconnect, other),
                Some(Step::Pair) => self.btfd.ask(Ask::Pair, &attempt.address),
                Some(Step::Connect) => self.btfd.ask(Ask::Connect, &attempt.address),
                None => self.attempt = None,
            }
        }
        self.look();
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
            return;
        }
        self.start_step(now);
    }

    /// Asks the service what it knows. What it does not answer stays as it was.
    pub fn look(&mut self) {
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
        for listed in lists.heard.into_iter().filter(|it| it.name.is_some()) {
            let mut heard = self.heard.iter_mut();
            // The system may learn what it is after its name.
            match heard.find(|it| it.address == listed.address) {
                Some(heard) => *heard = listed,
                None => self.heard.push(listed),
            }
        }
        lists.heard = self.heard.clone();
        let is_heard = !lists.connected.is_empty();
        self.volume = is_heard.then(|| self.btfd.volume()).flatten();
        self.refused.take_if(|it| is_in(&lists.connected, it));
        self.found = merge(&self.found, &lists);
        self.mark_links();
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

        fn ask(&mut self, what: Ask, address: &Address) {
            let asked = format!("{what:?} {}", address.0);
            self.borrow_mut().asked.push(asked);
        }

        fn confirm(&mut self) {
            self.borrow_mut().asked.push("confirm".to_owned());
        }

        fn lists(&self) -> Lists {
            self.borrow().lists.clone()
        }

        fn volume(&self) -> Option<u8> {
            Some(self.borrow().volume)
        }

        fn set_volume(&mut self, step: u8) {
            self.borrow_mut().volume = step;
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
        assert!(run.worker.is_heard());
        run.fake.borrow_mut().is_silent = true;
        run.worker.look();
        assert!(run.worker.is_heard());
        run.fake.borrow_mut().is_silent = false;
        run.fake.borrow_mut().lists.connected.clear();
        run.hear("Disconnect_Result", "0 A");
        assert!(!run.worker.is_heard());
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
}
