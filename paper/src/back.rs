//! Where the reader was as a computer took the drive, for Paper to open there once the
//! drive is back.

use std::fs;
use std::io;
use std::path::PathBuf;

use bathynomos_kit::files;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::last::Named;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Place {
    Book(Named),
    Library,
    Settings,
}

/// The file that keeps it.
pub struct Back(PathBuf);

impl Back {
    pub const fn new(file: PathBuf) -> Self {
        Self(file)
    }

    pub fn keep(&self, place: &Place) {
        if let Err(error) = files::keep(&self.0, place) {
            warn!(%error, "Paper opens on its home screen once the drive is back");
        }
    }

    /// Tells it once.
    pub fn take(&self) -> Option<Place> {
        let place = files::read_undamaged(&self.0).unwrap_or_default();
        if let Err(error) = fs::remove_file(&self.0)
            && error.kind() != io::ErrorKind::NotFound
        {
            warn!(%error, "Paper may open again where the reader was");
        }
        place
    }
}
