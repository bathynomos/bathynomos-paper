//! What the servers of the reader have to listen to, and what is copied of it. Those that
//! they linked for their books are asked too, without another word.

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_audio_core::book::Book;
use bathynomos_audio_core::downloads::{Copies, Download, Downloads, Progress};
use bathynomos_audio_core::library::{self, Album, Library, Song};
use bathynomos_audio_core::server::account::Account;
use bathynomos_audio_core::server::feeds::Feeds;
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_audio_core::server::scoped::scope_of;
use bathynomos_audio_core::server::{Error, Server, Stop, Trouble, audiobookshelf};
use bathynomos_kit::covers::{AccountCovers, Covers};
use bathynomos_kit::files;
use bathynomos_kit::servers::Account as _;
use bathynomos_reader_core::shelves::Shelves;
use bathynomos_sound::{Leave, Source, Stream};
use tracing::warn;

use super::{Kind, Record, Sound};
use super::{far, guest};
use crate::app::Happening;

/// The list of a server is not asked again before this long.
const FRESH: Duration = Duration::from_secs(300);
/// The same once one of them did not answer.
const AGAIN: Duration = Duration::from_secs(10);
/// The most that a cover is wide, in pixels: the player shows none larger.
const COVER: u32 = 800;

/// A server that the reader linked, by the owner of its account.
#[derive(Clone)]
struct Linked {
    owner: String,
    server: Arc<dyn Server>,
    covers: Option<Arc<AccountCovers>>,
}

/// What a server is linked with, and its owner among the shelves.
#[derive(PartialEq)]
struct Known {
    account: Account,
    reader: String,
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What gives a song, or a cover: its copy, or else its server.
#[derive(Clone)]
pub struct Reach {
    copies: Copies,
    linked: Arc<Mutex<Vec<Linked>>>,
}

impl Reach {
    /// No server, and no copy.
    #[cfg(test)]
    pub fn nowhere(directory: &Path) -> Self {
        let keys = Keyring::new(directory.join("keys"));
        let feeds = Arc::new(Feeds::open(directory.join("podcasts")));
        let downloads = Downloads::new(directory.join("copies"), COVER, keys, feeds);
        Self {
            copies: downloads.copies().clone(),
            linked: Arc::default(),
        }
    }

    fn linked(&self) -> Vec<Linked> {
        lock(&self.linked).clone()
    }

    /// The one that gives something this name.
    fn server_of(&self, name: &str) -> Option<Linked> {
        let owner = scope_of(name)?;
        lock(&self.linked)
            .iter()
            .find(|it| it.owner == owner)
            .cloned()
    }

    pub fn source(&self, song: &str) -> Arc<dyn Source> {
        Arc::new(Reached {
            reach: self.clone(),
            song: song.to_owned(),
        })
    }

    /// The cover that has this name, if the device has it.
    pub fn kept_cover(&self, name: &str) -> Option<Vec<u8>> {
        if let Some(copy) = self.copies.cover(name) {
            return fs::read(copy).ok();
        }
        // Its name changes with it.
        self.server_of(name)?.covers?.kept(name)
    }

    /// The same from its server; `None` when there is none.
    pub fn fetch_cover(&self, name: &str) -> io::Result<Option<Vec<u8>>> {
        let Some(Linked { server, covers, .. }) = self.server_of(name) else {
            return Ok(None);
        };
        let cover = server.cover(name, COVER).map_err(io_error)?;
        if let Some((covers, cover)) = covers.zip(cover.as_ref()) {
            covers.put(name, cover);
        }
        Ok(cover)
    }
}

/// A song, which may be copied between two times that it is played.
struct Reached {
    reach: Reach,
    song: String,
}

impl Source for Reached {
    fn open(&self, leave: &Leave) -> io::Result<Box<dyn Stream>> {
        if let Some(copy) = self.reach.copies.of(&self.song) {
            return copy.file.open(leave);
        }
        let linked = self.reach.server_of(&self.song);
        let server = linked.ok_or(io::ErrorKind::NotFound)?.server;
        let song = self.song.clone();
        let ask = move |start, length, version: Option<&str>| {
            let part = server.part(&song, start, length, version);
            part.map_err(io_error)
        };
        far::open(Arc::new(ask), leave)
    }

