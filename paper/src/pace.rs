//! How long the downloads still take, from how fast their pages, or the seconds of their
//! songs, came lately.

use std::collections::{HashMap, VecDeque};
use std::hash::Hash;
use std::time::{Duration, Instant};

use bathynomos_audio_core::downloads::{Download, Progress};
use bathynomos_reader_core::copies::Copy;
use bathynomos_reader_core::shelf::Key;
use bathynomos_reader_core::state::State;

use crate::audio::{Coming, part};

/// What is looked at: a server is faster, then slower.
const LATELY: Duration = Duration::from_secs(120);
/// Nothing is told before this long, and so many of these.
const ENOUGH: (Duration, usize) = (Duration::from_secs(6), 6);
/// Nor once no page came for as long.
const STALE: Duration = Duration::from_secs(30);

/// That of what is told by these.
#[derive(Debug)]
pub struct Pace<T> {
    /// How much of each that comes was there.
    known: HashMap<T, usize>,
    /// How much came in all, each time that some did.
    came: VecDeque<(Instant, usize)>,
}

impl<T> Default for Pace<T> {
    fn default() -> Self {
        Self {
            known: HashMap::new(),
            came: VecDeque::new(),
        }
    }
}

/// In minutes, as they are told.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Left {
    /// Of all the downloads.
    pub all: Option<u64>,
    /// Of the one that comes.
    pub current: Option<u64>,
}

impl Pace<Key> {
    /// Looks at how far the books are.
    pub fn follow(&mut self, state: &State, now: Instant) {
        let queue = state.queue();
        if queue.is_empty() {
            return *self = Self::default();
        }
        let mut known = HashMap::new();
        for download in queue {
            let book = &download.book;
            if let Some(Copy::Part(there, _)) = state.copy(&book.key)
                && !book.is_novel
            {
                known.insert(book.key.clone(), there);
            }
        }
        self.learn(known, now);
    }

    pub fn left(&self, state: &State, now: Instant) -> Left {
        let (mut all, mut current) = (0, None);
        for download in state.queue() {
            // A novel is one small file.
            let left = match state.copy(&download.book.key) {
                Some(Copy::Paused(..)) => continue,
                _ if download.book.is_novel => 1,
                Some(Copy::Part(there, pages)) => {
                    let left = pages.saturating_sub(there);
                    current.get_or_insert(left);
                    left
                }
                _ => download.book.pages,
            };
            all += left;
        }
        self.told(all, current, now)
    }
}

/// How many seconds of a song are there, and how many there are.
fn seconds(download: &Download) -> (usize, usize) {
    let all = download.song.length.as_secs_f64();
    ((all * part(download)) as usize, all as usize)
}

impl Pace<String> {
    /// The same for the songs of these albums.
    pub fn follow(&mut self, albums: &[Coming], now: Instant) {
        let mut songs = albums.iter().flat_map(Coming::awaited).peekable();
        if songs.peek().is_none() {
            return *self = Self::default();
        }
        // Those that are whole too: a song may come between two looks.
        let songs = albums.iter().flat_map(|it| &it.songs);
        let known = songs.map(|it| {
            let there = match it.progress {
                Progress::Done | Progress::Copying(_) => seconds(it).0,
                // What it has already is only told once it goes on.
                _ => self.known.get(&it.song.id).copied().unwrap_or(0),
            };
            (it.song.id.clone(), there)
        });
        self.learn(known.collect(), now);
    }

    pub fn left(&self, albums: &[Coming], now: Instant) -> Left {
        let (mut all, mut current) = (0, None);
        for album in albums {
            let songs = album.awaited().filter(|it| !it.is_paused);
            let left = songs
                .map(seconds)
                .map(|(there, all)| all.saturating_sub(there));
            let left = left.sum();
            all += left;
            if album.current().is_some() {
                current.get_or_insert(left);
            }
        }
        self.told(all, current, now)
    }
}

impl<T: Eq + Hash> Pace<T> {
    fn learn(&mut self, known: HashMap<T, usize>, now: Instant) {
        // What was there when one went on did not come just now.
        let came = known.iter().map(|(one, there)| {
            let before = self.known.get(one).unwrap_or(there);
            there.saturating_sub(*before)
        });
        let came: usize = came.sum();
        self.known = known;
        let before = self.came.back().map(|(_, count)| *count);
        if came > 0 || before.is_none() {
            self.came.push_back((now, before.unwrap_or(0) + came));
        }
        while let Some((at, _)) = self.came.front()
            && now.duration_since(*at) > LATELY
        {
            self.came.pop_front();
        }
    }

    /// How long so many take, while they come steadily.
    fn time_for(&self, left: usize, now: Instant) -> Option<Duration> {
        let ((start, before), (last, after)) = (self.came.front()?, self.came.back()?);
        let (time, count) = (last.duration_since(*start), after - before);
        let is_steady = time >= ENOUGH.0 && count >= ENOUGH.1;
        (is_steady && now.duration_since(*last) <= STALE)
            .then(|| time.mul_f64(left as f64 / count as f64))
    }

    fn told(&self, all: usize, current: Option<usize>, now: Instant) -> Left {
        let told = |left| self.time_for(left, now).map(minutes);
        Left {
            all: told(all),
            current: current.and_then(told),
        }
    }
}

/// The longer it is, the less it is told to the minute.
fn minutes(time: Duration) -> u64 {
    let minutes = time.as_secs().div_ceil(60).max(1);
    let step = match minutes {
        0..10 => 1,
        10..60 => 5,
        _ => 10,
    };
    (minutes + step / 2) / step * step
}

#[cfg(test)]
mod tests {
    use super::*;

    fn book(id: &str) -> Key {
        Key {
            shelf: 1,
            id: id.to_owned(),
        }
    }

    #[test]
    fn the_time_is_told_once_the_pages_come_steadily() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut pace = Pace::default();
        let mut learn = |books: &[(&str, usize)], seconds| {
            let known = books.iter().map(|(id, there)| (book(id), *there));
            pace.learn(known.collect(), at(seconds));
            pace.time_for(60, at(seconds))
        };
        // Forty of them were there before.
        assert_eq!(learn(&[("a", 40)], 0), None);
        assert_eq!(learn(&[("a", 50)], 20), Some(Duration::from_secs(120)));
        // The next book goes on with the same pace, even if it has not started yet.
        assert_eq!(learn(&[], 21), Some(Duration::from_secs(120)));
        assert_eq!(learn(&[("b", 0)], 22), Some(Duration::from_secs(120)));
        assert!(learn(&[("b", 5)], 30).is_some());
        assert_eq!(pace.time_for(60, at(61)), None);
    }

    #[test]
    fn neither_many_pages_at_once_nor_a_few_slow_ones_tell_the_time() {
        let start = Instant::now();
        let told = |pages: usize, seconds| {
            let at = start + Duration::from_secs(seconds);
            let mut pace = Pace::default();
            pace.learn([(book("a"), 0)].into(), start);
            pace.learn([(book("a"), pages)].into(), at);
            pace.time_for(60, at)
        };
        assert_eq!(told(60, 5), None);
        assert_eq!(told(5, 20), None);
        assert_eq!(told(6, 6), Some(Duration::from_secs(60)));
    }

    #[test]
    fn a_long_time_is_rounded() {
        let told = |seconds| minutes(Duration::from_secs(seconds));
        assert_eq!([told(5), told(170), told(60 * 9)], [1, 3, 9]);
        assert_eq!([told(60 * 12), told(60 * 13), told(60 * 58)], [10, 15, 60]);
        assert_eq!(told(60 * 77), 80);
    }
}
