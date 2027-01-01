//! What is listened to on the device: its audiobooks, where the listener is in each, its
//! music, and what is played of them, whatever is on the screen.

mod covers;
mod far;
mod files;
pub mod guest;
mod listening;
mod servers;

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use std::{io, mem};

use bathynomos_audio_core::book::{self, Book, Bookmark};
use bathynomos_audio_core::downloads::Progress;
use bathynomos_audio_core::library as library_of_servers;
use bathynomos_audio_core::server::Stop;
use bathynomos_audio_core::server::scoped::scope_of;
use bathynomos_kit::covers::AccountCovers;
use bathynomos_kit::files as kept_files;
use bathynomos_reader_core::server::Account;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Unit};
use tracing::warn;

use crate::app::Happening;
use crate::audio::covers::Covers;
use crate::audio::listening::now_after;
pub use crate::audio::listening::{Listening, Song};
use crate::audio::servers::Reach;
pub use crate::audio::servers::{Coming, Servers, part};
use crate::library::{self, Browse, Order};
use crate::pictures::Seen;
use crate::player::{Output, State};

const SECOND: Duration = Duration::from_secs(1);
/// How often the place of what is played is kept.
const EVERY: Duration = Duration::from_secs(60);
/// The sound that a timer stops is followed closely from then on: it fades.
const BEFORE_END: Duration = Duration::from_secs(12);

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Audiobook,
    Music,
}

/// An audiobook, or an album of music.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    pub kind: Kind,
    /// The same for as long as its files stay where they are, and its own in its kind.
    pub id: String,
    pub title: String,
    /// The artist of an album. Empty where it is not known.
    pub author: String,
    /// When its last file came, since 1970, in seconds.
    pub added: u64,
    /// In order: those of the book, which tells their chapters. A song is one of them.
    pub sounds: Vec<Sound>,
    pub book: Book,
}

/// Where a part of a record is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// In a file of the reader.
    Here(PathBuf),
    /// On a server, and on the device once it is copied.
    Far(Box<library_of_servers::Song>),
}

impl Record {
    /// Those that a server has.
    pub fn songs(&self) -> impl Iterator<Item = &library_of_servers::Song> {
        self.sounds.iter().filter_map(|it| match it {
            Sound::Here(_) => None,
            Sound::Far(song) => Some(&**song),
        })
    }
}

/// How much of a record can be heard without the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Here {
    Whole,
    Part,
    Nothing,
}

/// What became of what the listener chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    /// The player is open on it.
    Open,
    /// It is only on a server, and there is no network.
    Away,
    /// It is not there any more, or cannot be played.
    Gone,
}

/// Where the listener is in each, by its identifier.
struct Bookmarks {
    file: PathBuf,
    kept: BTreeMap<String, Bookmark>,
}

impl Bookmarks {
    pub fn open(file: PathBuf) -> io::Result<Self> {
        let kept = kept_files::read_undamaged(&file)?.unwrap_or_default();
        Ok(Self { file, kept })
    }

    /// Where the listener is in an album is not kept.
    pub fn of(&self, book: &Record) -> Option<&book::Place> {
        let kept = self.kept.get(&book.id).map(|it| &it.place);
        kept.filter(|_| book.kind == Kind::Audiobook)
    }

    pub fn forget(&mut self, book: &Record) {
        if self.kept.remove(&book.id).is_some() {
            self.write();
        }
    }

    /// Tells whether it is another place than the one that was kept, or a later time.
    pub fn keep(&mut self, book: &Record, place: book::Place) -> bool {
        // Nothing here plays faster yet.
        let bookmark = Bookmark { place, speed: 1.0 };
        let is_same = |it: &book::Place| {
            let place = &bookmark.place;
            it.heard >= place.heard
                && (&it.file, it.at, it.is_finished) == (&place.file, place.at, place.is_finished)
        };
        if self.of(book).is_some_and(is_same) {
            return false;
        }
        self.kept.insert(book.id.clone(), bookmark);
        self.write();
        true
    }

    fn write(&self) {
        if let Err(error) = kept_files::keep(&self.file, &self.kept) {
            warn!(%error, "the place in an audiobook is not kept");
        }
    }
}

/// Those that a thread found, until they are seen.
type Found = Arc<Mutex<Option<Vec<Arc<Record>>>>>;

