//! A Kindle, through FBInk for its screen, evdev for the finger, and lipc, the
//! service of its own system, for all the rest.

use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_ink::canvas::{Canvas, Rect};

use jiff::Timestamp;
use tracing::warn;

use crate::cover::Cover;
use crate::finger;
use crate::screen::Screen;
use crate::system::{self, MOST_LIGHT, System};
use bathynomos_paper::device::{Device, Light, Refresh, Status, Tell};

/// The system only sleeps after minutes without a finger.
const STAY_AWAKE_EVERY: Duration = Duration::from_secs(30);

pub struct Kindle {
    screen: Screen,
    system: System,
    has_stayed_awake: Option<Instant>,
    /// Directories with a file for each start that may have been no good.
    starts: Vec<PathBuf>,
}

impl Kindle {
    /// Takes the screen and the finger until it ends, and tells what happens.
    /// Empties `starts` once the reader was answered.
    pub fn open(tell: &Tell, starts: Vec<PathBuf>) -> io::Result<Self> {
        let screen = Screen::open()?;
        let cover = Cover::lay(Arc::clone(tell))?;
        let grip = finger::follow(screen.size(), Arc::clone(tell))?;
        Ok(Self {
            screen,
            system: System::start(grip, cover, tell)?,
            has_stayed_awake: None,
            starts,
        })
    }
}

/// Removes the files of a directory, for good even if the power goes.
fn empty(directory: &Path) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        fs::remove_file(entry?.path())?;
    }
    File::open(directory)?.sync_all()
}

impl Device for Kindle {
    fn size(&self) -> (u16, u16) {
        self.screen.size()
    }

    fn show(&mut self, canvas: &Canvas, area: Rect, refresh: Refresh) -> io::Result<()> {
        self.screen.show(canvas, area, refresh)
    }

    fn status(&self) -> Status {
        self.system.status()
    }

    fn light(&self) -> Light {
        self.system.light()
    }

    fn most_light(&self) -> u8 {
        MOST_LIGHT
    }

    fn look(&mut self) {
        self.system.look();
    }

    fn set_light(&mut self, light: Light) {
        self.system.set_light(light);
    }

    fn set_airplane(&mut self, is_on: bool) {
        self.system.set_airplane(is_on);
    }

    fn set_wifi(&mut self, is_on: bool) {
        self.system.set_wifi(is_on);
    }

    fn search_networks(&mut self) {
        self.system.search_networks();
    }

    fn join_network(&mut self, name: &str, password: Option<&str>) {
        self.system.join_network(name, password);
    }

    fn forget_network(&mut self, name: &str) {
        self.system.forget_network(name);
    }

    fn set_time(&mut self, time: Timestamp) {
        system::set_time(time);
    }

    fn sleep(&mut self) {
        self.system.sleep();
    }

    fn has_answered(&mut self) {
        for starts in self.starts.drain(..) {
            if let Err(error) = empty(&starts) {
                warn!(%error, "this start counts as a failure");
            }
        }
    }

    fn stay_awake(&mut self) {
        let is_recent = |last: Instant| last.elapsed() < STAY_AWAKE_EVERY;
        if !self.has_stayed_awake.is_some_and(is_recent) {
            self.has_stayed_awake = Some(Instant::now());
            self.system.stay_awake();
        }
    }

    fn put_off_stop(&mut self, time: Duration) {
        self.system.put_off_stop(time);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_is_emptied_and_stays() -> io::Result<()> {
        let starts = tempfile::tempdir()?;
        for name in ["failed.0", "turned-off.0"] {
            File::create(starts.path().join(name))?;
        }
        empty(starts.path())?;
        assert_eq!(fs::read_dir(starts.path())?.count(), 0);
        Ok(())
    }
}
