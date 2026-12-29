//! The pictures of the screen: what is asked of the gallery, and what came of it.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use bathynomos_reader_core::gallery::{Asked, Gallery, Reply, Subject};
use bathynomos_reader_core::shelf::ShelfId;

use crate::picture::Grey;

/// When a server that did not answer is asked again for what is seen.
const AGAIN_AFTER: Duration = Duration::from_secs(10);

/// A picture, and how much of it is seen.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Wanted {
    pub subject: Subject,
    pub fit: Fit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Fit {
    /// As large as this allows, in its own shape.
    Within(u32, u32),
    /// This large.
    Exact(u32, u32),
    /// This large, in its own shape: what goes past the sides is not seen.
    Filling(u32, u32),
    /// Some rows of it, at a size of their own.
    Rows {
        /// The first of them and how many there are, once it is no wider than this.
        width: u32,
        rows: (u32, u32),
        size: (u32, u32),
    },
    /// As it was drawn for the screen.
    Own,
}

/// What came of a picture.
#[derive(Debug)]
pub struct Came {
    wanted: Wanted,
    seen: Seen,
}

pub type Tell = Arc<dyn Fn(Came) + Send + Sync>;

/// What there is to see of a picture.
#[derive(Debug, Clone)]
pub enum Seen {
    Awaited,
    /// Its server did not answer: it is asked for again after a while.
    Away,
    Missing,
    There(Arc<Grey>),
}

struct Held {
    seen: Seen,
    /// Whether the gallery is asked for it now.
    is_asked: bool,
    /// Whether the last screen shows it.
    is_used: bool,
    /// Tells the gallery that nobody waits any more.
    is_given_up: Arc<AtomicBool>,
}

impl Drop for Held {
    fn drop(&mut self) {
        self.is_given_up.store(true, Ordering::Relaxed);
    }
}

struct Waiter {
    wanted: Wanted,
    is_given_up: Arc<AtomicBool>,
    tell: Tell,
}

impl Reply for Waiter {
    fn is_wanted(&self) -> bool {
        !self.is_given_up.load(Ordering::Relaxed)
    }

    fn finish(self: Box<Self>, width: u32, height: u32, pixels: &[u8]) {
        let picture = self.wanted.fit.apply(Grey::of(width, height, pixels));
        let seen = picture.map_or(Seen::Missing, |picture| Seen::There(Arc::new(picture)));
        self.tell(seen);
    }

    fn miss(self: Box<Self>, is_passing: bool) {
        self.tell(if is_passing {
            Seen::Away
        } else {
            Seen::Missing
        });
    }
}

impl Waiter {
    fn tell(self, seen: Seen) {
        (self.tell)(Came {
            wanted: self.wanted,
            seen,
        });
    }
}

impl Fit {
    fn width(self) -> u32 {
        match self {
            Self::Within(width, _)
            | Self::Exact(width, _)
            | Self::Filling(width, _)
            | Self::Rows { width, .. } => width,
            Self::Own => 0,
        }
    }

    fn apply(self, picture: Grey) -> Option<Grey> {
        if picture.pixels.is_empty() {
            return None;
        }
        let fitted = match self {
            Self::Within(width, height) => {
                let [own_width, own_height] = [picture.width, picture.height].map(f64::from);
                let ratio = (f64::from(width) / own_width).min(f64::from(height) / own_height);
                let side = |own: f64, most: u32| ((own * ratio).round() as u32).clamp(1, most);
                picture.resized(side(own_width, width), side(own_height, height))
            }
            Self::Exact(width, height) => picture.resized(width, height),
            Self::Filling(width, height) => picture.filling(width, height),
            Self::Rows { size, .. } => picture.resized(size.0, size.1),
            Self::Own => return Some(picture),
        };
        let mut picture = fitted?;
        picture.dither();
        Some(picture)
    }
}

/// Those that the screen shows. The gallery keeps others, to show them again.
pub struct Pictures {
    gallery: Arc<Gallery>,
    tell: Tell,
    held: HashMap<Wanted, Held>,
    /// When to ask again for those whose server did not answer.
    again: Option<Instant>,
}

impl Pictures {
    pub fn new(gallery: Arc<Gallery>, tell: Tell) -> Self {
        Self {
            gallery,
            tell,
            held: HashMap::new(),
            again: None,
        }
    }

    /// What there is of a picture that the screen is to show.
    pub fn get(&mut self, wanted: Wanted) -> Seen {
        if let Some(held) = self.held.get_mut(&wanted) {
            held.is_used = true;
            return held.seen.clone();
        }
        let held = Held {
            seen: Seen::Awaited,
            is_asked: true,
            is_used: true,
            is_given_up: self.ask(&wanted),
        };
        self.held.insert(wanted, held);
        Seen::Awaited
    }