    /// Neither the copy nor the server tells it.
    fn extension(&self) -> Option<&str> {
        None
    }
}

/// A server that does not answer is told from a file that is of no use.
fn io_error(error: Error) -> io::Error {
    match Trouble::from(&error) {
        Trouble::Failed => io::Error::other(error),
        _ => io::Error::new(io::ErrorKind::NotConnected, error),
    }
}

/// All that the servers have, as far as it is known.
struct Given {
    records: Vec<Arc<Record>>,
    /// The last time that they were asked before this, by its number.
    round: u64,
    /// Some of them did not answer yet.
    is_asking: bool,
    /// Some of them did not, the last time.
    is_lacking: bool,
    /// Where the listener is in the books of those that told it, by their owners.
    stops: Stops,
}

pub type Stops = HashMap<String, Vec<Stop>>;

enum Order {
    /// Gathers what is known already.
    Gather,
    /// Asks the servers what they have, for the time that has this number. What they
    /// tell comes by this way.
    Ask(u64, Sender<Order>),
    /// What the server of this owner has, if it told it, for the time that has this
    /// number.
    Told(String, u64, Option<Vec<Song>>),
    /// Where the listener is in the books of this owner.
    Placed(String, Vec<Stop>),
}

pub struct Servers {
    downloads: Downloads,
    reach: Reach,
    covers: Option<Arc<Covers>>,
    known: Vec<Known>,
    /// The owner among the shelves of each address.
    owners: Arc<Mutex<HashMap<String, String>>>,
    lists: Lists,
    /// What was gathered since it was last taken.
    given: Arc<Mutex<Option<Given>>>,
    order: Sender<Order>,
    /// Where the listener stops, for each server to know it, by its owner.
    tellers: HashMap<String, Sender<Stop>>,
    asked: Option<Instant>,
    /// How many times they were asked.
    round: u64,
    /// They did not all answer yet.
    is_asking: bool,
    /// One of them did not, the last time.
    pub is_lacking: bool,
    /// The identifiers of the songs that are copied, and their [edition](Copies::edition).
    copied: (u64, HashSet<String>),
    /// Those that are to come, when they were last looked at.
    queue: Vec<String>,
    /// The identifiers of the songs of what was gathered.
    gathered: HashSet<String>,
    /// Nothing is removed before the servers are known.
    is_first: bool,
}

/// Where the last list of each server is kept.
#[derive(Clone)]
struct Lists(PathBuf);

impl Lists {
    fn file(&self, owner: &str) -> PathBuf {
        self.0.join(format!("{owner}.json"))
    }

    fn read(&self, owner: &str) -> Vec<Song> {
        let songs = files::read(&self.file(owner)).unwrap_or_else(|error| {
            warn!(%error, "the last list of a server is not read");
            None
        });
        songs.unwrap_or_default()
    }

    fn keep(&self, owner: &str, songs: &[Song]) {
        let kept = fs::create_dir_all(&self.0);
        if let Err(error) = kept.and_then(|()| files::keep(&self.file(owner), &songs)) {
            warn!(%error, "the list of a server is not kept");
        }
    }

    fn forget(&self, owner: &str) {
        match fs::remove_file(self.file(owner)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                warn!(%error, "the list of a server is left");
            }
            _ => {}
        }
    }
}

