//! What is fetched from the network, and how far it is.

use std::io::{self, Read};
use std::time::Duration;

use bathynomos_kit::http;
use ureq::Agent;

const SILENT_FOR: Duration = Duration::from_secs(30);

/// What is at this address, which may take as long as it comes. It is cut at `largest`.
pub fn open(address: &str, largest: u64) -> http::Result<(impl Read + use<>, u64)> {
    let config = http::config()
        .timeout_global(None)
        .timeout_per_read(Some(SILENT_FOR));
    let agent: Agent = config.build().into();
    let body = agent.get(address).call()?.into_body();
    let length = body.content_length().unwrap_or(largest);
    Ok((
        body.into_with_config().limit(largest).reader(),
        length.max(1),
    ))
}

/// Tells how much was read, out of a hundred, and at each part whether to go on.
pub struct Watched<R, T, G> {
    reader: R,
    length: u64,
    read: u64,
    told: Option<u8>,
    tell: T,
    go_on: G,
}

impl<R: Read, T: FnMut(u8), G: FnMut() -> io::Result<()>> Watched<R, T, G> {
    pub fn new((reader, length): (R, u64), tell: T, go_on: G) -> Self {
        Self {
            reader,
            length,
            read: 0,
            told: None,
            tell,
            go_on,
        }
    }
}

impl<R: Read, T: FnMut(u8), G: FnMut() -> io::Result<()>> Read for Watched<R, T, G> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        (self.go_on)()?;
        let read = self.reader.read(into)?;
        self.read += read as u64;
        let share = (100 * self.read / self.length).min(100) as u8;
        if self.told.replace(share) != Some(share) {
            (self.tell)(share);
        }
        Ok(read)
    }
}
