//! Reads what is listened to: its samples, its tags and its chapters. Nothing here knows
//! what plays it.

use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::PathBuf;

mod decoder;
mod mp3;
mod mp4;

pub use decoder::{Decoder, Error, Tags};
pub use mp4::Mark;

/// The bytes of a file, wherever they come from.
pub trait Stream: Read + Seek + Send + Sync {}

impl<T: Read + Seek + Send + Sync> Stream for T {}

/// What a [`Decoder`] reads. It may be opened several times.
pub trait Source: Send + Sync {
    /// From its start.
    fn open(&self) -> io::Result<Box<dyn Stream>>;

    /// What its name ends with, if it is known.
    fn extension(&self) -> Option<&str>;
}

impl Source for PathBuf {
    fn open(&self) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(File::open(self)?))
    }

    fn extension(&self) -> Option<&str> {
        self.as_path().extension()?.to_str()
    }
}

/// The extensions of the files that a [`Decoder`] opens, and whose length it knows.
pub const EXTENSIONS: [&str; 7] = ["flac", "m4a", "m4b", "mp3", "oga", "ogg", "wav"];