/// Looks for those of a directory, and tells once they are there. What was read in their
/// files is kept in `known`.
fn read(
    kind: Kind,
    directory: PathBuf,
    known: PathBuf,
    happen: Sender<Happening>,
) -> io::Result<Found> {
    let found = Found::default();
    let give = Arc::clone(&found);
    thread::Builder::new()
        .name("sounds".to_owned())
        .spawn(move || {
            let records = files::read(kind, &directory, &known);
            let records = records.into_iter().map(Arc::new).collect();
            *give.lock().unwrap_or_else(PoisonError::into_inner) = Some(records);
            // The application may have ended.
            happen.send(Happening::Audio).ok();
        })?;
    Ok(found)
}

/// Where those of one kind are.
pub struct Place {
    pub directory: PathBuf,
    /// Those of its records.
    pub covers: Option<Arc<AccountCovers>>,
}

/// Those of one kind, and how they are seen.
struct Section {
    /// Those of the directory, once they are found, then as they are seen.
    found: Found,
    here: Option<Vec<Arc<Record>>>,
    /// Those of the servers.
    afar: Vec<Arc<Record>>,
    /// All of them, by title. They only change as they are seen, for a finger to find
    /// what it was put on. `None` while they are looked for.
    records: Option<Vec<Arc<Record>>>,
    covers: Covers,
    browse: Browse,
    /// The identifier of the one whose page is open.
    page: Option<String>,
    /// What the listener looks for among them.
    searched: Option<String>,
}

impl Section {
    fn open(
        kind: Kind,
        place: Place,
        known: PathBuf,
        reach: Reach,
        happen: &Sender<Happening>,
    ) -> io::Result<Self> {
        let order = match kind {
            Kind::Audiobook => Order::Titles,
            Kind::Music => Order::Authors,
        };
        Ok(Self {
            found: read(kind, place.directory, known, happen.clone())?,
            here: None,
            afar: Vec::new(),
            records: None,
            covers: Covers::new(place.covers, reach, happen.clone())?,
            browse: Browse {
                order,
                ..Browse::default()
            },
            page: None,
            searched: None,
        })
    }

    /// Takes those that were found meanwhile.
    fn settle(&mut self, afar: Option<Vec<Arc<Record>>>) {
        let found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        let found = { found }.take();
        if found.is_none() && afar.is_none() {
            return;
        }
        self.here = found.or(self.here.take());
        self.afar = afar.unwrap_or_else(|| mem::take(&mut self.afar));
        self.records = self.here.as_ref().map(|here| {
            let mut all: Vec<_> = here.iter().chain(&self.afar).cloned().collect();
            all.sort_by_cached_key(|it| library::by_title(&it.title));
            all
        });
    }

    fn at(&self, at: usize) -> Option<Arc<Record>> {
        self.records.as_ref()?.get(at).cloned()
    }
}

/// An audiobook that is under way.
pub struct Started {
    /// Its place among those of the device.
    pub at: usize,
    pub book: Arc<Record>,
    pub chapter: usize,
    /// When it was last listened to.
    pub heard: Timestamp,
    /// How much of it was, from 0 to 1.
    pub share: f64,
    pub left: Duration,
}

/// Where a server says that the listener is in a book, if its file is there.
fn place_of(book: &Record, stop: &Stop) -> Option<book::Place> {
    let at = if stop.is_finished {
        book.book.length()
    } else {
        stop.at
    };
    let place = book.book.place_at(at, stop.heard)?;
    Some(book::Place {
        is_finished: stop.is_finished,
        ..place
    })
}

/// Where the listener is in a book, for the server that has it.
fn stop_of(book: &Record, place: &book::Place) -> Option<Stop> {
    Some(Stop {
        shelf: book.songs().next()?.shelf.clone(),
        at: book.book.heard(place)?,
        length: book.book.length(),
        is_finished: place.is_finished,
        heard: place.heard,
    })
}

/// All that is in a record, in its order.
fn queue_of(record: &Arc<Record>) -> impl Iterator<Item = Song> + use<> {
    let record = Arc::clone(record);
    (0..record.sounds.len()).map(move |at| (Arc::clone(&record), at))
}

/// Whether a record, or one of its songs, has this in what it is called.
fn tells(record: &Record, text: &str) -> bool {
    let songs = record.songs().map(|it| &it.title);
    let mut names = [&record.title, &record.author].into_iter().chain(songs);
    names.any(|it| library::plain(it).contains(text))
}