impl Servers {
    /// Those of these shelves, once they are [followed](Self::follow). What is copied and
    /// known of them is in `kept`.
    pub fn new(
        shelves: Arc<Shelves>,
        keys: Keyring,
        kept: &Path,
        covers: Option<Arc<Covers>>,
        happen: &Sender<Happening>,
    ) -> io::Result<Self> {
        let owners = Arc::<Mutex<HashMap<String, String>>>::default();
        let known = Arc::clone(&owners);
        let agent_of = move |address: &str| {
            let owner = lock(&known).get(address).cloned();
            shelves.agent(&owner.unwrap_or_default())
        };
        let keys = keys.through(Arc::new(agent_of));
        // The downloads take the podcasts too. Paper follows none.
        let feeds = Arc::new(Feeds::open(kept.join("podcasts")));
        let downloads = Downloads::new(kept.join("downloads-of-audio"), COVER, keys, feeds);
        let tell = happen.clone();
        downloads.watch(move || {
            // The application may have ended.
            tell.send(Happening::Copied).ok();
        });
        let reach = Reach {
            copies: downloads.copies().clone(),
            linked: Arc::default(),
        };
        let lists = Lists(kept.join("lists-of-audio"));
        let given = Arc::default();
        let (order, orders) = mpsc::channel();
        let gathering = Gathering {
            reach: reach.clone(),
            lists: lists.clone(),
            given: Arc::clone(&given),
            happen: happen.clone(),
            asking: HashMap::new(),
            lacking: HashSet::new(),
        };
        thread::Builder::new()
            .name("servers of audio".to_owned())
            .spawn(move || gathering.run(&orders))?;
        Ok(Self {
            downloads,
            reach,
            covers,
            known: Vec::new(),
            owners,
            lists,
            given,
            order,
            tellers: HashMap::new(),
            asked: None,
            round: 0,
            is_asking: false,
            is_lacking: false,
            copied: (0, HashSet::new()),
            queue: Vec::new(),
            gathered: HashSet::new(),
            is_first: true,
        })
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    pub fn copies(&self) -> &Copies {
        &self.reach.copies
    }

    pub fn downloads(&self) -> &Downloads {
        &self.downloads
    }

    pub fn are_any(&self) -> bool {
        !self.known.is_empty()
    }

    /// Whether some of them can have these: an Audiobookshelf has no music.
    pub fn have_some(&self, kind: Kind) -> bool {
        self.known.iter().any(|it| {
            let is_of_books = it.account.server == audiobookshelf::NAME;
            is_of_books == (kind == Kind::Audiobook)
        })
    }

    /// Tells the server that has this book where the listener is in it. It is told again
    /// once it answers, if it does not now.
    pub fn tell(&mut self, stop: Stop) {
        let Some(owner) = scope_of(&stop.shelf) else {
            return;
        };
        if !self.tellers.contains_key(owner) {
            let (teller, stops) = mpsc::channel();
            let reach = self.reach.clone();
            let told = thread::Builder::new()
                .name("places in audiobooks".to_owned())
                .spawn(move || tell_places(&reach, &stops));
            if let Err(error) = told {
                warn!(%error, "a server is not told where the listener is");
                return;
            }
            self.tellers.insert(owner.to_owned(), teller);
        }
        // Its thread ends after this, if at all.
        self.tellers[owner].send(stop).ok();
    }

    /// Asks the server that has this book where the listener is, if one does.
    pub fn ask_places(&self, book: &Record) {
        let linked = book
            .songs()
            .next()
            .and_then(|it| self.reach.server_of(&it.id));
        if let Some(Linked { owner, server, .. }) = linked {
            let back = self.order.clone();
            let asked = thread::Builder::new()
                .name("places of a server".to_owned())
                .spawn(move || give_places(&*server, owner, &back));
            if let Err(error) = asked {
                warn!(%error, "a server is not asked where the listener is");
            }
        }
    }

    /// The reader has these servers from now on. What was copied of others goes away, if
    /// these `are_all` those that they linked. Tells whether they are others.
    pub fn follow<'a>(
        &mut self,
        servers: impl Iterator<Item = &'a bathynomos_reader_core::server::Account>,
        are_all: bool,
    ) -> bool {
        let known = servers.filter_map(|it| {
            let of_books = it.jellyfin().cloned().map(Account::from);
            let account = of_books.or_else(|| guest::account_of(it.key_of_guest()?));
            Some(Known {
                account: account?,
                reader: it.owner(),
            })
        });
        let known: Vec<Known> = known.collect();
        if !self.is_first && known == self.known {
            return false;
        }
        let accounts: Vec<Account> = known.iter().map(|it| it.account.clone()).collect();
        let addresses = accounts.iter().zip(&known);
        *lock(&self.owners) = addresses
            .map(|(it, known)| (it.address.clone(), known.reader.clone()))
            .collect();
        let linked = accounts.iter().map(|it| Linked {
            owner: it.owner(),
            server: it.open(self.downloads.keys()),
            covers: self.covers.as_ref().map(|all| all.of(&it.owner())),
        });
        let before = std::mem::replace(&mut *lock(&self.reach.linked), linked.collect());
        if self.is_first && are_all {
            self.downloads.keep_only(&accounts);
        }
        self.downloads.be(&accounts);
        for left in before {
            if accounts.iter().all(|it| it.owner() != left.owner) {
                self.forget(&left.owner);
            }
        }
        self.tellers
            .retain(|owner, _| accounts.iter().any(|it| it.owner() == *owner));
        let is_left = |it: &Known| {
            accounts
                .iter()
                .all(|other| other.owner() != it.account.owner())
        };
        for left in std::mem::take(&mut self.known).into_iter().filter(is_left) {
            // Nothing leads to its server any more: only what the device has goes away.
            drop(left.account.sign_out(self.downloads.keys()));
        }
        // One that was just linked is asked at once, the others once they are looked at.
        let is_new = !self.is_first && !known.is_empty();
        (self.known, self.is_first, self.asked) = (known, false, None);
        self.order.send(Order::Gather).ok();
        if is_new {
            self.ask();
        }
        true
    }

