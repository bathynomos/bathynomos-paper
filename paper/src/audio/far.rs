//! The file of a server, read as it is listened to: a piece of it after the other, the
//! next one on its way before it is needed.

use std::collections::VecDeque;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_kit::copying::Part;
use bathynomos_sound::{Leave, Stream};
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

/// How often it looks whether it is to leave, while nothing comes.
const LOOK: Duration = Duration::from_millis(100);

/// Asks the server for the file from a place on, for so many bytes at most, if it is
/// still of this version. A server that does not answer is told as [not
/// connected](io::ErrorKind::NotConnected): any other failure is one that would come
/// again.
pub type Ask = dyn Fn(u64, u64, Option<&str>) -> io::Result<Part> + Send + Sync;

/// A file of a server, from its start, until it is asked to leave.
pub fn open(ask: Arc<Ask>, leave: &Leave) -> io::Result<Box<dyn Stream>> {
    let first = await_piece(&fetch(&ask, 0, None, leave)?, leave)?;
    Ok(Box::new(Flow {
        ask,
        leave: leave.clone(),
        size: first.size,
        version: first.version,
        at: 0,
        pieces: VecDeque::from([Piece {
            start: 0,
            bytes: Bytes::There(first.bytes),
        }]),
    }))
}

struct Fetched {
    size: u64,
    version: Option<String>,
    bytes: Vec<u8>,
}

type Coming = Receiver<io::Result<Fetched>>;

/// Asks for the piece that starts there, on a thread of its own: a server that says
/// nothing holds nobody.
fn fetch(ask: &Arc<Ask>, start: u64, version: Option<&str>, leave: &Leave) -> io::Result<Coming> {
    let (send, receive) = mpsc::channel();
    let (ask, leave) = (Arc::clone(ask), leave.clone());
    let version = version.map(str::to_owned);
    thread::Builder::new()
        .name("piece of a sound".to_owned())
        .spawn(move || {
            let piece = try_to_fetch(&*ask, start, version.as_deref(), &leave);
            // It may not be wanted any more.
            send.send(piece).ok();
        })?;
    Ok(receive)
}

fn try_to_fetch(
    ask: &Ask,
    start: u64,
    version: Option<&str>,
    leave: &Leave,
) -> io::Result<Fetched> {
    for rest in RESTS {
        match fetch_once(ask, start, version) {
            Err(error) if error.kind() == io::ErrorKind::NotConnected => {
                warn!(%error, "a piece of a sound did not come");
            }
            told => return told,
        }
        thread::sleep(rest);
        if leave.is_asked() {
            return Err(io::ErrorKind::Interrupted.into());
        }
    }
    fetch_once(ask, start, version)
}

fn fetch_once(ask: &Ask, start: u64, version: Option<&str>) -> io::Result<Fetched> {
    let part = ask(start, PIECE, version)?;
    if part.start != start {
        return Err(io::Error::other(
            "the file has changed, or is only given whole",
        ));
    }
    let is_cut = |error| io::Error::new(io::ErrorKind::NotConnected, error);
    let mut bytes = Vec::new();
    let content = part.content.take(PIECE).read_to_end(&mut bytes);
    content.map_err(is_cut)?;
    let length = part.size.saturating_sub(start).min(PIECE);
    if (bytes.len() as u64) < length {
        return Err(is_cut(io::ErrorKind::UnexpectedEof.into()));
    }
    Ok(Fetched {
        size: part.size,
        version: part.version,
        bytes,
    })
}

fn await_piece(coming: &Coming, leave: &Leave) -> io::Result<Fetched> {
    loop {
        // What is interrupted is tried again by those that read.
        if leave.is_asked() {
            return Err(io::Error::other("nobody listens to it any more"));
        }
        match coming.recv_timeout(LOOK) {
            Ok(piece) => return piece,
            Err(RecvTimeoutError::Timeout) => {}
            Err(error @ RecvTimeoutError::Disconnected) => return Err(io::Error::other(error)),
        }
    }
}

enum Bytes {
    There(Vec<u8>),
    Awaited(Mutex<Coming>),
}

struct Piece {
    start: u64,
    bytes: Bytes,
}

struct Flow {
    ask: Arc<Ask>,
    leave: Leave,
    size: u64,
    version: Option<String>,
    at: u64,
    /// The one that was read last comes last.
    pieces: VecDeque<Piece>,
}

