//! Reads what is listened to: its samples, its tags and its chapters. Nothing here knows
//! what plays it.

mod decoder;
mod mp4;

pub use decoder::{Decoder, Error, Tags};
pub use mp4::Mark;

/// The extensions of the files that a [`Decoder`] opens.
pub const EXTENSIONS: [&str; 8] = ["aac", "flac", "m4a", "m4b", "mp3", "oga", "ogg", "wav"];