/// What is over the pages.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    Player,
    /// Those of what is listened to, over its player.
    Chapters,
}

/// All that the reader listens to, whatever they do.
pub struct Audio {
    audiobooks: Section,
    music: Section,
    pub servers: Servers,
    /// There is no network.
    pub is_away: bool,
    bookmarks: Bookmarks,
    /// `None` where the device plays no sound.
    output: Option<Arc<dyn Output>>,
    happen: Sender<Happening>,
    pub listening: Option<Listening>,
    /// Whether its page is.
    pub is_open: bool,
    /// What is seen there.
    pub kind: Kind,
    pub over: Option<Over>,
    pub is_timer_open: bool,
    /// It is to be heard once something is connected.
    pub is_awaited: bool,
    /// When it was last looked at, and is to be next.
    looked: Instant,
    next: Instant,
    /// When its place was last kept.
    kept: Instant,
}

impl Audio {
    /// Looks for the audiobooks and the music in their places, and on the `servers`. What
    /// is known of them is in `kept`.
    pub fn open(
        (audiobooks, music): (Place, Place),
        servers: Servers,
        kept: &Path,
        output: Option<Arc<dyn Output>>,
        happen: &Sender<Happening>,
    ) -> io::Result<Self> {
        let now = Instant::now();
        Ok(Self {
            audiobooks: Section::open(
                Kind::Audiobook,
                audiobooks,
                kept.join("audiobooks.json"),
                servers.reach().clone(),
                happen,
            )?,
            music: Section::open(
                Kind::Music,
                music,
                kept.join("music.json"),
                servers.reach().clone(),
                happen,
            )?,
            servers,
            is_away: true,
            bookmarks: Bookmarks::open(kept.join("listened.json"))?,
            output,
            happen: happen.clone(),
            listening: None,
            is_open: false,
            kind: Kind::default(),
            over: None,
            is_timer_open: false,
            is_awaited: false,
            looked: now,
            next: now,
            kept: now,
        })
    }

    /// Whether the device plays what is listened to.
    pub fn is_there(&self) -> bool {
        self.output.is_some()
    }

    const fn of(&self, kind: Kind) -> &Section {
        match kind {
            Kind::Audiobook => &self.audiobooks,
            Kind::Music => &self.music,
        }
    }

    const fn section(&self) -> &Section {
        self.of(self.kind)
    }

    const fn section_mut(&mut self) -> &mut Section {
        match self.kind {
            Kind::Audiobook => &mut self.audiobooks,
            Kind::Music => &mut self.music,
        }
    }

    /// What the listener chose of those that are seen.
    pub const fn browse(&self) -> &Browse {
        &self.section().browse
    }

    pub const fn browse_mut(&mut self) -> &mut Browse {
        &mut self.section_mut().browse
    }

    /// Before it is drawn: what was found since the last time is there from now on.
    pub fn settle(&mut self) {
        let (given, stops) = self.servers.take().unzip();
        let (books, music) = given.map_or((None, None), |records| {
            let is_book = |it: &Arc<Record>| it.kind == Kind::Audiobook;
            let (books, music) = records.into_iter().partition(is_book);
            (Some(books), Some(music))
        });
        self.audiobooks.settle(books);
        self.music.settle(music);
        for (owner, stops) in stops.unwrap_or_default() {
            self.follow_places(&owner, &stops);
        }
    }

    /// The last place of a book wins, whatever the device: the listener goes to those that
    /// this server knows, and tells it the others.
    fn follow_places(&mut self, owner: &str, stops: &[Stop]) {
        for book in &self.audiobooks.afar {
            let shelf = book.songs().next().map(|it| &*it.shelf);
            let Some(shelf) = shelf.filter(|it| scope_of(it) == Some(owner)) else {
                continue;
            };
            let there = stops.iter().find(|it| it.shelf == shelf);
            let here = self.bookmarks.of(book);
            // A server does not tell less than a millisecond.
            let there_at = there.map(|it| it.heard.as_millisecond());
            let here_at = here.map(|it| it.heard.as_millisecond());
            match there {
                Some(stop) if there_at > here_at => {
                    let listening = self.listening.as_mut().filter(|it| it.is_of(book));
                    let is_same = |it: &Listening| it.book.is_same(&book.book);
                    let can_follow =
                        |it: &Listening| it.is_to_follow() && (is_same(it) || !it.is_playing());
                    if listening.as_deref().is_some_and(|it| !can_follow(it)) {
                        continue;
                    }
                    // The file where it is may still come.
                    let Some(place) = place_of(book, stop) else {
                        continue;
                    };
                    match listening {
                        Some(listening) if is_same(listening) => listening.follow(&place),
                        // Its server has other files since then: it starts again on them.
                        Some(_) => (self.listening, self.over) = (None, None),
                        None => {}
                    }
                    self.bookmarks.keep(book, place);
                }
                _ if here_at > there_at => {
                    if let Some(stop) = here.and_then(|it| stop_of(book, it)) {
                        self.servers.tell(stop);
                    }
                }
                _ => {}
            }
        }
    }

