//! What the reader chose of what Paper shows, for all the books.

use std::io;
use std::path::PathBuf;

use bathynomos_kit::files;
use serde::{Deserialize, Serialize};

use crate::library::Look;
use crate::tailscale;
use crate::words::{Language, Words};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// The cover is seen before the page, as a book that is under way is opened.
    pub cover: bool,
    /// The controls of a novel show its chapters along a line.
    pub chapters: bool,
    /// A thin line under the page of a novel is as long as what is read.
    pub line: bool,
    /// How the library is shown, and whether it only has what is on the device.
    pub look: Look,
    pub is_only_here: bool,
    /// That of the device until the reader chooses.
    pub language: Option<Language>,
    /// The network sets the time when it is there.
    pub is_on_network_time: bool,
    /// By its name, or that of the device.
    pub zone: Option<String>,
    /// The reader answered as they were asked for it.
    pub is_zone_asked: bool,
    /// How long the device waits for the reader before it sleeps, in minutes.
    pub patience: u8,
    /// How Tailscale names the device, once the reader has.
    pub name: Option<String>,
}

/// Those that the reader goes through.
const PATIENCES: [u8; 5] = [5, 10, 15, 30, 60];

impl Options {
    /// In the language of the reader, or `those` of the device.
    pub fn words(&self, those: &'static Words) -> &'static Words {
        self.language.map_or(those, Language::words)
    }

    pub fn name(&self) -> &str {
        self.name.as_deref().unwrap_or(tailscale::NAME)
    }

    /// The shorter one and the longer one, unless it is at an end.
    pub fn patience_beside(&self) -> [Option<u8>; 2] {
        let mut sorted = PATIENCES.into_iter();
        [
            sorted.clone().rfind(|it| *it < self.patience),
            sorted.find(|it| *it > self.patience),
        ]
    }
}

impl Default for Options {
    fn default() -> Self {
        Self {
            cover: false,
            chapters: true,
            line: false,
            look: Look::Covers,
            is_only_here: false,
            language: None,
            is_on_network_time: true,
            zone: None,
            is_zone_asked: false,
            patience: 10,
            name: None,
        }
    }
}

/// The same, in the file that keeps them.
pub struct Chosen {
    pub options: Options,
    file: PathBuf,
}

impl Chosen {
    pub fn open(file: PathBuf) -> io::Result<Self> {
        let options = files::read_undamaged(&file)?.unwrap_or_default();
        Ok(Self { options, file })
    }

    pub fn change(&mut self, change: impl FnOnce(&mut Options)) -> io::Result<()> {
        change(&mut self.options);
        files::keep(&self.file, &self.options)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_chosen_is_kept() -> io::Result<()> {
        let place = tempfile::tempdir()?;
        let file = place.path().join("options.json");
        let mut chosen = Chosen::open(file.clone())?;
        assert_eq!(chosen.options, Options::default());
        chosen.change(|options| options.cover = true)?;
        assert!(Chosen::open(file)?.options.cover);
        Ok(())
    }
}
