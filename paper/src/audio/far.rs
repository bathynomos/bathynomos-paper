//! The file of a server, read as it is listened to: a piece of it after the other, the
//! next one on its way before it is needed.

use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_kit::copying::Part;
use bathynomos_sound::{Source, Stream};
use tracing::warn;

/// Half a minute of most music, which the Wi-Fi brings in a second.
const PIECE: u64 = 1 << 20;
/// The one that is read, the next one, and the ends of the file, where it is described.
const MOST_KEPT: usize = 4;
/// How long the server is left alone after each failure, before the listener is told.
const RESTS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(6),
];

/// Asks the server for the file from a place on, for so many bytes at most, if it is
/// still of this version.
pub type Ask = dyn Fn(u64, u64, Option<&str>) -> io::Result<Part> + Send + Sync;

/// A file of a server.
pub struct Far {
    ask: Arc<Ask>,
    extension: Option<String>,
}

impl Far {
    pub fn new(ask: Arc<Ask>, extension: Option<String>) -> Self {
        Self { ask, extension }
    }
}

impl Source for Far {
    fn open(&self) -> io::Result<Box<dyn Stream>> {
        let first = fetch(&*self.ask, 0, None)?;
        Ok(Box::new(Flow {
            ask: Arc::clone(&self.ask),
            size: first.size,
            version: first.version,
            at: 0,
            pieces: VecDeque::from([Piece {
                start: 0,
                bytes: Bytes::There(first.bytes),
            }]),
        }))
    }

    fn extension(&self) -> Option<&str> {
        self.extension.as_deref()
    }
}

struct Fetched {
    size: u64,
    version: Option<String>,
    bytes: Vec<u8>,
}

/// The piece that starts there.
fn fetch(ask: &Ask, start: u64, version: Option<&str>) -> io::Result<Fetched> {
    let once = || {
        let part = ask(start, PIECE, version)?;
        if part.start != start {
            return Err(io::Error::other(
                "the file has changed, or is only given whole",
            ));
        }
        let mut bytes = Vec::new();
        part.content.take(PIECE).read_to_end(&mut bytes)?;
        let length = part.size.saturating_sub(start).min(PIECE);
        if (bytes.len() as u64) < length {
            return Err(io::ErrorKind::ConnectionAborted.into());
        }
        Ok(Fetched {
            size: part.size,
            version: part.version,
            bytes,
        })
    };
    for rest in RESTS {
        match once() {
            Ok(fetched) => return Ok(fetched),
            Err(error) => warn!(%error, "a piece of a sound did not come"),
        }
        thread::sleep(rest);
    }
    once()
}

enum Bytes {
    There(Vec<u8>),
    Awaited(Mutex<Receiver<io::Result<Fetched>>>),
}

struct Piece {
    start: u64,
    bytes: Bytes,
}

struct Flow {
    ask: Arc<Ask>,
    size: u64,
    version: Option<String>,
    at: u64,
    /// The one that was read last comes last.
    pieces: VecDeque<Piece>,
}

impl Flow {
    /// Has this piece come, if it is not there nor on its way.
    fn want(&mut self, start: u64) -> io::Result<()> {
        if start >= self.size || self.pieces.iter().any(|it| it.start == start) {
            return Ok(());
        }
        let (send, receive) = mpsc::channel();
        let (ask, version) = (Arc::clone(&self.ask), self.version.clone());
        thread::Builder::new()
            .name("piece of a sound".to_owned())
            .spawn(move || {
                // It may not be wanted any more.
                send.send(fetch(&*ask, start, version.as_deref())).ok();
            })?;
        // It is not to go away before the one that is read.
        let before = self.pieces.len().saturating_sub(1);
        let bytes = Bytes::Awaited(Mutex::new(receive));
        self.pieces.insert(before, Piece { start, bytes });
        if self.pieces.len() > MOST_KEPT {
            self.pieces.pop_front();
        }
        Ok(())
    }

