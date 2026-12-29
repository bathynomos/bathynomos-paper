//! The endpoints of a USB interface, as the FunctionFS of the kernel gives them.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use nix::sys::pthread::{Pthread, pthread_kill, pthread_self};
use nix::sys::signal::Signal;
use rustix::io::{Errno, read, write};
use tracing::{debug, error};

use crate::Link;
use crate::codes::Answer;

/// What the class of the interface has a computer ask apart from the commands.
const CANCEL: u8 = 0x64;
const RESET: u8 = 0x66;
const STATUS: u8 = 0x67;

/// The kind of an event that carries such a request.
const SETUP: u8 = 4;
const EVENT: usize = 12;
const TO_COMPUTER: u8 = 0x80;

/// What the thread of the commands is to hear, once.
const NOTHING: u8 = 0;
const GIVE_UP: u8 = 1;
const START_AGAIN: u8 = 2;

const WAKE: Signal = Signal::SIGUSR1;
const WAKE_EVERY: Duration = Duration::from_millis(10);
const WAKES: u32 = 50;

/// What the two threads share.
struct Shared {
    wanted: AtomicU8,
    /// The thread of the commands, as long as it is there. Its [`Pthread`] is a pointer in
    /// some libraries of C, which Rust does not hand to another thread as it is.
    thread: Mutex<Option<usize>>,
}

impl Shared {
    /// Wakes the thread of the commands, which waits for a computer that will not send or
    /// read what it had announced.
    fn want(&self, what: u8) {
        self.wanted.store(what, Ordering::SeqCst);
        // It may be about to wait, and not wait yet.
        for _ in 0..WAKES {
            if self.wanted.load(Ordering::SeqCst) == NOTHING {
                return;
            }
            let thread = self.thread.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(thread) = *thread else { return };
            if let Err(error) = pthread_kill(thread as Pthread, WAKE) {
                error!(%error, "a copy that was given up is still waited for");
                return;
            }
            thread::sleep(WAKE_EVERY);
        }
    }

    fn check(&self) -> io::Result<()> {
        match self.wanted.swap(NOTHING, Ordering::SeqCst) {
            NOTHING => Ok(()),
            GIVE_UP => Err(io::ErrorKind::Interrupted.into()),
            _ => Err(io::ErrorKind::ConnectionReset.into()),
        }
    }
}

/// The interface of a device that computers read files from. Stays on the thread that
/// made it.
pub struct Endpoints {
    to_computer: File,
    from_computer: File,
    /// The interface has to have it, and nothing is ever told there.
    _events: File,
    /// Where the kernel tells the speed of the cable.
    speed: PathBuf,
    shared: Arc<Shared>,
}

impl Endpoints {
    /// Describes the interface in this mounted FunctionFS. The gadget can be given to
    /// its controller from then on, which is a directory of `/sys/class/udc`.
    pub fn open(mounted: &Path, controller: &Path) -> io::Result<Self> {
        // Without this, the signal would end the program.
        signal_hook::flag::register(WAKE as i32, Arc::new(AtomicBool::new(false)))?;
        let control = File::options()
            .read(true)
            .write(true)
            .open(mounted.join("ep0"))?;
        // Each of the two in one go.
        write(&control, &descriptors())?;
        write(&control, &strings())?;
        let shared = Arc::new(Shared {
            wanted: AtomicU8::new(NOTHING),
            thread: Mutex::new(Some(pthread_self() as usize)),
        });
        let endpoints = Self {
            to_computer: File::options().write(true).open(mounted.join("ep1"))?,
            from_computer: File::open(mounted.join("ep2"))?,
            _events: File::options().write(true).open(mounted.join("ep3"))?,
            speed: controller.join("current_speed"),
            shared: Arc::clone(&shared),
        };
        thread::Builder::new()
            .name("usb requests".to_owned())
            .spawn(move || {
                let error = follow(&control, &shared);
                error!(%error, "the computer cannot give up a copy any more");
            })?;
        Ok(endpoints)
    }

    fn try_again(&self, error: Errno) -> io::Result<()> {
        match error {
            Errno::INTR => self.shared.check(),
            Errno::SHUTDOWN | Errno::CONNRESET => Err(io::ErrorKind::ConnectionReset.into()),
            error => Err(error.into()),
        }
    }
}

impl Drop for Endpoints {
    fn drop(&mut self) {
        let mut thread = self
            .shared
            .thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        *thread = None;
    }
}

