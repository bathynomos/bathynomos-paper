//! What is listened to on the device: its audiobooks, where the listener is in each, and
//! the one that is played, whatever is on the screen.

mod covers;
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

use bathynomos_audio_core::book::{Book, Bookmark, Place};
use bathynomos_kit::covers::AccountCovers;
use bathynomos_kit::files as kept_files;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp, Unit};
use tracing::warn;

use crate::app::Happening;
use crate::audio::covers::Covers;
pub use crate::audio::listening::Listening;
use crate::library::{self, Browse, Order};
use crate::pictures::Seen;
use crate::player::Output;

const SECOND: Duration = Duration::from_secs(1);
/// How often the place of what is played is kept.
const EVERY: Duration = Duration::from_secs(60);
/// The sound that a timer stops is followed closely from then on: it fades.
const BEFORE_END: Duration = Duration::from_secs(12);

/// One that can be listened to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Audiobook {
    /// The same for as long as its files stay where they are.
    pub id: String,
    pub title: String,
    /// Empty where it is not known.
    pub author: String,
    /// When its last file came, since 1970, in seconds.
    pub added: u64,
    /// In order: those of the book, which tells their chapters.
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

    pub fn of(&self, book: &Audiobook) -> Option<&Place> {
        self.kept.get(&book.id).map(|it| &it.place)
    }

    pub fn forget(&mut self, book: &Audiobook) {
        if self.kept.remove(&book.id).is_some() {
            self.write();
        }
    }

    pub fn keep(&mut self, book: &Audiobook, place: Place) {
        // Nothing here plays faster yet.
        let bookmark = Bookmark { place, speed: 1.0 };
        let is_same = |it: &Place| {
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

/// The audiobooks of a directory, once they are known.
#[derive(Default)]
struct Shelf {
    books: Mutex<Option<Vec<Arc<Audiobook>>>>,
}

impl Shelf {
    /// Looks for them in this directory, and tells once they are there. What was read in
    /// their files is kept in `known`.
    pub fn read(
        directory: PathBuf,
        known: PathBuf,
        happen: Sender<Happening>,
    ) -> io::Result<Arc<Self>> {
        let shelf = Arc::new(Self::default());
        let read = Arc::clone(&shelf);
        thread::Builder::new()
            .name("audiobooks".to_owned())
            .spawn(move || {
                let books = files::read(&directory, &known);
                let books = books.into_iter().map(Arc::new).collect();
                *read.books.lock().unwrap_or_else(PoisonError::into_inner) = Some(books);
                // The application may have ended.
                happen.send(Happening::Audio).ok();
            })?;
        Ok(shelf)
    }

    /// By title. `None` while they are looked for.
    pub fn books(&self) -> Option<Vec<Arc<Audiobook>>> {
        let books = self.books.lock().unwrap_or_else(PoisonError::into_inner);
        books.clone()
    }
}

/// An audiobook that is under way.
pub struct Started {
    /// Its place among those of the device.
    pub at: usize,
    pub book: Arc<Audiobook>,
    pub chapter: usize,
    /// When it was last listened to.
    pub heard: Timestamp,
    /// How much of it was, from 0 to 1.
    pub share: f64,
    pub left: Duration,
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
    shelf: Arc<Shelf>,
    bookmarks: Bookmarks,
    covers: Covers,
    /// `None` where the device plays no sound.
    output: Option<Arc<dyn Output>>,
    happen: Sender<Happening>,
    pub listening: Option<Listening>,
    /// Whether the page of the audiobooks is.
    pub is_open: bool,
    /// What the listener chose of them.
    pub browse: Browse,
    /// The identifier of the one whose page is open.
    page: Option<String>,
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
    /// Looks for the audiobooks of this directory. What is known of them is in `kept`,
    /// and their covers with the others.
    pub fn open(
        directory: PathBuf,
        kept: &Path,
        covers: Option<Arc<AccountCovers>>,
        output: Option<Arc<dyn Output>>,
        happen: &Sender<Happening>,
    ) -> io::Result<Self> {
        let now = Instant::now();
        Ok(Self {
            shelf: Shelf::read(directory, kept.join("audiobooks.json"), happen.clone())?,
            bookmarks: Bookmarks::open(kept.join("listened.json"))?,
            covers: Covers::new(covers, happen.clone())?,
            output,
            happen: happen.clone(),
            listening: None,
            is_open: false,
            browse: Browse {
                order: Order::Titles,
                ..Browse::default()
            },
            page: None,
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

    pub fn books(&self) -> Option<Vec<Arc<Audiobook>>> {
        self.shelf.books()
    }

    /// Those that the listener chose to see, in their order, each with its place among
    /// all of them. `None` while they are looked for.
    pub fn shown(&self) -> Option<Vec<(usize, Arc<Audiobook>)>> {
        let books = self.books()?.into_iter().enumerate();
        let is_shown = |book: &Audiobook| {
            let heard = self.heard(book);
            self.browse.shown.has(heard.is_some(), heard == Some(1.0))
        };
        let mut shown: Vec<_> = books.filter(|(_, it)| is_shown(it)).collect();
        shown.sort_by_cached_key(|(_, it)| library::by_title(&it.title));
        match self.browse.order {
            Order::Titles => {}
            Order::Authors => shown.sort_by_cached_key(|(_, it)| library::by_family(&it.author)),
            Order::Added => shown.sort_by_key(|(_, it)| Reverse(it.added)),
            Order::Read => {
                shown.sort_by_key(|(_, it)| Reverse(self.bookmarks.of(it).map(|it| it.heard)));
            }
        }
        Some(shown)
    }

    /// The one whose page is open, with its place among all of them.
    pub fn page(&self) -> Option<(usize, Arc<Audiobook>)> {
        let page = self.page.as_ref()?;
        let mut books = self.books()?.into_iter().enumerate();
        books.find(|(_, it)| it.id == *page)
    }

    pub fn open_page(&mut self, at: usize) {
        self.page = self.books().and_then(|it| Some(it.get(at)?.id.clone()));
    }

    /// The chapter where the listener is in a book, and what is left of it.
    pub fn place_in(&self, book: &Audiobook) -> Option<(usize, Duration)> {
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
        self.listening.take_if(|it| it.book.id == book.id);
        let last = book.book.files().iter().enumerate().next_back();
        let end = last.and_then(|(at, it)| book.book.place(at, it.length, Timestamp::now()));
        match end.filter(|_| is_heard) {
            Some(end) => {
                let place = Place {
                    is_finished: true,
                    ..end
                };
                self.bookmarks.keep(&book, place);
            }
            None => self.bookmarks.forget(&book),
        }
    }

    pub fn cover(&self, book: &Arc<Audiobook>, side: u32) -> Seen {
        self.covers.get(book, side)
    }

    /// Forgets the covers that the last screen did not show.
    pub fn tidy(&self) {
        self.covers.tidy();
    }

    /// How much of a book was listened to, from 0 to 1, once it is started.
    pub fn heard(&self, book: &Audiobook) -> Option<f64> {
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

    /// The books that were started and not finished, the last one heard first, each with
    /// its place among all of them.
    pub fn under_way(&self) -> Vec<Started> {
        if !self.is_there() {
            return Vec::new();
        }
        let books = self.books().unwrap_or_default().into_iter().enumerate();
        let started = books.filter_map(|(at, book)| {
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
            None if self.page.is_some() => self.page = None,
            None => self.is_open = false,
        }
    }

    pub fn close(&mut self) {
        (self.is_open, self.over, self.is_timer_open) = (false, None, false);
        (self.page, self.browse.card) = (None, None);
    }

    /// Opens the player of this book, where it was left or at this chapter. Tells
    /// whether it is there.
    pub fn choose(&mut self, at: usize, chapter: Option<usize>) -> bool {
        let book = self.books().and_then(|it| it.get(at).cloned());
        let Some((book, output)) = book.zip(self.output.clone()) else {
            return false;
        };
        let listened = self.listening.as_ref().map(|it| &it.book.id);
        if listened != Some(&book.id) {
            self.keep_place();
            let place = self.bookmarks.of(&book);
            match Listening::new(book, place, output, self.happen.clone()) {
                Ok(listening) => self.listening = Some(listening),
                Err(error) => {
                    warn!(%error, "an audiobook is not played");
                    return false;
                }
            }
        }
        if let Some((listening, chapter)) = self.listening.as_mut().zip(chapter) {
            listening.go_to_chapter(chapter);
        }
        self.over = Some(Over::Player);
        true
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
            self.bookmarks.keep(&listening.book, place);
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
