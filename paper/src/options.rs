//! What the reader chose of what Paper shows, for all the books.

use std::io;
use std::path::PathBuf;

use bathynomos_kit::files;
use serde::{Deserialize, Serialize};

/// What shows the reader where they are in a book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Options {
    /// The cover is seen before the page, as a book that is under way is opened.
    pub cover: bool,
    /// The controls of a novel show its chapters along a line.
    pub chapters: bool,
    /// A thin line under the page of a novel is as long as what is read.
    pub line: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            cover: false,
            chapters: true,
            line: false,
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