    fn forget(&self, owner: &str) {
        self.downloads.forget(owner);
        self.lists.forget(owner);
        if let Some(covers) = &self.covers
            && let Err(error) = covers.remove(owner)
        {
            warn!(%error, "the covers of a server are left");
        }
    }

    /// Asks what they have, unless they were just asked.
    pub fn ask(&mut self) {
        let lasts = if self.is_lacking { AGAIN } else { FRESH };
        let is_fresh = self.asked.is_some_and(|it| it.elapsed() < lasts);
        if self.are_any() && !is_fresh {
            (self.asked, self.is_asking) = (Some(Instant::now()), true);
            self.round += 1;
            let order = Order::Ask(self.round, self.order.clone());
            // The thread only ends after this.
            self.order.send(order).ok();
        }
    }

    /// There is a network again.
    pub fn reconnect(&mut self, is_seen: bool) {
        for linked in self.reach.linked() {
            self.downloads.resume(&linked.owner);
        }
        self.asked = None;
        if is_seen {
            self.ask();
        }
    }

    /// Takes what was gathered since the last time.
    pub fn take(&mut self) -> Option<(Vec<Arc<Record>>, Stops)> {
        let given = lock(&self.given).take()?;
        let songs = given.records.iter().flat_map(|it| it.songs());
        self.gathered = songs.map(|it| it.id.clone()).collect();
        self.is_asking = given.is_asking || given.round < self.round;
        self.is_lacking = given.is_lacking;
        Some((given.records, given.stops))
    }

    pub fn is_asking(&self) -> bool {
        self.is_asking
    }

    pub fn is_copied(&self, song: &str) -> bool {
        self.copied.1.contains(song)
    }

    /// Whether something was asked to be copied, whatever became of it.
    pub fn has_downloads(&self) -> bool {
        !self.copied.1.is_empty() || !self.reach.copies.all().is_empty()
    }

    /// Something came, or was asked for. Tells whether it is more than a part of a song.
    pub fn look_at_copies(&mut self) -> bool {
        let (edition, queue) = (self.reach.copies.edition(), self.reach.copies.queue());
        let is_same = edition == self.copied.0 && queue == self.queue;
        if edition != self.copied.0 {
            let copied: HashSet<String> = self.reach.copies.ids().into_iter().collect();
            // What only the device had may be gone with its copy.
            let is_less = !self.copied.1.is_subset(&copied);
            self.copied = (edition, copied);
            if is_less || !self.copied.1.is_subset(&self.gathered) {
                self.order.send(Order::Gather).ok();
            }
        }
        self.queue = queue;
        !is_same
    }

