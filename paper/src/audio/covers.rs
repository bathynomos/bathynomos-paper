//! The covers of the audiobooks, which are in their files or beside them.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use bathynomos_kit::covers::AccountCovers;
use bathynomos_reader_core::picture::{Coded, Tones, fit};
use bathynomos_sound::Decoder;
use tracing::warn;

use super::Audiobook;
use crate::app::Happening;
use crate::picture::Grey;
use crate::pictures::Seen;

/// The pictures beside the files of a book, the best first.
const BESIDE: [&str; 3] = ["cover", "folder", "front"];
const PICTURES: [&str; 3] = ["jpg", "jpeg", "png"];
/// Larger than any cover, decoded, in bytes.
const LARGEST: u64 = 64 << 20;

/// A cover that fits in a square of this side.
type Wanted = (String, u32);

/// With whether the last screen shows it.
type Held = HashMap<Wanted, (Seen, bool)>;

/// Those that were asked for, at their sizes on the screen.
pub struct Covers {
    held: Arc<Mutex<Held>>,
    ask: Sender<(Arc<Audiobook>, u32)>,
}

impl Covers {
    pub fn new(kept: Option<Arc<AccountCovers>>, happen: Sender<Happening>) -> io::Result<Self> {
        let held = Arc::<Mutex<Held>>::default();
        let (ask, asked) = mpsc::channel();
        let give = Arc::clone(&held);
        thread::Builder::new()
            .name("audiobook covers".to_owned())
            .spawn(move || find_all(&asked, kept.as_ref(), &give, &happen))?;
        Ok(Self { held, ask })
    }

    pub fn get(&self, book: &Arc<Audiobook>, side: u32) -> Seen {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        let (seen, is_used) = held.entry((book.id.clone(), side)).or_insert_with(|| {
            // The thread only ends after this.
            self.ask.send((Arc::clone(book), side)).ok();
            (Seen::Awaited, true)
        });
        *is_used = true;
        seen.clone()
    }

    /// Forgets those that were not asked for since the last time.
    pub fn tidy(&self) {
        let mut held = self.held.lock().unwrap_or_else(PoisonError::into_inner);
        held.retain(|_, (_, is_used)| std::mem::take(is_used));
    }
}

fn find_all(
    asked: &Receiver<(Arc<Audiobook>, u32)>,
    kept: Option<&Arc<AccountCovers>>,
    held: &Mutex<Held>,
    happen: &Sender<Happening>,
) {
    let lock = || held.lock().unwrap_or_else(PoisonError::into_inner);
    for (book, side) in asked {
        let wanted = (book.id.clone(), side);
        if !lock().contains_key(&wanted) {
            continue;
        }
        let files = book.files.clone();
        let cover = match kept {
            Some(kept) => kept.get(&book.id, move || cover_of(&files)),
            None => cover_of(&files),
        };
        let picture = match cover {
            Ok(Some(cover)) => decode(&cover, side),
            Ok(None) => None,
            Err(error) => {
                warn!(%error, "the cover of an audiobook is not read");
                None
            }
        };
        let seen = picture.map_or(Seen::Missing, |it| Seen::There(Arc::new(it)));
        if let Some((held, _)) = lock().get_mut(&wanted) {
            *held = seen;
        }
        // The application may have ended.
        happen.send(Happening::Audio).ok();
    }
}

fn cover_of(files: &[PathBuf]) -> io::Result<Option<Vec<u8>>> {
    let Some(first) = files.first() else {
        return Ok(None);
    };
    let inside = Decoder::open(first).ok().and_then(|mut it| it.tags().cover);
    match (inside, beside(first)?) {
        (Some(cover), _) => Ok(Some(cover)),
        (None, Some(file)) => fs::read(file).map(Some),
        (None, None) => Ok(None),
    }
}

fn beside(file: &Path) -> io::Result<Option<PathBuf>> {
    let Some(directory) = file.parent() else {
        return Ok(None);
    };
    let is = |part: Option<&std::ffi::OsStr>, name: &str| {
        part.is_some_and(|it| it.eq_ignore_ascii_case(name))
    };
    let pictures: Vec<_> = fs::read_dir(directory)?
        .flatten()
        .map(|it| it.path())
        .filter(|path| PICTURES.iter().any(|it| is(path.extension(), it)))
        .collect();
    let named = |name| pictures.iter().find(|path| is(path.file_stem(), name));
    Ok(BESIDE.iter().find_map(|name| named(name)).cloned())
}

fn decode(cover: &[u8], side: u32) -> Option<Grey> {
    let picture = Coded::read(cover, LARGEST, Tones::Greys)
        .and_then(|coded| coded.decode(&|| true))
        .and_then(|picture| fit(&picture, picture.width()));
    match picture {
        Ok(picture) => {
            let pixels = picture.rows(0, picture.height);
            let grey = Grey::of(picture.width, picture.height, &pixels);
            let mut grey = grey.within(side, side)?;
            grey.dither();
            Some(grey)
        }
        Err(error) => {
            warn!(%error, "the cover of an audiobook is not decoded");
            None
        }
    }
}
