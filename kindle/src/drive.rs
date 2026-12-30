//! The drive of the books, which a computer only has for itself. The service of the system
//! gives it and takes it back, as it does for the interface of the maker, and is stopped
//! the rest of the time: it would not wait for Paper to let go of the books.

use std::fs;
use std::io::{self, ErrorKind};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::lipc::{self, Property, Watch};
use crate::system::CHARGING;

const SERVICE: &str = "volumd";
/// Where the drive is mounted, under the place that programs know.
const PLACE: &str = "/mnt/base-us";
const MOUNTS: &str = "/proc/mounts";
/// The ports that lead to a computer.
const PORTS: &str = "/sys/class/udc";
/// Has the kernel forget the folders that nobody has open.
const FORGET: (&str, &str) = ("/proc/sys/vm/drop_caches", "2");

const MODE: Property = Property::new("com.lab126.volumd", "driveModeState");
/// What that is once the drive is here, and once the computer has it.
const HERE: i32 = 0;
const GIVEN: i32 = 1;

/// The service that tells what happens at the port.
pub const PORT: &str = "com.lab126.hal";
const POWER: &str = "com.lab126.powerd";

const STEP: Duration = Duration::from_millis(500);
/// The service waits for the other programs for up to 2.4 seconds.
const GIVING: Duration = Duration::from_secs(10);
const TAKING_BACK: Duration = Duration::from_secs(30);

pub struct Drive {
    device: PathBuf,
    /// What the port gives to the computer, and whether one is at its other end.
    given: PathBuf,
    is_connected: PathBuf,
}

/// Lets it go on, and tells whether the drive came to be so in this time.
fn serve(mode: i32, patience: Duration) -> bool {
    lipc::run("killall", &["-CONT", SERVICE]);
    let end = Instant::now() + patience;
    let is_done = loop {
        if MODE.number() == Some(mode) && device().is_some() == (mode == HERE) {
            break true;
        }
        if Instant::now() >= end {
            break false;
        }
        thread::sleep(STEP);
    };
    // It has the others told right after.
    thread::sleep(STEP);
    lipc::run("killall", &["-STOP", SERVICE]);
    is_done
}

/// Tells when a cable that was plugged in leads to a computer, until it is dropped. One
/// that was there before does not count until it is unplugged: the computer has ejected
/// the drive, and is found again each time the device sleeps.
pub fn watch_cable(tell: impl Fn() + Send + 'static) -> io::Result<[Watch; 2]> {
    let is_old = Arc::new(AtomicBool::new(true));
    let unplugged = Arc::clone(&is_old);
    let power = lipc::watch(POWER, "notCharging", move |event| {
        if event.is_some() {
            unplugged.store(false, Ordering::Relaxed);
        }
    })?;
    if CHARGING.number() == Some(0) {
        is_old.store(false, Ordering::Relaxed);
    }
    let port = lipc::watch(PORT, "usbConfigured", move |event| {
        if event.is_some() && !is_old.load(Ordering::Relaxed) {
            tell();
        }
    })?;
    Ok([power, port])
}

/// What is mounted there, when something is.
fn device() -> Option<PathBuf> {
    let mounts = fs::read_to_string(MOUNTS).ok()?;
    mounts.lines().find_map(|line| {
        let mut fields = line.split(' ');
        let device = fields.next()?;
        (fields.next() == Some(PLACE)).then(|| device.into())
    })
}

impl Drive {
    /// Fails on a Kindle that shows its books to a computer in another way.
    pub fn find() -> io::Result<Self> {
        let port = fs::read_dir(PORTS)?.next().ok_or(ErrorKind::NotFound)??;
        let drive = Self {
            device: device().ok_or(ErrorKind::NotFound)?,
            given: port.path().join("device/gadget/lun0/file"),
            is_connected: port.path().join("connected"),
        };
        drive.is_open()?;
        Ok(drive)
    }

    /// False when the computer went away first, and the drive is still here.
    pub fn give(&self) -> io::Result<bool> {
        if serve(GIVEN, GIVING) {
            return Ok(true);
        }
        info!("no computer took the drive");
        self.mount().map(|()| false)
    }

    /// Whether the computer still has it, unless the port tells otherwise. Not every port
    /// tells that nothing is at its other end: the system then does.
    pub fn is_given(&self) -> bool {
        let is_alone = fs::read(&self.is_connected).is_ok_and(|told| told.starts_with(b"0"));
        !is_alone && self.is_open().unwrap_or(true)
    }

    /// A computer that ejects a drive has the port close it.
    fn is_open(&self) -> io::Result<bool> {
        Ok(!fs::read(&self.given)?.trim_ascii().is_empty())
    }

    /// Has it here again. `check` is told if the computer had not let go of it: what it
    /// left there is repaired before anything reads it.
    pub fn take_back(&self, check: impl FnOnce()) -> io::Result<()> {
        if !self.is_open()? {
            return self.mount();
        }
        // A computer that comes back meanwhile does not have it.
        fs::write(&self.given, "\n")?;
        check();
        let done = Command::new("fsck.vfat")
            .args(["-a", "-w"])
            .arg(&self.device)
            .output()?;
        match done.status.code() {
            Some(0) => {}
            Some(1) => info!("the drive was repaired"),
            _ => warn!(status = %done.status, "the drive cannot be repaired"),
        }
        self.mount()
    }

    fn mount(&self) -> io::Result<()> {
        if !serve(HERE, TAKING_BACK) {
            return Err(io::Error::other("the system does not take the drive back"));
        }
        // The interface of the maker keeps files open: the folders that were read before
        // would be told as they were.
        let (forget, what) = FORGET;
        fs::write(forget, what)
    }
}