    /// Whether something of this album is still to come.
    pub fn awaits(&self, album: &[String]) -> bool {
        self.queue.iter().any(|it| album.contains(it))
    }

    /// Whether all these servers are still linked, by their songs.
    pub fn have<'a>(&self, mut songs: impl Iterator<Item = &'a Song>) -> bool {
        let linked = lock(&self.reach.linked);
        songs.all(|it| scope_of(&it.id).is_some_and(|its| linked.iter().any(|it| it.owner == its)))
    }

    /// Puts this album before the one that comes before it on its server.
    pub fn move_up(&self, album: &[String]) {
        let albums = self.albums();
        let mut albums: Vec<Vec<String>> = albums
            .iter()
            .map(|it| it.awaited().map(|it| it.song.id.clone()).collect())
            .filter(|it: &Vec<String>| !it.is_empty())
            .collect();
        let is_it = |it: &Vec<String>| it.iter().any(|id| album.contains(id));
        let Some(at) = albums.iter().position(is_it) else {
            return;
        };
        let server = |it: &Vec<String>| it.first().and_then(|id| scope_of(id)).map(str::to_owned);
        let its = server(&albums[at]);
        if let Some(before) = albums[..at].iter().rposition(|it| server(it) == its) {
            albums.swap(at, before);
            albums.retain(|it| server(it) == its);
            self.downloads.put_first(albums.concat());
        }
    }

    /// Copies what is left of this album before all that comes from its server.
    pub fn put_first(&self, album: &[String]) {
        let queue = self.reach.copies.queue().into_iter();
        let songs = queue.filter(|it| album.contains(it));
        self.downloads.put_first(songs.collect());
    }

    /// What is asked to be copied, album by album, in the order in which it comes.
    pub fn albums(&self) -> Vec<Coming> {
        let all = self.reach.copies.all();
        let ids = all.iter().zip(0_usize..);
        let turns: HashMap<String, usize> = ids.map(|(it, at)| (it.song.id.clone(), at)).collect();
        let queue = self.reach.copies.queue();
        let places: HashMap<&str, usize> = queue.iter().map(String::as_str).zip(0..).collect();
        let mut all: HashMap<String, Download> =
            all.into_iter().map(|it| (it.song.id.clone(), it)).collect();
        let songs: Vec<Song> = all.values().map(|it| it.song.clone()).collect();
        let albums = records(songs).into_iter().map(|record| {
            let songs = record.songs().filter_map(|it| all.remove(&it.id));
            let songs: Vec<Download> = songs.collect();
            // Those that still come are in the order of the queue, then the others.
            let turn = songs.iter().map(|it| {
                let id = &*it.song.id;
                let place = places.get(id);
                (place.is_none(), *place.or(turns.get(id)).unwrap_or(&0))
            });
            (
                turn.min(),
                Coming {
                    record: Arc::new(record),
                    songs,
                },
            )
        });
        let mut albums: Vec<_> = albums.collect();
        albums.sort_by_key(|(turn, _)| *turn);
        albums.into_iter().map(|(_, it)| it).collect()
    }
}

/// An album that was asked for, whole or not.
pub struct Coming {
    pub record: Arc<Record>,
    pub songs: Vec<Download>,
}

impl Coming {
    pub fn ids(&self) -> Vec<String> {
        self.songs.iter().map(|it| it.song.id.clone()).collect()
    }

    pub fn there(&self) -> impl Iterator<Item = &Download> {
        self.songs.iter().filter(|it| it.progress == Progress::Done)
    }

    /// The one that gives it.
    pub fn server(&self) -> Option<&str> {
        scope_of(&self.songs.first()?.song.id)
    }

    /// Those that the queue has.
    pub fn awaited(&self) -> impl Iterator<Item = &Download> {
        self.songs.iter().filter(|it| {
            matches!(
                it.progress,
                Progress::Waiting | Progress::WaitingForWifi | Progress::Copying(_)
            )
        })
    }

    /// Those that will not come by themselves.
    pub fn has_failed(&self) -> bool {
        self.awaited().next().is_none() && self.there().count() < self.songs.len()
    }