    /// The piece that starts there, once it has come.
    fn read_piece(&mut self, start: u64) -> io::Result<&[u8]> {
        self.want(start)?;
        let place = self.pieces.iter().position(|it| it.start == start);
        let piece = place.and_then(|at| self.pieces.remove(at));
        let piece = piece.ok_or(io::ErrorKind::NotFound)?;
        let bytes = match piece.bytes {
            Bytes::There(bytes) => bytes,
            Bytes::Awaited(coming) => {
                let coming = coming.into_inner().unwrap_or_else(PoisonError::into_inner);
                coming.recv().map_err(io::Error::other)??.bytes
            }
        };
        self.pieces.push_back(Piece {
            start,
            bytes: Bytes::There(bytes),
        });
        match self.pieces.back() {
            Some(Piece {
                bytes: Bytes::There(bytes),
                ..
            }) => Ok(bytes),
            _ => Err(io::ErrorKind::NotFound.into()),
        }
    }
}

impl Read for Flow {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.at >= self.size {
            return Ok(0);
        }
        let start = self.at - self.at % PIECE;
        let within = (self.at - start) as usize;
        let bytes = self.read_piece(start)?;
        let there = bytes.get(within..).unwrap_or_default();
        let count = there.len().min(into.len());
        into[..count].copy_from_slice(&there[..count]);
        self.at += count as u64;
        self.want(start + PIECE)?;
        Ok(count)
    }
}

impl Seek for Flow {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => self.size.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    const SIZE: usize = 5 * PIECE as usize + 1234;

    fn whole() -> Vec<u8> {
        (0..SIZE).map(|at| (at / 7 % 251) as u8).collect()
    }

    /// A server that counts what it is asked, and fails when it is told to.
    fn file(
        asked: &Arc<AtomicUsize>,
        fails: impl Fn(usize) -> bool + Send + Sync + 'static,
    ) -> Far {
        let (asked, whole) = (Arc::clone(asked), whole());
        let ask = move |start: u64, length: u64, _: Option<&str>| {
            if fails(asked.fetch_add(1, Ordering::Relaxed)) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let from = start as usize;
            let to = (from + length as usize).min(SIZE);
            Ok(Part {
                start,
                size: SIZE as u64,
                version: None,
                content: Box::new(Cursor::new(whole[from..to].to_vec())),
            })
        };
        Far::new(Arc::new(ask), Some("mp3".to_owned()))
    }

    #[test]
    fn it_is_read_from_one_end_to_the_other_with_each_piece_asked_once() -> io::Result<()> {
        let asked = Arc::default();
        let mut bytes = Vec::new();
        file(&asked, |_| false).open()?.read_to_end(&mut bytes)?;
        assert!(bytes == whole());
        assert_eq!(asked.load(Ordering::Relaxed), 6);
        Ok(())
    }

    #[test]
    fn any_place_of_it_can_be_gone_to() -> io::Result<()> {
        let mut flow = file(&Arc::default(), |_| false).open()?;
        let whole = whole();
        assert_eq!(flow.seek(SeekFrom::End(0))?, SIZE as u64);
        assert_eq!(flow.read(&mut [0; 4])?, 0);
        for at in [SIZE - 9, 3, 2 * PIECE as usize - 2, SIZE - 4] {
            let mut bytes = [0; 4];
            flow.seek(SeekFrom::Start(at as u64))?;
            flow.read_exact(&mut bytes)?;
            assert_eq!(bytes, whole[at..at + 4]);
        }
        Ok(())
    }

    #[test]
    fn a_piece_that_does_not_come_is_asked_again() -> io::Result<()> {
        let asked = Arc::default();
        let mut bytes = Vec::new();
        file(&asked, |time| time == 2)
            .open()?
            .read_to_end(&mut bytes)?;
        assert!(bytes == whole());
        assert_eq!(asked.load(Ordering::Relaxed), 7);
        Ok(())
    }
}