    /// Whether those of the kind that is seen are looked for, and none is there yet.
    pub fn is_looking(&self) -> bool {
        let records = self.section().records.as_ref();
        records.is_none_or(|it| it.is_empty() && self.has_servers() && self.servers.is_asking())
    }

    /// Whether the servers can have some of the kind that is seen.
    pub fn has_servers(&self) -> bool {
        self.servers.have_some(self.kind)
    }

    /// Whether there is none of the kind that is seen.
    pub fn is_empty(&self) -> bool {
        self.section().records.as_ref().is_none_or(Vec::is_empty)
    }

    /// What the listener looks for in what is seen.
    pub fn searched(&self) -> Option<&str> {
        self.section().searched.as_deref()
    }

    pub fn search(&mut self, text: &str) {
        self.section_mut().searched = Some(text.to_owned());
    }

    fn is_heard_from_here(&self, (record, at): &Song) -> bool {
        match record.sounds.get(*at) {
            Some(Sound::Here(_)) => true,
            Some(Sound::Far(song)) => self.servers.is_copied(&song.id),
            None => false,
        }
    }

    pub fn here(&self, record: &Arc<Record>) -> Here {
        let there = queue_of(record).filter(|it| self.is_heard_from_here(it));
        match there.count() {
            0 => Here::Nothing,
            count if count == record.sounds.len() => Here::Whole,
            _ => Here::Part,
        }
    }

    /// Those that the listener chose to see, in their order, each with its place among
    /// all those of its kind.
    pub fn shown(&self) -> Vec<(usize, Arc<Record>)> {
        let browse = self.browse();
        let searched = self.searched().map(library::plain);
        let is_shown = |record: &Arc<Record>| {
            // All that there is is searched.
            if let Some(text) = &searched {
                return tells(record, text);
            }
            let heard = self.heard(record);
            browse.shown.has(heard.is_some(), heard == Some(1.0))
                && (!browse.is_only_here || self.here(record) != Here::Nothing)
        };
        let records = self.section().records.iter().flatten().cloned();
        let shown = records.enumerate().filter(|(_, it)| is_shown(it));
        let mut shown: Vec<_> = shown.collect();
        shown.sort_by_cached_key(|(_, it)| library::by_title(&it.title));
        match (browse.order, self.kind) {
            (Order::Titles, _) => {}
            // The name of a group has no family in it.
            (Order::Authors, Kind::Music) => {
                shown.sort_by_cached_key(|(_, it)| library::by_title(&it.author));
            }
            (Order::Authors, Kind::Audiobook) => {
                shown.sort_by_cached_key(|(_, it)| library::by_family(&it.author));
            }
            (Order::Added, _) => shown.sort_by_key(|(_, it)| Reverse(it.added)),
            (Order::Read, _) => {
                shown.sort_by_key(|(_, it)| Reverse(self.bookmarks.of(it).map(|it| it.heard)));
            }
        }
        shown
    }

    /// The one whose page is open, with its place among all those of its kind.
    pub fn page(&self) -> Option<(usize, Arc<Record>)> {
        let page = self.section().page.as_ref()?;
        let mut records = self.section().records.iter().flatten().enumerate();
        let (at, record) = records.find(|(_, it)| it.id == *page)?;
        Some((at, Arc::clone(record)))
    }

    pub fn open_page(&mut self, at: usize) {
        self.section_mut().page = self.section().at(at).map(|it| it.id.clone());
    }