impl Link for Endpoints {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        loop {
            self.shared.check()?;
            match read(&self.from_computer, &mut *buffer) {
                Ok(count) => return Ok(count),
                Err(error) => self.try_again(error)?,
            }
        }
    }

    fn write(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        loop {
            self.shared.check()?;
            match write(&self.to_computer, bytes) {
                Ok(count) => bytes = &bytes[count..],
                Err(error) => {
                    self.try_again(error)?;
                    continue;
                }
            }
            if bytes.is_empty() {
                return Ok(());
            }
        }
    }

    fn packet(&self) -> usize {
        let speed = fs::read_to_string(&self.speed);
        if speed.is_ok_and(|speed| speed.trim() == "full-speed") {
            64
        } else {
            512
        }
    }
}

/// Answers what is asked apart from the commands, until the interface is gone.
fn follow(control: &File, shared: &Shared) -> Errno {
    loop {
        let mut events = [0; EVENT * 4];
        let count = match read(control, &mut events) {
            Ok(count) => count,
            // The gadget is gone.
            Err(error @ (Errno::BADFD | Errno::NODEV)) => return error,
            // The request that was told of is not there any more, or the cable is not.
            Err(_) => {
                thread::sleep(WAKE_EVERY);
                continue;
            }
        };
        for event in events[..count].as_chunks::<EVENT>().0 {
            if event[8] == SETUP
                && let Err(error) = answer(control, shared, event)
            {
                // It was refused, or the computer is gone: others will ask.
                debug!(%error, "a request has no answer");
            }
        }
    }
}

fn answer(control: &File, shared: &Shared, request: &[u8; EVENT]) -> Result<(), Errno> {
    let [direction, code, _, _, _, _, low, high, ..] = *request;
    let length = usize::from(u16::from_le_bytes([low, high]));
    let is_to_computer = direction & TO_COMPUTER != 0;
    match (code, is_to_computer) {
        (CANCEL | RESET, false) => {
            // Before the request is done: the computer sends its next command then, which
            // would be taken for a part of what it gave up.
            shared.want(if code == RESET { START_AGAIN } else { GIVE_UP });
            // The number of what is given up: only one thing is under way.
            read(control, &mut vec![0; length])?;
        }
        (STATUS, true) => {
            let mut status = [4, 0, 0, 0];
            status[2..].copy_from_slice(&(Answer::Ok as u16).to_le_bytes());
            write(control, &status[..length.min(status.len())])?;
        }
        // To go the other way than what is asked is how the kernel is told to refuse it.
        (_, true) => {
            read(control, &mut [0; 0])?;
        }
        (_, false) => {
            write(control, &[])?;
        }
    }
    Ok(())
}

/// The interface and its endpoints, at the two speeds that the kernel may choose.
fn descriptors() -> Vec<u8> {
    const MAGIC: u32 = 3;
    const BOTH_SPEEDS: u32 = 1 | 2;
    const BULK: u8 = 2;
    const INTERRUPT: u8 = 3;
    // Still image, which MTP is an extension of.
    let interface = [9, 4, 0, 0, 3, 6, 1, 1, 1];
    let endpoint = |address: u8, kind: u8, packet: u16, interval: u8| {
        let [low, high] = packet.to_le_bytes();
        [7, 5, address, kind, low, high, interval]
    };
    let mut body = Vec::new();
    for packet in [64, 512] {
        body.extend(interface);
        body.extend(endpoint(TO_COMPUTER | 1, BULK, packet, 0));
        body.extend(endpoint(2, BULK, packet, 0));
        body.extend(endpoint(TO_COMPUTER | 3, INTERRUPT, 28, 6));
    }
    let words =
        |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|word| word.to_le_bytes()).collect() };
    let counts = words(&[4, 4]);
    let length = 12 + counts.len() + body.len();
    [words(&[MAGIC, length as u32, BOTH_SPEEDS]), counts, body].concat()
}

/// The name of the interface, by which some computers know what it is.
fn strings() -> Vec<u8> {
    const MAGIC: u32 = 2;
    const ENGLISH: u16 = 0x0409;
    let name = b"MTP\0";
    let mut bytes = Vec::new();
    for word in [MAGIC, 18 + name.len() as u32, 1, 1] {
        bytes.extend(word.to_le_bytes());
    }
    bytes.extend(ENGLISH.to_le_bytes());
    bytes.extend(name);
    bytes
}
