//! The books of the device, which a computer may change while they are shown.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::Duration;

use bathynomos_reader_core::drive::Drives;

/// Files come one after the other: they are looked for once for several.
const CALM: Duration = Duration::from_secs(2);

pub struct Books(Sender<()>);

impl Books {
    /// Tells `found` each time that they were looked for again, on another thread, and
    /// once more when they told something new.
    pub fn follow(
        drives: Arc<Drives>,
        directories: Vec<PathBuf>,
        found: impl Fn() + Send + 'static,
    ) -> io::Result<Self> {
        let (ask, asked) = mpsc::channel();
        thread::Builder::new()
            .name("books".to_owned())
            .spawn(move || {
                loop {
                    if drives.read_inside() {
                        found();
                    }
                    if asked.recv().is_err() {
                        return;
                    }
                    while asked.recv_timeout(CALM).is_ok() {}
                    drives.show(&directories);
                    found();
                }
            })?;
        Ok(Self(ask))
    }

    pub fn look_again(&self) {
        // The thread only ends with this.
        self.0.send(()).ok();
    }
}