    /// Opens the page of the record that has this song. Tells whether it is there.
    pub fn open_page_of(&mut self, song: &str) -> bool {
        for kind in [Kind::Audiobook, Kind::Music] {
            let mut records = self.of(kind).records.iter().flatten();
            let record = records.find(|it| it.songs().any(|it| it.id == song));
            if let Some(id) = record.map(|it| it.id.clone()) {
                self.kind = kind;
                self.section_mut().page = Some(id);
                return true;
            }
        }
        false
    }

    /// How far the copies of a record are, once all of it was asked for.
    pub fn copied(&self, record: &Record) -> Option<Progress> {
        let songs = record.songs().map(|it| &*it.id);
        self.servers.copies().progress(songs)
    }

    /// The same for one of its sounds.
    pub fn copy_of(&self, sound: &Sound) -> Option<Progress> {
        match sound {
            Sound::Here(_) => Some(Progress::Done),
            Sound::Far(song) => self.servers.copies().progress([&*song.id]),
        }
    }

    /// Copies the record whose page is open.
    pub fn copy(&self) {
        if let Some((_, record)) = self.page() {
            let songs = record.songs().cloned();
            self.servers.downloads().add(songs.collect());
        }
    }

    /// Takes its copies away, whole or not.
    pub fn remove_copy(&self) {
        if let Some((_, record)) = self.page() {
            let songs = record.songs().map(|it| it.id.clone());
            self.servers.downloads().remove(songs.collect());
        }
    }

