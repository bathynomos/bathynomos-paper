//! Reads what is listened to: its samples, its tags and its chapters. Nothing here knows
//! what plays it.

mod decoder;
mod mp3;
mod mp4;

pub use decoder::{Decoder, Error, Tags};
pub use mp4::Mark;

/// The extensions of the files that a [`Decoder`] opens, and whose length it knows.
pub const EXTENSIONS: [&str; 7] = ["flac", "m4a", "m4b", "mp3", "oga", "ogg", "wav"];