impl Flow {
    fn fetch(&self, start: u64) -> io::Result<Coming> {
        fetch(&self.ask, start, self.version.as_deref(), &self.leave)
    }

    /// Has this piece come, if it is not there nor on its way.
    fn want(&mut self, start: u64) -> io::Result<()> {
        if start >= self.size || self.pieces.iter().any(|it| it.start == start) {
            return Ok(());
        }
        let coming = self.fetch(start)?;
        // It is not to go away before the one that is read.
        let before = self.pieces.len().saturating_sub(1);
        let bytes = Bytes::Awaited(Mutex::new(coming));
        self.pieces.insert(before, Piece { start, bytes });
        if self.pieces.len() > MOST_KEPT {
            self.pieces.pop_front();
        }
        Ok(())
    }

    /// The piece that starts there, once it has come.
    fn read_piece(&mut self, start: u64) -> io::Result<&[u8]> {
        let place = self.pieces.iter().position(|it| it.start == start);
        let bytes = match place.and_then(|at| self.pieces.remove(at)) {
            Some(Piece {
                bytes: Bytes::There(bytes),
                ..
            }) => bytes,
            Some(Piece {
                bytes: Bytes::Awaited(coming),
                ..
            }) => {
                let coming = coming.into_inner().unwrap_or_else(PoisonError::into_inner);
                match await_piece(&coming, &self.leave) {
                    // It was asked for ahead, and the server may be back since.
                    Err(error) if error.kind() == io::ErrorKind::NotConnected => {
                        await_piece(&self.fetch(start)?, &self.leave)?.bytes
                    }
                    piece => piece?.bytes,
                }
            }
            None => await_piece(&self.fetch(start)?, &self.leave)?.bytes,
        };
        self.pieces.push_back(Piece {
            start,
            bytes: Bytes::There(bytes),
        });
        if self.pieces.len() > MOST_KEPT {
            self.pieces.pop_front();
        }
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
    ) -> io::Result<Box<dyn Stream>> {
        let (asked, whole) = (Arc::clone(asked), whole());
        let ask = move |start: u64, length: u64, _: Option<&str>| {
            if fails(asked.fetch_add(1, Ordering::Relaxed)) {
                return Err(io::ErrorKind::NotConnected.into());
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
        open(Arc::new(ask), &Leave::default())
    }

    #[test]
    fn it_is_read_from_one_end_to_the_other_with_each_piece_asked_once() -> io::Result<()> {
        let asked = Arc::default();
        let mut bytes = Vec::new();
        file(&asked, |_| false)?.read_to_end(&mut bytes)?;
        assert!(bytes == whole());
        assert_eq!(asked.load(Ordering::Relaxed), 6);
        Ok(())
    }

    #[test]
    fn any_place_of_it_can_be_gone_to() -> io::Result<()> {
        let mut flow = file(&Arc::default(), |_| false)?;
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
    fn a_server_that_says_nothing_is_left() {
        let leave = Leave::default();
        let (silent, tells) = mpsc::channel::<()>();
        let tells = Mutex::new(tells);
        let ask = move |_: u64, _: u64, _: Option<&str>| {
            tells
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .recv()
                .ok();
            Err(io::ErrorKind::NotConnected.into())
        };
        let asked = leave.clone();
        let leaves = thread::spawn(move || asked.leave());
        assert!(open(Arc::new(ask), &leave).is_err());
        assert!(leaves.join().is_ok());
        drop(silent);
    }

    #[test]
    fn what_would_fail_again_is_not_tried_again() {
        let asked = Arc::<AtomicUsize>::default();
        let count = Arc::clone(&asked);
        let ask = move |_: u64, _: u64, _: Option<&str>| {
            count.fetch_add(1, Ordering::Relaxed);
            Err(io::Error::other("it is not there"))
        };
        assert!(open(Arc::new(ask), &Leave::default()).is_err());
        assert_eq!(asked.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_piece_that_does_not_come_is_asked_again() -> io::Result<()> {
        let asked = Arc::default();
        let mut bytes = Vec::new();
        file(&asked, |time| time == 2)?.read_to_end(&mut bytes)?;
        assert!(bytes == whole());
        assert_eq!(asked.load(Ordering::Relaxed), 7);
        Ok(())
    }
}
