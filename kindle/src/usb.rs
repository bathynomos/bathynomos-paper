//! The cable to a computer, which sees the drive as it sees that of a phone.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::thread;

use bathynomos_mtp::functionfs::Endpoints;
use bathynomos_mtp::{Identity, News, Share, serve};
use bathynomos_paper::device::{Event, Tell};
use tracing::warn;

const CONTROLLERS: &str = "/sys/class/udc";
/// Its system keeps there what only it can read, and what it would miss.
const HIDDEN: &str = "system";

/// Shows this drive on a thread of its own, from now on. `usb` is the directory that
/// `usb.sh` made: Paper does without the cable if it fails.
pub fn start(usb: PathBuf, drive: PathBuf, tell: Tell) -> io::Result<()> {
    let share = Share {
        root: drive,
        hidden: vec![HIDDEN.to_owned()],
    };
    thread::Builder::new()
        .name("usb".to_owned())
        .spawn(move || {
            if let Err(error) = show(&usb, &share, &tell) {
                warn!(%error, "computers do not see the books");
            }
        })?;
    Ok(())
}

fn show(usb: &Path, share: &Share, tell: &Tell) -> io::Result<()> {
    let gadget = usb.join("gadget");
    let controller = fs::read_dir(CONTROLLERS)?.next();
    let controller = controller.ok_or(io::ErrorKind::NotFound)??;
    // The same as the computer reads before it speaks to Paper.
    let told = |name: &str| -> io::Result<String> {
        let told = fs::read_to_string(gadget.join("strings/0x409").join(name))?;
        Ok(told.trim_end().to_owned())
    };
    let identity = Identity {
        name: told("product")?,
        maker: told("manufacturer")?,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        serial: told("serialnumber")?,
    };
    let mut endpoints = Endpoints::open(&usb.join("endpoints"), &controller.path())?;
    let name = controller.file_name();
    fs::write(gadget.join("UDC"), name.as_encoded_bytes())?;
    let error = serve(&mut endpoints, share, &identity, |news| match news {
        News::Copying { .. } => tell(Event::Copying),
        News::Settled => tell(Event::Books),
    });
    // A computer is not to wait for answers that will not come.
    fs::write(gadget.join("UDC"), "\n")?;
    Err(error)
}
