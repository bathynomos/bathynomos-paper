//! Has Paper open as the Kindle starts, or no more, and removes it: the scripts of the
//! package do it, from the drive, and Paper tells what comes of them.

use std::fs::{self, File};
use std::io;
use std::os::fd::{AsFd as _, AsRawFd, OwnedFd};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};

use bathynomos_paper::device::{Event, Refusal, Tell};
use nix::unistd::dup2;
use tracing::{info, warn};

/// What has the system open Paper, among what it starts itself.
const JOB: &str = "/etc/upstart/bathynomos-paper.conf";
/// Only the interface of the maker asks for the code of the reader: Paper leaves it the start.
const CODE: &str = "/var/local/system/userpasswdenabled";

/// What `install.sh` ends with when it changed nothing for one of these.
const NEEDS_CHARGE: i32 = 2;
const NEEDS_ROOM: i32 = 3;

pub struct Startup {
    /// The package on the drive, where the scripts are.
    extension: PathBuf,
    /// Whether the system lets Paper open.
    is_possible: bool,
    is_on: Arc<AtomicBool>,
    tell: Tell,
    work: Option<JoinHandle<()>>,
}

impl Startup {
    pub fn find(extension: &Path, tell: &Tell) -> Self {
        let is_on = Path::new(JOB).exists();
        let is_possible = || {
            // Later models check that nothing changed in their system.
            let line = fs::read_to_string("/proc/cmdline").unwrap_or_default();
            let is_checked = line.contains("androidboot.veritymode");
            Path::new(JOB).parent().is_some_and(Path::exists)
                && !is_checked
                && !Path::new(CODE).exists()
        };
        Self {
            extension: extension.to_owned(),
            is_possible: is_on || is_possible(),
            is_on: Arc::new(AtomicBool::new(is_on)),
            tell: Arc::clone(tell),
            work: None,
        }
    }

    /// Or will be, once what was asked last is done. `None` on a Kindle where Paper cannot
    /// open by itself.
    pub fn is_on(&self) -> Option<bool> {
        self.is_possible.then(|| self.is_on.load(Ordering::Relaxed))
    }

    /// It takes seconds: a refusal is told.
    pub fn set(&mut self, is_wanted: bool) {
        let before = self.work.take();
        self.is_on.store(is_wanted, Ordering::Relaxed);
        let name = if is_wanted { "install" } else { "remove" };
        let script = self.extension.join(format!("startup/{name}.sh"));
        let (is_on, tell) = (Arc::clone(&self.is_on), Arc::clone(&self.tell));
        self.work = Some(thread::spawn(move || {
            wait(before);
            if let Err(refusal) = judge(&script, run(&script)) {
                is_on.store(Path::new(JOB).exists(), Ordering::Relaxed);
                tell(Event::Refused(refusal));
            }
        }));
    }

    /// Waits for the last change. The system is not to be left half written.
    pub fn finish(&mut self) {
        wait(self.work.take());
    }

    /// Removes Paper from the Kindle, and all that it kept. Tells whether it is gone.
    pub fn uninstall(&mut self) -> bool {
        self.finish();
        // The log is among what goes: a line that it cannot take would end Paper.
        let log = match let_go_of_log() {
            Ok(log) => log,
            Err(error) => {
                warn!(%error, "the log stays on the drive, and Paper with it");
                return false;
            }
        };
        let script = self.extension.join("uninstall.sh");
        let done = run(&script);
        if matches!(&done, Ok(done) if done.status.success()) {
            return true;
        }
        if write_log_to(&log).is_ok() {
            judge(&script, done).ok();
        }
        false
    }
}

impl Drop for Startup {
    fn drop(&mut self) {
        self.finish();
    }
}

fn wait(work: Option<JoinHandle<()>>) {
    if work.is_some_and(|work| work.join().is_err()) {
        warn!("the last change of the start failed");
    }
}

/// What Paper tells goes nowhere from now on. Gives where it went.
fn let_go_of_log() -> io::Result<OwnedFd> {
    let log = io::stderr().as_fd().try_clone_to_owned()?;
    write_log_to(&File::options().write(true).open("/dev/null")?)?;
    Ok(log)
}

fn write_log_to(file: &impl AsRawFd) -> io::Result<()> {
    dup2(file.as_raw_fd(), io::stderr().as_raw_fd())?;
    Ok(())
}

fn run(script: &Path) -> io::Result<Output> {
    Command::new("sh")
        .arg(script)
        .env("PAPER_OPEN", "yes")
        .output()
}

/// Tells what came of a script.
fn judge(script: &Path, done: io::Result<Output>) -> Result<(), Refusal> {
    match done {
        Ok(done) => {
            let told = String::from_utf8_lossy(&done.stdout);
            let status = done.status;
            info!(script = %script.display(), %status, told = told.trim(), "a script ran");
            match status.code() {
                Some(0) => Ok(()),
                Some(NEEDS_CHARGE) => Err(Refusal::Battery),
                Some(NEEDS_ROOM) => Err(Refusal::Room),
                _ => Err(Refusal::System),
            }
        }
        Err(error) => {
            warn!(%error, "a script of the package does not run");
            Err(Refusal::System)
        }
    }
}
