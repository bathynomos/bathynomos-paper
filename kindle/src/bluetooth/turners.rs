//! The buttons of the page turners, which the system has come and go as they do.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use evdev::{BusType, Device, EventSummary, KeyCode};
use nix::sys::inotify::{AddWatchFlags, InitFlags, Inotify};
use tracing::{info, warn};

use bathynomos_paper::device::{Event, Tell};

const PLACE: &str = "/dev/input";
const ON: [KeyCode; 4] = [
    KeyCode::KEY_PAGEDOWN,
    KeyCode::KEY_DOWN,
    KeyCode::KEY_RIGHT,
    KeyCode::KEY_SPACE,
];
const BACK: [KeyCode; 3] = [KeyCode::KEY_PAGEUP, KeyCode::KEY_UP, KeyCode::KEY_LEFT];
/// What a key that goes down is worth: held, it repeats.
const DOWN: i32 = 1;

/// Whether a key goes on, or back.
fn goes_on(key: KeyCode) -> Option<bool> {
    let is_back = BACK.contains(&key);
    (is_back || ON.contains(&key)).then_some(!is_back)
}

/// The names of those whose buttons are heard.
#[derive(Clone, Default)]
pub struct Turners(Arc<Mutex<Vec<String>>>);

impl Turners {
    fn names(&self) -> MutexGuard<'_, Vec<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The system may add to the name what the keys are for.
    pub fn has(&self, name: &str) -> bool {
        self.names().iter().any(|it| it.starts_with(name))
    }

    /// Follows those that are there and those that come, each on a thread of its own, and
    /// tells when one comes or leaves.
    pub fn watch(&self, tell: &Tell, change: impl Fn() + Send + Sync + 'static) -> io::Result<()> {
        let watch = Inotify::init(InitFlags::IN_CLOEXEC)?;
        watch.add_watch(PLACE, AddWatchFlags::IN_CREATE)?;
        let (turners, tell) = (self.clone(), Arc::clone(tell));
        let change: Arc<dyn Fn() + Send + Sync> = Arc::new(change);
        let follow = move |place: &Path| {
            if let Err(error) = turners.follow(place, &tell, &change) {
                warn!(%error, "a page turner is not heard");
            }
        };
        for entry in fs::read_dir(PLACE)? {
            follow(&entry?.path());
        }
        thread::Builder::new()
            .name("page turners".to_owned())
            .spawn(move || {
                while let Ok(events) = watch.read_events() {
                    for name in events.into_iter().filter_map(|it| it.name) {
                        follow(&PathBuf::from(PLACE).join(name));
                    }
                }
                warn!("no other page turner is heard");
            })?;
        Ok(())
    }

    /// Only the application hears it.
    fn follow(
        &self,
        place: &Path,
        tell: &Tell,
        change: &Arc<dyn Fn() + Send + Sync>,
    ) -> io::Result<()> {
        let name = place.file_name().and_then(OsStr::to_str);
        if !name.is_some_and(|it| it.starts_with("event")) {
            return Ok(());
        }
        let mut device = Device::open(place)?;
        let mut keys = device.supported_keys().into_iter().flat_map(|it| it.iter());
        let turns = keys.any(|key| goes_on(key).is_some());
        if device.input_id().bus_type() != BusType::BUS_BLUETOOTH || !turns {
            return Ok(());
        }
        device.grab()?;
        let name = device.name().unwrap_or_default().to_owned();
        let (turners, tell, change) = (self.clone(), Arc::clone(tell), Arc::clone(change));
        thread::Builder::new()
            .name("page turner".to_owned())
            .spawn(move || {
                info!("a page turner comes");
                turners.names().push(name.clone());
                change();
                while let Ok(events) = device.fetch_events() {
                    for event in events {
                        if let EventSummary::Key(_, key, DOWN) = event.destructure()
                            && let Some(is_forward) = goes_on(key)
                        {
                            tell(Event::Turn { is_forward });
                        }
                    }
                }
                info!("a page turner leaves");
                let mut names = turners.names();
                if let Some(at) = names.iter().position(|it| *it == name) {
                    names.swap_remove(at);
                }
                drop(names);
                change();
            })?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_page_turners_go_on_or_back() {
        assert_eq!(goes_on(KeyCode::KEY_DOWN), Some(true));
        assert_eq!(goes_on(KeyCode::KEY_UP), Some(false));
        assert_eq!(goes_on(KeyCode::KEY_A), None);
    }
}
