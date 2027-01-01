//! A Kindle, through FBInk for its screen, evdev for the finger, and lipc, the
//! service of its own system, for all the rest.

use std::fs::{self, File, Permissions};
use std::io;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bathynomos_ink::canvas::{Canvas, Rect};

use jiff::Timestamp;
use tracing::warn;

use crate::buttons;
use crate::cover::Cover;
use crate::finger;
use crate::framework;
use crate::hold::Hold;
use crate::screen::Screen;
use crate::sound;
use crate::startup::Startup;
use crate::system::{self, MOST_LIGHT, System};
use crate::volume;
use bathynomos_paper::device::{Address, Device, Light, Refresh, Status, Tell};
use bathynomos_paper::player::Output;

/// What opens Paper, and the menu that KUAL reads: they follow the version that is fetched.
const START: &[u8] = include_bytes!("../package/extension/start.sh");
const MENU: &[u8] = include_bytes!("../package/extension/menu.json");
/// The scripts that Paper runs from the drive are its own, wherever it opened from.
const SCRIPTS: [(&str, &[u8]); 6] = [
    (
        "startup/install.sh",
        include_bytes!("../package/extension/startup/install.sh"),
    ),
    (
        "startup/remove.sh",
        include_bytes!("../package/extension/startup/remove.sh"),
    ),
    (
        "startup/boot.sh",
        include_bytes!("../package/extension/startup/boot.sh"),
    ),
    (
        "startup/bathynomos-paper.conf",
        include_bytes!("../package/extension/startup/bathynomos-paper.conf"),
    ),
    (
        "uninstall.sh",
        include_bytes!("../package/extension/uninstall.sh"),
    ),
    ("start.sh", START),
];

/// The system only sleeps after minutes without a finger.
const STAY_AWAKE_EVERY: Duration = Duration::from_secs(30);

pub struct Kindle {
    screen: Screen,
    system: System,
    has_stayed_awake: Option<Instant>,
    /// Directories with a file for each start that may have been no good.
    starts: Vec<PathBuf>,
    /// Files that are to be those of this version, until they are.
    renewed: Vec<(PathBuf, &'static [u8])>,
    startup: Option<Startup>,
}

impl Kindle {
    /// Takes the screen and the finger until it ends, and tells what happens.
    /// `programs` is a directory from which programs can run, and `kept` that of what goes
    /// from one start to the next. Once the reader was answered, empties `starts`, has the
    /// `package` open as this version does, and the `extension` of the drive have its menu
    /// and its scripts.
    pub fn open(
        tell: &Tell,
        hold: &Hold,
        starts: Vec<PathBuf>,
        programs: Option<&Path>,
        package: Option<&Path>,
        extension: Option<&Path>,
        kept: Option<&Path>,
    ) -> io::Result<Self> {
        let script = package.map(|package| (package.join("start.sh"), START));
        let of_drive = extension.map(|extension| {
            let files = SCRIPTS.into_iter().chain([("menu.json", MENU)]);
            files.map(|(file, content)| (extension.join(file), content))
        });
        let screen = Screen::open()?;
        if let Err(error) = framework::stand_in() {
            warn!(%error, "the interface of the maker has no stand-in");
        }
        let cover = Cover::lay(Arc::clone(tell))?;
        let mut grip = finger::follow(screen.size(), hold.clone(), Arc::clone(tell))?;
        if let Err(error) = buttons::follow(&mut grip, hold.clone(), tell) {
            warn!(%error, "the buttons do not turn the pages");
        }
        Ok(Self {
            screen,
            system: System::start(grip, cover, hold.clone(), programs, kept, tell)?,
            has_stayed_awake: None,
            starts,
            renewed: script
                .into_iter()
                .chain(of_drive.into_iter().flatten())
                .collect(),
            startup: extension.map(|extension| Startup::find(extension, tell)),
        })
    }

    /// Before the Kindle stops.
    pub fn finish(&mut self) {
        if let Some(startup) = &mut self.startup {
            startup.finish();
        }
    }

    /// Removes Paper, and all that it kept. Tells whether it is gone.
    pub fn uninstall(&mut self) -> bool {
        self.startup.as_mut().is_some_and(Startup::uninstall)
    }
}

/// Has this file hold this, if it does not. A script that runs goes on as it was.
fn renew(file: &Path, content: &[u8]) -> io::Result<()> {
    match fs::read(file) {
        Ok(before) if before == content => return Ok(()),
        // A package that is older may not have it.
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    if let Some(directory) = file.parent() {
        fs::create_dir_all(directory)?;
    }
    let new = file.with_added_extension("new");
    fs::write(&new, content)?;
    fs::set_permissions(&new, Permissions::from_mode(0o755))?;
    File::open(&new)?.sync_all()?;
    fs::rename(new, file)?;
    file.parent()
        .map_or(Ok(()), |directory| File::open(directory)?.sync_all())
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

    fn set_bluetooth(&mut self, is_on: bool) {
        self.system.set_bluetooth(is_on);
    }

    fn search_nearby(&mut self) {
        self.system.bluetooth.search();
    }

    fn connect(&mut self, address: &Address) {
        self.system.bluetooth.connect(address);
    }

    fn disconnect(&mut self, address: &Address) {
        self.system.bluetooth.disconnect(address);
    }

    fn forget_nearby(&mut self, address: &Address) {
        self.system.bluetooth.forget(address);
    }

    fn most_volume(&self) -> u8 {
        volume::MOST
    }

    fn set_volume(&mut self, step: u8) {
        self.system.bluetooth.set_volume(step);
    }

    fn tell_playing(&mut self, is_playing: bool) {
        self.system.bluetooth.tell_playing(is_playing);
    }

    fn play_sound(&mut self) {
        self.system.bluetooth.play_sound();
    }

    fn output(&self) -> Option<Arc<dyn Output>> {
        Some(Arc::new(sound::System::find(
            self.system.bluetooth.volume.clone(),
        )?))
    }

    fn set_time(&mut self, time: Timestamp) {
        system::set_time(time);
    }

    fn opens_at_start(&self) -> Option<bool> {
        self.startup.as_ref().and_then(Startup::is_on)
    }

    fn set_opens_at_start(&mut self, is_wanted: bool) {
        if let Some(startup) = &mut self.startup {
            startup.set(is_wanted);
        }
    }

    fn sleep(&mut self) {
        self.system.sleep();
    }

    fn wake(&mut self) {
        self.system.wake();
    }

    fn has_answered(&mut self) {
        for starts in self.starts.drain(..) {
            if let Err(error) = empty(&starts) {
                warn!(%error, "this start counts as a failure");
            }
        }
        for (file, content) in self.renewed.drain(..) {
            if let Err(error) = renew(&file, content) {
                warn!(%error, file = %file.display(), "this stays as the package has it");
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

    #[test]
    fn a_file_follows_the_version_that_runs() -> io::Result<()> {
        let package = tempfile::tempdir()?;
        let file = package.path().join("start.sh");
        fs::write(&file, "of an older version")?;
        for _ in 0..2 {
            renew(&file, b"of this one")?;
            assert_eq!(fs::read(&file)?, b"of this one");
        }
        assert_eq!(fs::metadata(&file)?.permissions().mode() & 0o777, 0o755);
        assert_eq!(fs::read_dir(package.path())?.count(), 1);
        Ok(())
    }
}