    /// Asks the gallery for it, until this is set.
    fn ask(&self, wanted: &Wanted) -> Arc<AtomicBool> {
        let is_given_up = Arc::new(AtomicBool::new(false));
        let waiter = Waiter {
            wanted: wanted.clone(),
            is_given_up: Arc::clone(&is_given_up),
            tell: Arc::clone(&self.tell),
        };
        let asked = Asked {
            subject: wanted.subject.clone(),
            width: wanted.fit.width(),
            rows: match wanted.fit {
                Fit::Rows { rows, .. } => Some(rows),
                _ => None,
            },
            ink: [0; 3],
        };
        self.gallery.show(asked, Box::new(waiter));
        is_given_up
    }

    /// False when nobody waits for it any more.
    pub fn take(&mut self, came: Came) -> bool {
        let Some(held) = self.held.get_mut(&came.wanted) else {
            return false;
        };
        (held.seen, held.is_asked) = (came.seen, false);
        if matches!(held.seen, Seen::Away) {
            self.again = Some(Instant::now() + AGAIN_AFTER);
        }
        true
    }

    /// Forgets those that were not asked for since the last time.
    pub fn tidy(&mut self) {
        self.held
            .retain(|_, held| std::mem::take(&mut held.is_used));
    }

    /// Others may have taken their places.
    pub fn forget(&mut self, shelf: ShelfId) {
        self.held.retain(|wanted, _| match &wanted.subject {
            Subject::Cover(of, _) => *of != shelf,
            Subject::Page(book, _) | Subject::SmallPage(book, _) | Subject::Text(book, _) => {
                book.shelf != shelf
            }
        });
    }

    /// When to ask again for what a server did not give.
    pub fn again(&self) -> Option<Instant> {
        self.again
    }

    /// Asks again for what a server did not give. The screen stays as it is until
    /// something comes.
    pub fn retry(&mut self) {
        self.again = None;
        let away = self.held.iter();
        let away = away.filter(|(_, held)| matches!(held.seen, Seen::Away) && !held.is_asked);
        let asked: Vec<_> = away
            .map(|(wanted, _)| (wanted.clone(), self.ask(wanted)))
            .collect();
        for (wanted, is_given_up) in asked {
            if let Some(held) = self.held.get_mut(&wanted) {
                (held.is_given_up, held.is_asked) = (is_given_up, true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_kit::notes::Notes;
    use bathynomos_reader_core::copies::Store;
    use bathynomos_reader_core::drive::Drives;
    use bathynomos_reader_core::gallery::Limits;
    use bathynomos_reader_core::novel::Novels;
    use bathynomos_reader_core::server::Places;
    use bathynomos_reader_core::shelf::Key;
    use bathynomos_reader_core::shelves::Shelves;
    use bathynomos_reader_core::state::DRIVES;

    use super::*;

    #[test]
    fn a_server_that_did_not_answer_is_asked_again() -> Result<(), Box<dyn std::error::Error>> {
        let kept = tempfile::tempdir()?;
        let within = |name: &str| kept.path().join(name);
        let drives = Drives::new(DRIVES, Notes::open(within("places"))?);
        let store = Store::new(within("books"));
        let shelves = Shelves::new(Arc::new(drives), store, Places::open(within("read"))?);
        let shelves = Arc::new(shelves);
        let novels = Arc::new(Novels::new(Arc::clone(&shelves), within("counts")));
        let gallery = Gallery::open(shelves, novels, Limits::default(), Box::new(|_, _, _| {}))?;
        let (tells, told) = std::sync::mpsc::channel();
        let tell = Arc::new(move |came| {
            let _ = tells.send(came);
        });
        let mut pictures = Pictures::new(Arc::new(gallery), tell);
        let book = Key {
            shelf: DRIVES,
            id: "none".to_owned(),
        };
        let wanted = Wanted {
            subject: Subject::Page(book, 0),
            fit: Fit::Own,
        };
        let within = Duration::from_secs(10);
        assert!(matches!(pictures.get(wanted.clone()), Seen::Awaited));
        told.recv_timeout(within)?;
        pictures.take(Came {
            wanted: wanted.clone(),
            seen: Seen::Away,
        });
        assert!(pictures.again().is_some());

        // Once, for as long as it did not answer.
        pictures.retry();
        pictures.retry();
        assert!(pictures.again().is_none());
        assert!(matches!(pictures.get(wanted.clone()), Seen::Away));
        pictures.take(told.recv_timeout(within)?);
        assert!(matches!(pictures.get(wanted), Seen::Missing));
        assert!(told.recv_timeout(Duration::from_millis(50)).is_err());
        Ok(())
    }
}
