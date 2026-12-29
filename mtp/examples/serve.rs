//! Shows a folder to the computer at the other end of a USB controller.
//! Usage: serve <mounted FunctionFS> <configured gadget> <controller> <folder>

use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use bathynomos_mtp::functionfs::Endpoints;
use bathynomos_mtp::{Identity, Share, serve};

fn main() -> Result<(), Box<dyn Error>> {
    let mut arguments = env::args().skip(1);
    let mut next = || arguments.next().ok_or("an argument is missing");
    let (mounted, gadget, controller, root) = (next()?, next()?, next()?, next()?);
    let share = Share {
        root: PathBuf::from(root),
        hidden: vec!["system".to_owned()],
    };
    let identity = Identity {
        name: "Example".to_owned(),
        maker: "BathynomOS".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        serial: "1".to_owned(),
    };
    let known = Path::new("/sys/class/udc").join(&controller);
    let mut endpoints = Endpoints::open(Path::new(&mounted), &known)?;
    fs::write(Path::new(&gadget).join("UDC"), controller)?;
    let error = serve(&mut endpoints, &share, &identity, |news| {
        println!("{news:?}")
    });
    Err(error.into())
}
