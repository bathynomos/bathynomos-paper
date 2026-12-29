//! The side of the device in the Media Transfer Protocol: a computer sees a folder and
//! copies files to it, while the device goes on using its drive. This crate knows the
//! kernel of Linux, and no device.

mod codes;
pub mod functionfs;
mod objects;
mod pipe;
mod session;
#[cfg(test)]
mod tests;
mod wire;

use std::io;
use std::path::PathBuf;

/// The two bulk endpoints of the USB interface.
///
/// Of what goes wrong, `Interrupted` tells that the computer gave up what was under way,
/// and `ConnectionReset` that it starts again from nothing, or is gone.
pub trait Link {
    /// What the computer sends, up to a packet that is not full or to the end of the
    /// buffer, which holds a whole number of packets.
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize>;
    /// Writes it all. Nothing at all is a packet too, which ends what was sent before.
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// The most bytes of a packet.
    fn packet(&self) -> usize;
}

/// What the computer sees, but for the names that start with a dot.
#[derive(Debug, Clone)]
pub struct Share {
    pub root: PathBuf,
    /// Those at the top that it does not see either, nor may give.
    pub hidden: Vec<String>,
}

/// What the computer is told of the device.
#[derive(Debug, Clone)]
pub struct Identity {
    /// What the reader sees on the computer.
    pub name: String,
    pub maker: String,
    pub version: String,
    pub serial: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// A file is coming. Told as it starts, and then about once a second.
    Copying { name: String, done: u64, total: u64 },
    /// Nothing is under way any more, and the files may not be what they were.
    Settled,
}

/// Obeys the computers that are plugged in, one after the other, until the link itself
/// fails.
pub fn serve<L: Link>(
    link: &mut L,
    share: &Share,
    identity: &Identity,
    tell: impl Fn(News),
) -> io::Error {
    // The program may have ended during a copy.
    session::clean(&share.root.join(session::COMING));
    loop {
        let error = session::Session::new(link, share, identity, &tell).run();
        if error.kind() != io::ErrorKind::ConnectionReset {
            return error;
        }
    }
}
