//! What is listened to on the device: its audiobooks, where the listener is in each, its
//! music, and what is played of them, whatever is on the screen.

mod covers;
mod far;
mod files;
mod listening;

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_audio_core::book::{self, Book, Bookmark};
use bathynomos_kit::covers::AccountCovers;
use bathynomos_kit::files as kept_files;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Unit};
use tracing::warn;

use crate::app::Happening;
use crate::audio::covers::Covers;
pub use crate::audio::listening::{Listening, Song};
use crate::library::{self, Browse, Order};
use crate::pictures::Seen;
use crate::player::Output;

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
    pub files: Vec<PathBuf>,
    pub book: Book,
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

    pub fn of(&self, book: &Record) -> Option<&book::Place> {
        self.kept.get(&book.id).map(|it| &it.place)
    }

    pub fn forget(&mut self, book: &Record) {
        if self.kept.remove(&book.id).is_some() {
            self.write();
        }
    }

    pub fn keep(&mut self, book: &Record, place: book::Place) {
        // Nothing here plays faster yet.
        let bookmark = Bookmark { place, speed: 1.0 };
        let is_same = |it: &book::Place| {
            let place = &bookmark.place;
            (&it.file, it.at, it.is_finished) == (&place.file, place.at, place.is_finished)
        };
        if self.of(book).is_some_and(is_same) {
            return;
        }
        self.kept.insert(book.id.clone(), bookmark);
        self.write();
    }

    fn write(&self) {
        if let Err(error) = kept_files::keep(&self.file, &self.kept) {
            warn!(%error, "the place in an audiobook is not kept");
        }
    }
}

/// Those of a directory, once they are known.
#[derive(Default)]
struct Shelf {
    records: Mutex<Option<Vec<Arc<Record>>>>,
}

impl Shelf {
    /// Looks for them in this directory, and tells once they are there. What was read in
    /// their files is kept in `known`.
    pub fn read(
        kind: Kind,
        directory: PathBuf,
        known: PathBuf,
        happen: Sender<Happening>,
    ) -> io::Result<Arc<Self>> {
        let shelf = Arc::new(Self::default());
        let read = Arc::clone(&shelf);
        thread::Builder::new()
            .name("sounds".to_owned())
            .spawn(move || {
                let records = files::read(kind, &directory, &known);
                let records = records.into_iter().map(Arc::new).collect();
                *read.records.lock().unwrap_or_else(PoisonError::into_inner) = Some(records);
                // The application may have ended.
                happen.send(Happening::Audio).ok();
            })?;
        Ok(shelf)
    }

    /// By title. `None` while they are looked for.
    pub fn records(&self) -> Option<Vec<Arc<Record>>> {
        let records = self.records.lock().unwrap_or_else(PoisonError::into_inner);
        records.clone()
    }
}

/// Where those of one kind are.
pub struct Place {
    pub directory: PathBuf,
    /// Those of its records.
    pub covers: Option<Arc<AccountCovers>>,
}

/// Those of one kind, and how they are seen.
struct Section {
    shelf: Arc<Shelf>,
    covers: Covers,
    browse: Browse,
    /// The identifier of the one whose page is open.
    page: Option<String>,
}