    /// The reader has these servers from now on, which may be [all](Servers::follow) of
    /// them. What comes from another is not heard any more.
    pub fn follow<'a>(
        &mut self,
        servers: impl Iterator<Item = &'a Account> + Clone,
        are_all: bool,
    ) {
        if !self.servers.follow(servers, are_all) {
            return;
        }
        let is_left = |it: &mut Listening| !self.servers.have(it.songs());
        if self.listening.take_if(is_left).is_some() {
            self.over = None;
        }
    }

    /// The chapter where the listener is in a book, and what is left of it.
    pub fn place_in(&self, book: &Record) -> Option<(usize, Duration)> {
        let place = self.bookmarks.of(book).filter(|it| !it.is_finished)?;
        let heard = book.book.heard(place)?;
        let left = book.book.length().saturating_sub(heard);
        Some((book.book.chapter_of(place).unwrap_or(0), left))
    }

    /// Marks the book whose page is open as listened to, or as not started. It is not
    /// played any more.
    pub fn mark(&mut self, is_heard: bool) {
        let Some((_, book)) = self.page() else {
            return;
        };
        self.listening.take_if(|it| it.is_of(&book));
        let now = now_after(self.bookmarks.of(&book).map(|it| it.heard));
        let last = book.book.files().iter().enumerate().next_back();
        let end = last.and_then(|(at, it)| book.book.place(at, it.length, now));
        let start = book.book.place(0, Duration::ZERO, now);
        // Its server has to know that it starts again.
        let is_told = book.songs().next().is_some();
        match if is_heard {
            end
        } else {
            start.filter(|_| is_told)
        } {
            Some(place) => self.keep(
                &book,
                book::Place {
                    is_finished: is_heard,
                    ..place
                },
            ),
            None => self.bookmarks.forget(&book),
        }
    }

    /// Whether this is what is heard now.
    pub fn plays(&self, record: &Record) -> bool {
        self.state_of(record) == Some(State::Playing)
    }

    /// Whether it goes on from where it was paused.
    pub fn is_paused(&self, record: &Record) -> bool {
        self.state_of(record) == Some(State::Paused)
    }

    fn state_of(&self, record: &Record) -> Option<State> {
        let listening = self.listening.as_ref().filter(|it| it.is_of(record));
        listening.map(|it| it.told().state)
    }

    /// The song that is played of this album.
    pub fn song_of(&self, album: &Record) -> Option<usize> {
        let listening = self.listening.as_ref().filter(|it| it.is_of(album));
        listening.map(|it| it.now().1)
    }

    pub fn cover(&self, record: &Arc<Record>, side: u32) -> Seen {
        self.of(record.kind).covers.get(record, side)
    }

    /// There is a network again.
    pub fn reconnect(&mut self) {
        self.servers.reconnect(self.is_open);
        for section in [&self.audiobooks, &self.music] {
            section.covers.retry();
        }
    }

    /// Forgets the covers that the last screen did not show.
    pub fn tidy(&self) {
        self.audiobooks.covers.tidy();
        self.music.covers.tidy();
    }

    /// How much of a book was listened to, from 0 to 1, once it is started.
    pub fn heard(&self, book: &Record) -> Option<f64> {
        let place = self.bookmarks.of(book)?;
        if place.is_finished {
            return Some(1.0);
        }
        let heard = book.book.heard(place)?;
        let length = book.book.length();
        // Only one that was finished is whole.
        let share = heard.as_secs_f64() / length.as_secs_f64().max(1.0);
        (!heard.is_zero()).then_some(share.min(0.99))
    }

    /// The audiobooks that were started and not finished, the last one heard first, each
    /// with its place among all of them.
    pub fn under_way(&self) -> Vec<Started> {
        if !self.is_there() {
            return Vec::new();
        }
        let books = self.audiobooks.records.iter().flatten().cloned();
        let started = books.enumerate().filter_map(|(at, book)| {
            let (chapter, left) = self.place_in(&book)?;
            let share = self.heard(&book)?;
            Some(Started {
                at,
                chapter,
                heard: self.bookmarks.of(&book)?.heard,
                share,
                left,
                book,
            })
        });
        let mut started: Vec<_> = started.collect();
        started.sort_by_key(|it| Reverse(it.heard));
        started
    }

    /// Whether a page of what is listened to is seen, whatever is under it.
    pub fn is_seen(&self) -> bool {
        self.is_open || self.over.is_some()
    }

    pub fn is_playing(&self) -> bool {
        self.listening.as_ref().is_some_and(Listening::is_playing)
    }

    /// Goes to the page that is under the one that is seen.
    pub fn go_back(&mut self) {
        match self.over {
            Some(Over::Chapters) => self.over = Some(Over::Player),
            Some(Over::Player) => {
                self.keep_place();
                self.over = None;
            }
            None if self.section().page.is_some() => self.section_mut().page = None,
            None if self.searched().is_some() => self.section_mut().searched = None,
            None => self.is_open = false,
        }
    }

    pub fn close(&mut self) {
        (self.is_open, self.over, self.is_timer_open) = (false, None, false);
        for section in [&mut self.audiobooks, &mut self.music] {
            (section.page, section.searched, section.browse.card) = (None, None, None);
        }
        self.kind = Kind::default();
    }

    /// Opens the player of this audiobook, where it was left or at this chapter.
    pub fn choose(&mut self, at: usize, chapter: Option<usize>) -> Chosen {
        let Some(book) = self.audiobooks.at(at) else {
            return Chosen::Gone;
        };
        let place = self.bookmarks.of(&book);
        let since = place.map(|it| it.heard);
        let start = place.map_or((0, Duration::ZERO), |place| book.book.resume(place));
        let wanted = chapter.and_then(|it| book.book.chapters().get(it));
        let first = wanted.map_or(start.0, |it| it.file);
        if self.is_away && !self.is_heard_from_here(&(Arc::clone(&book), first)) {
            return Chosen::Away;
        }
        let is_listened = |it: &Listening| it.is_of(&book) && it.book.is_same(&book.book);
        if !self.listening.as_ref().is_some_and(is_listened)
            && !self.start(queue_of(&book).collect(), start, since)
        {
            return Chosen::Gone;
        }
        if let Some((listening, chapter)) = self.listening.as_mut().zip(chapter) {
            listening.go_to_chapter(chapter);
        }
        self.over = Some(Over::Player);
        Chosen::Open
    }

    /// Opens the player of the album whose page is open, from this song, or from where it
    /// was paused, or else from the first that can be heard.
    pub fn choose_song(&mut self, at: Option<usize>) -> Chosen {
        let Some((_, album)) = self.page() else {
            return Chosen::Gone;
        };
        let paused = self.listening.as_ref().filter(|_| self.is_paused(&album));
        if at.is_none()
            && let Some(listening) = paused
        {
            if self.is_away && !self.is_heard_from_here(listening.now()) {
                return Chosen::Away;
            }
            self.over = Some(Over::Player);
            return Chosen::Open;
        }
        let queue = self.all_heard(queue_of(&album));
        let at = match at {
            Some(at) => queue.iter().position(|(_, song)| *song == at),
            None => Some(0),
        };
        match at {
            Some(at) => self.start_songs(queue, at),
            None => Chosen::Away,
        }
    }

    /// The same for all its songs in any order, or for all the music that is seen while no
    /// page is open.
    pub fn shuffle(&mut self) -> Chosen {
        let albums = match self.page() {
            Some((_, album)) => vec![album],
            None => self.shown().into_iter().map(|(_, it)| it).collect(),
        };
        let mut queue = self.all_heard(albums.iter().flat_map(queue_of));
        fastrand::shuffle(&mut queue);
        self.start_songs(queue, 0)
    }

    /// Those of these that can be heard now.
    fn all_heard(&self, songs: impl Iterator<Item = Song>) -> Vec<Song> {
        songs
            .filter(|it| !self.is_away || self.is_heard_from_here(it))
            .collect()
    }

    fn start_songs(&mut self, queue: Vec<Song>, at: usize) -> Chosen {
        if queue.is_empty() {
            return if self.is_away {
                Chosen::Away
            } else {
                Chosen::Gone
            };
        }
        if let Some(listening) = self.listening.as_mut().filter(|it| it.is_queue(&queue)) {
            listening.go_to_chapter(at);
        } else if !self.start(queue, (at, Duration::ZERO), None) {
            return Chosen::Gone;
        }
        self.over = Some(Over::Player);
        Chosen::Open
    }

    /// Listens to these from there, in place of what was listened to.
    fn start(
        &mut self,
        queue: Vec<Song>,
        start: (usize, Duration),
        since: Option<Timestamp>,
    ) -> bool {
        let Some(output) = self.output.clone() else {
            return false;
        };
        self.keep_place();
        let reach = self.servers.reach();
        match Listening::new(queue, start, since, reach, output, self.happen.clone()) {
            Ok(listening) => {
                self.listening = Some(listening);
                true
            }
            Err(error) => {
                warn!(%error, "nothing is played");
                false
            }
        }
    }

    /// Follows what is played now, sooner than it was to.
    pub fn look(&mut self) {
        let now = Instant::now();
        if !self.is_playing() {
            self.keep_time(now);
        }
        // It may be played without another word.
        self.next = now;
    }

    /// Waits for the device to be silent.
    pub fn end(self) {
        if let Some(listening) = self.listening {
            listening.end();
        }
    }

    /// When to look next at what is played: soon where its time `is_told` on the screen.
    pub fn next(&self, is_told: bool) -> Option<Instant> {
        let next = if is_told {
            self.next.min(self.looked + SECOND)
        } else {
            self.next
        };
        self.is_playing().then_some(next)
    }

    /// Follows what is played, and keeps its place now and then.
    pub fn keep_time(&mut self, now: Instant) {
        self.looked = now;
        if let Some(listening) = &mut self.listening {
            listening.keep_time(now);
            let left = listening.left();
            let left = left.map(|it| it.saturating_sub(BEFORE_END));
            let next = left.map_or(EVERY, |it| it.clamp(SECOND / 2, EVERY));
            self.next = now + next;
        }
        if now >= self.kept + EVERY || !self.is_playing() {
            self.keep_place();
        }
    }

    /// Plays what is listened to, once more or for the first time.
    pub fn play(&mut self) {
        if let Some(listening) = &mut self.listening {
            listening.play();
            let record = &listening.now().0;
            if record.kind == Kind::Audiobook {
                // They may have gone on from another device since.
                self.servers.ask_places(record);
            }
        }
    }

    pub fn keep_place(&mut self) {
        self.kept = Instant::now();
        if let Some(listening) = &mut self.listening
            && let Some(place) = listening.place()
        {
            listening.is_kept(place.heard);
            let book = Arc::clone(&listening.now().0);
            self.keep(&book, place);
        }
    }

    fn keep(&mut self, book: &Record, place: book::Place) {
        let stop = stop_of(book, &place);
        if self.bookmarks.keep(book, place)
            && let Some(stop) = stop
        {
            self.servers.tell(stop);
        }
    }

    /// The time at which the timer stops the sound.
    pub fn end_of_timer(listening: &Listening, zone: &TimeZone) -> Option<String> {
        let left = listening.left()?;
        let now = Timestamp::now().to_zoned(zone.clone());
        let end = now.saturating_add(SignedDuration::try_from(left).unwrap_or_default());
        // It moves a little with the pace of the sound, and is told to the minute.
        let end = end.round(Unit::Minute).unwrap_or(end);
        Some(end.strftime("%H:%M").to_string())
    }
}
