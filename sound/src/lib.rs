//! Reads what is listened to: its samples, its tags and its chapters. Nothing here knows
//! what plays it.

use std::fs::File;
use std::io::{self, Read, Seek};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

mod decoder;
#[cfg(ffmpeg)]
mod ffmpeg;
mod mp3;
mod mp4;

pub use decoder::{Decoder, Error, Tags};
pub use mp4::Mark;

/// The bytes of a file, wherever they come from.
pub trait Stream: Read + Seek + Send + Sync {}

impl<T: Read + Seek + Send + Sync> Stream for T {}

/// Tells what reads a file that it is not needed any more, from another thread.
#[derive(Debug, Clone, Default)]
pub struct Leave(Arc<AtomicBool>);

impl Leave {
    pub fn leave(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub fn is_asked(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// What a [`Decoder`] reads. It may be opened several times.
pub trait Source: Send + Sync {
    /// From its start. What waits for its bytes fails soon after it was asked to leave.
    fn open(&self, leave: &Leave) -> io::Result<Box<dyn Stream>>;

    /// What its name ends with, if it is known.
    fn extension(&self) -> Option<&str>;
}

impl Source for PathBuf {
    fn open(&self, _: &Leave) -> io::Result<Box<dyn Stream>> {
        Ok(Box::new(File::open(self)?))
    }

    fn extension(&self) -> Option<&str> {
        self.as_path().extension()?.to_str()
    }
}

/// The extensions of the files that a [`Decoder`] opens, and whose length it knows.
pub const EXTENSIONS: [&str; 8] = ["flac", "m4a", "m4b", "mp3", "oga", "ogg", "opus", "wav"];