    pub fn is_paused(&self) -> bool {
        let mut awaited = self.awaited().peekable();
        awaited.peek().is_some() && awaited.all(|it| it.is_paused)
    }

    /// The one that comes now, by its place.
    pub fn current(&self) -> Option<usize> {
        let mut songs = self.songs.iter();
        songs.position(|it| matches!(it.progress, Progress::Copying(_)))
    }

    /// How much of it is there, from 0 to 1.
    pub fn share(&self) -> f64 {
        let there: f64 = self.songs.iter().map(part).sum();
        there / self.songs.len().max(1) as f64
    }

    /// In bytes, of the songs that are there.
    pub fn size(&self) -> u64 {
        self.there().filter_map(|it| it.size).sum()
    }
}

/// How much of a song is there, from 0 to 1.
pub fn part(download: &Download) -> f64 {
    match download.progress {
        Progress::Done => 1.0,
        Progress::Copying(part) => part,
        _ => 0.0,
    }
}

/// Asks where the listener is, and gives it once it is told.
fn give_places(server: &dyn Server, owner: String, back: &Sender<Order>) {
    match server.stops() {
        // The application may have ended.
        Ok(stops) => {
            back.send(Order::Placed(owner, stops)).ok();
        }
        Err(error) => warn!(%error, "a server does not tell where the listener is"),
    }
}

/// Tells a server the last of the places that are to be told.
fn tell_places(reach: &Reach, stops: &Receiver<Stop>) {
    while let Ok(first) = stops.recv() {
        let mut last = HashMap::new();
        for stop in [first].into_iter().chain(stops.try_iter()) {
            last.insert(stop.shelf.clone(), stop);
        }
        for stop in last.into_values() {
            if let Some(Linked { server, .. }) = reach.server_of(&stop.shelf)
                && let Err(error) = server.stop_at(&stop)
            {
                warn!(%error, "a server is not told where the listener is");
            }
        }
    }
}

struct Gathering {
    reach: Reach,
    lists: Lists,
    given: Arc<Mutex<Option<Given>>>,
    happen: Sender<Happening>,
    /// The owners of those that did not answer yet, with the last time that they were
    /// asked, and of those that failed to.
    asking: HashMap<String, u64>,
    lacking: HashSet<String>,
}

impl Gathering {
    fn run(mut self, orders: &Receiver<Order>) {
        let mut round = 0;
        for order in orders {
            let mut stops = Stops::new();
            match order {
                Order::Gather => {}
                Order::Ask(number, back) => {
                    round = number;
                    self.ask(round, &back);
                }
                Order::Told(owner, number, told) => self.learn(owner, number, told),
                Order::Placed(owner, told) => {
                    stops.insert(owner, told);
                }
            }
            let linked: HashSet<_> = self.reach.linked().into_iter().map(|it| it.owner).collect();
            self.asking.retain(|it, _| linked.contains(it));
            self.lacking.retain(|it| linked.contains(it));
            let records = self.gather();
            let mut given = lock(&self.given);
            // Those that nobody took yet still hold.
            for (owner, before) in given.take().into_iter().flat_map(|it| it.stops) {
                stops.entry(owner).or_insert(before);
            }
            *given = Some(Given {
                records,
                round,
                is_asking: !self.asking.is_empty(),
                is_lacking: !self.lacking.is_empty(),
                stops,
            });
            drop(given);
            // The application may have ended.
            self.happen.send(Happening::Audio).ok();
        }
    }

    /// Asks each server for its list, all at once: one that says nothing holds no other.
    fn ask(&mut self, round: u64, back: &Sender<Order>) {
        for Linked { owner, server, .. } in self.reach.linked() {
            self.asking.insert(owner.clone(), round);
            let (asked, back) = (owner.clone(), back.clone());
            let thread = thread::Builder::new()
                .name("list of a server".to_owned())
                .spawn(move || {
                    let told = server.songs();
                    let told = told.inspect_err(|error| {
                        warn!(%error, "a server does not tell what it has");
                    });
                    let has_told = told.is_ok();
                    // The application may have ended.
                    back.send(Order::Told(asked.clone(), round, told.ok())).ok();
                    if has_told {
                        give_places(&*server, asked, &back);
                    }
                });
            if let Err(error) = thread {
                warn!(%error, "a server is not asked what it has");
                self.learn(owner, round, None);
            }
        }
    }

