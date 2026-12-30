//! What the books of the device tell of themselves, which takes a while to read.

use std::io;
use std::sync::Arc;
use std::thread;

use bathynomos_reader_core::drive::Drives;

/// Tells `found` once they told something new.
pub fn read_inside(drives: Arc<Drives>, found: impl FnOnce() + Send + 'static) -> io::Result<()> {
    thread::Builder::new()
        .name("books".to_owned())
        .spawn(move || {
            if drives.read_inside() {
                found();
            }
        })?;
    Ok(())
}
