//! The books of a series that the reader picks to have them on the device.

use std::collections::HashSet;

use bathynomos_reader_core::copies::Copy;
use bathynomos_reader_core::shelf::{Book, Details, Key};
use bathynomos_reader_core::state::{Page, State};

/// How many are to come after the last that was read.
const NEXT: usize = 3;

/// Some books that are picked at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Several {
    /// Those that follow what is read.
    Next,
    Unread,
    All,
}

impl Several {
    pub const ALL: [Self; 3] = [Self::Next, Self::Unread, Self::All];

    /// Those of them that are not on the device, nor to come.
    pub fn of(self, state: &State, details: &Details) -> HashSet<Key> {
        let after = match self {
            Self::Next => details.next().unwrap_or(details.books.len()),
            Self::Unread | Self::All => 0,
        };
        let books = details.books.iter().skip(after);
        let books = books.filter(|book| self == Self::All || !book.progress.finished);
        let most = if self == Self::Next { NEXT } else { usize::MAX };
        let books = books.filter(|book| is_missing(state, book)).take(most);
        books.map(|book| book.key.clone()).collect()
    }
}

/// Whether a book is neither on the device nor to come.
pub fn is_missing(state: &State, book: &Book) -> bool {
    matches!(state.copy(&book.key), None | Some(Copy::Failed))
}

/// The page where they are picked, over that of their series.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choosing {
    series: Key,
    pub books: HashSet<Key>,
}

impl Choosing {
    /// Over the series that is open.
    pub fn open(state: &State) -> Option<Self> {
        let details = state.series()?.details.as_ref()?;
        Some(Self {
            series: details.series.key.clone(),
            books: Several::Next.of(state, details),
        })
    }

    /// Whether its series is still under it.
    pub fn is_open(&self, state: &State) -> bool {
        let series = state.series().map(|page| &page.series.key);
        state.page() == Page::Series && series == Some(&self.series)
    }

    /// Picks a book, or leaves it out.
    pub fn turn(&mut self, book: Key) {
        if !self.books.remove(&book) {
            self.books.insert(book);
        }
    }

    /// Those that were picked, in the order of the series.
    pub fn in_order(&self, details: &Details) -> Vec<Key> {
        let keys = details.books.iter().map(|book| &book.key);
        keys.filter(|key| self.books.contains(key))
            .cloned()
            .collect()
    }
}