    fn learn(&mut self, owner: String, round: u64, told: Option<Vec<Song>>) {
        // It was asked again since, by another way or with another key.
        if self.asking.get(&owner) != Some(&round) {
            return;
        }
        self.asking.remove(&owner);
        match told {
            Some(songs) => {
                self.lacking.remove(&owner);
                // The reader may have left it meanwhile.
                if self.reach.linked().iter().any(|it| it.owner == owner) {
                    self.lists.keep(&owner, &songs);
                }
            }
            None => {
                self.lacking.insert(owner);
            }
        }
    }

    /// What the last lists tell, and what is copied that they do not have any more.
    fn gather(&self) -> Vec<Arc<Record>> {
        let mut all = Vec::new();
        for Linked { owner, .. } in self.reach.linked() {
            let mut songs = self.lists.read(&owner);
            let known: HashSet<&str> = songs.iter().map(|it| &*it.id).collect();
            let copied = self.reach.copies.songs(&owner).into_iter();
            let left: Vec<_> = copied.filter(|it| !known.contains(&*it.id)).collect();
            songs.extend(left);
            all.extend(records(songs));
        }
        all.into_iter().map(Arc::new).collect()
    }
}

/// These songs, album by album: those of a book are not mixed with the others.
fn records(songs: Vec<Song>) -> Vec<Record> {
    let (books, music): (Vec<_>, Vec<_>) = songs
        .into_iter()
        .partition(|it| it.kind == library::Kind::Book);
    let of = |songs, kind| {
        let albums = Library::new(songs).albums.into_iter();
        albums.map(move |album| record(album, kind))
    };
    let books = of(books, Kind::Audiobook);
    books.chain(of(music, Kind::Music)).collect()
}

fn record(album: Album, kind: Kind) -> Record {
    let added = album.songs.iter().filter_map(|it| it.added).max();
    let by = album.songs.iter().find_map(|it| it.album_artist.clone());
    let book = Book::from(&album);
    // Songs outside any album.
    let title = match &album.songs[..] {
        [song] => Some(song.title.clone()),
        _ => by.clone().or_else(|| album.artist.clone()),
    };
    let title = album.title.or(title);
    let songs = album.songs.into_iter().map(|it| Sound::Far(Box::new(it)));
    Record {
        kind,
        id: album.id,
        title: title.unwrap_or_default(),
        author: album.artist.or(by).unwrap_or_default(),
        added: added.map_or(0, |it| u64::try_from(it.as_second()).unwrap_or(0)),
        sounds: songs.collect(),
        book,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn song(id: &str, kind: library::Kind, album: &str, track: u32) -> Song {
        Song {
            id: format!("owner/{id}"),
            kind,
            title: id.to_owned(),
            album: Some(album.to_owned()),
            album_artist: Some("Ada Morel".to_owned()),
            track: Some(track),
            length: Duration::from_secs(60),
            ..Song::default()
        }
    }

    #[test]
    fn the_songs_make_albums_in_their_order_and_apart_from_the_books() {
        let songs = vec![
            song("quay", library::Kind::Music, "Harbour", 2),
            song("storm", library::Kind::Music, "Harbour", 1),
            song("one", library::Kind::Book, "Harbour", 1),
        ];
        let records = records(songs);
        let told = records.iter().map(|it| {
            let songs: Vec<_> = it.songs().map(|it| &*it.title).collect();
            (it.kind, &*it.title, &*it.author, songs)
        });
        assert_eq!(
            told.collect::<Vec<_>>(),
            [
                (Kind::Audiobook, "Harbour", "Ada Morel", vec!["one"]),
                (Kind::Music, "Harbour", "Ada Morel", vec!["storm", "quay"]),
            ]
        );
        assert_ne!(records[0].id, records[1].id);
    }
}