impl Section {
    fn open(
        kind: Kind,
        place: Place,
        known: PathBuf,
        happen: &Sender<Happening>,
    ) -> io::Result<Self> {
        let order = match kind {
            Kind::Audiobook => Order::Titles,
            Kind::Music => Order::Authors,
        };
        Ok(Self {
            shelf: Shelf::read(kind, place.directory, known, happen.clone())?,
            covers: Covers::new(place.covers, happen.clone())?,
            browse: Browse {
                order,
                ..Browse::default()
            },
            page: None,
        })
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

/// All that is in a record, in its order.
fn queue_of(record: &Arc<Record>) -> Vec<Song> {
    let files = 0..record.files.len();
    files.map(|at| (Arc::clone(record), at)).collect()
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
    /// Looks for the audiobooks and the music in their places. What is known of them is
    /// in `kept`.
    pub fn open(
        (audiobooks, music): (Place, Place),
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
                happen,
            )?,
            music: Section::open(Kind::Music, music, kept.join("music.json"), happen)?,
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

    /// Those that the listener chose to see, in their order, each with its place among
    /// all those of its kind. `None` while they are looked for.
    pub fn shown(&self) -> Option<Vec<(usize, Arc<Record>)>> {
        let browse = self.browse();
        let records = self.section().shelf.records()?.into_iter().enumerate();
        let is_shown = |record: &Record| {
            let heard = self.heard(record);
            browse.shown.has(heard.is_some(), heard == Some(1.0))
        };
        let mut shown: Vec<_> = records.filter(|(_, it)| is_shown(it)).collect();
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
        Some(shown)
    }

    /// The one whose page is open, with its place among all those of its kind.
    pub fn page(&self) -> Option<(usize, Arc<Record>)> {
        let page = self.section().page.as_ref()?;
        let mut records = self.section().shelf.records()?.into_iter().enumerate();
        records.find(|(_, it)| it.id == *page)
    }

    pub fn open_page(&mut self, at: usize) {
        let records = self.section().shelf.records();
        self.section_mut().page = records.and_then(|it| Some(it.get(at)?.id.clone()));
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
        let last = book.book.files().iter().enumerate().next_back();
        let end = last.and_then(|(at, it)| book.book.place(at, it.length, Timestamp::now()));
        match end.filter(|_| is_heard) {
            Some(end) => {
                let place = book::Place {
                    is_finished: true,
                    ..end
                };
                self.bookmarks.keep(&book, place);
            }
            None => self.bookmarks.forget(&book),
        }
    }

    /// The song that is played of this album.
    pub fn song_of(&self, album: &Record) -> Option<usize> {
        let listening = self.listening.as_ref().filter(|it| it.is_of(album));
        listening.map(|it| it.now().1)
    }

    pub fn cover(&self, record: &Arc<Record>, side: u32) -> Seen {
        self.of(record.kind).covers.get(record, side)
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
        let books = self.audiobooks.shelf.records().unwrap_or_default();
        let started = books.into_iter().enumerate().filter_map(|(at, book)| {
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
            None => self.is_open = false,
        }
    }

    pub fn close(&mut self) {
        (self.is_open, self.over, self.is_timer_open) = (false, None, false);
        for section in [&mut self.audiobooks, &mut self.music] {
            (section.page, section.browse.card) = (None, None);
        }
        self.kind = Kind::default();
    }

    /// Opens the player of this audiobook, where it was left or at this chapter. Tells
    /// whether it is there.
    pub fn choose(&mut self, at: usize, chapter: Option<usize>) -> bool {
        let books = self.audiobooks.shelf.records();
        let Some(book) = books.and_then(|it| it.get(at).cloned()) else {
            return false;
        };
        let is_listened = self.listening.as_ref().is_some_and(|it| it.is_of(&book));
        if !is_listened {
            let place = self.bookmarks.of(&book);
            let start = place.map_or((0, Duration::ZERO), |place| book.book.resume(place));
            if !self.start(queue_of(&book), start) {
                return false;
            }
        }
        if let Some((listening, chapter)) = self.listening.as_mut().zip(chapter) {
            listening.go_to_chapter(chapter);
        }
        self.over = Some(Over::Player);
        true
    }

    /// Opens the player of the album whose page is open, from this song. Tells whether
    /// it is there.
    pub fn choose_song(&mut self, at: usize) -> bool {
        let Some((_, album)) = self.page() else {
            return false;
        };
        self.start_songs(queue_of(&album), at)
    }

    /// The same for all its songs in any order, or for all the music while no page is
    /// open.
    pub fn shuffle(&mut self) -> bool {
        let albums = match self.page() {
            Some((_, album)) => vec![album],
            None => self.music.shelf.records().unwrap_or_default(),
        };
        let mut queue: Vec<_> = albums.iter().flat_map(queue_of).collect();
        fastrand::shuffle(&mut queue);
        self.start_songs(queue, 0)
    }

    fn start_songs(&mut self, queue: Vec<Song>, at: usize) -> bool {
        if at >= queue.len() {
            return false;
        }
        if let Some(listening) = self.listening.as_mut().filter(|it| it.is_queue(&queue)) {
            listening.go_to_chapter(at);
        } else if !self.start(queue, (at, Duration::ZERO)) {
            return false;
        }
        self.over = Some(Over::Player);
        true
    }

    /// Listens to these from there, in place of what was listened to.
    fn start(&mut self, queue: Vec<Song>, start: (usize, Duration)) -> bool {
        let Some(output) = self.output.clone() else {
            return false;
        };
        self.keep_place();
        match Listening::new(queue, start, output, self.happen.clone()) {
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

    pub fn keep_place(&mut self) {
        self.kept = Instant::now();
        if let Some(listening) = &self.listening
            && let Some(place) = listening.place()
        {
            self.bookmarks.keep(&listening.now().0, place);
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
