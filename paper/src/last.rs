//! The book that was read last, and its cover as the ink shows it: it is there without
//! its server, and after a restart.

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use bathynomos_kit::files;
use serde::{Deserialize, Serialize};
use tracing::warn;

use crate::picture::Grey;

pub struct Last {
    file: PathBuf,
    book: Option<Named>,
    cover: Option<Arc<Grey>>,
    is_kept: bool,
}

/// By the name that it has from one run to the next.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Named {
    pub name: String,
    /// Else it is on this device.
    pub is_of_server: bool,
}

/// The first line of the file: the pixels follow.
#[derive(Serialize, Deserialize)]
struct Head {
    book: Named,
    width: u32,
    height: u32,
}

impl Last {
    pub fn open(file: PathBuf) -> Self {
        let kept = fs::read(&file).and_then(|kept| read(&kept));
        let (book, cover) = match kept {
            Ok((book, cover)) => (Some(book), Some(Arc::new(cover))),
            Err(error) => {
                if error.kind() != io::ErrorKind::NotFound {
                    warn!(%error, "the last cover cannot be read");
                }
                (None, None)
            }
        };
        Self {
            file,
            book,
            cover,
            is_kept: true,
        }
    }

    pub fn book(&self) -> Option<&Named> {
        self.book.as_ref()
    }

    pub fn cover(&self) -> Option<&Arc<Grey>> {
        self.cover.as_ref()
    }

    /// This book is read now, or none is known any more.
    pub fn follow(&mut self, book: Option<Named>) {
        if self.book != book {
            (self.book, self.cover, self.is_kept) = (book, None, false);
        }
    }

    pub fn learn(&mut self, cover: Arc<Grey>) {
        if self.book.is_some() {
            (self.cover, self.is_kept) = (Some(cover), false);
        }
    }

    /// Writes what changed: it takes a moment, when nobody waits for a page.
    pub fn keep(&mut self) {
        if self.is_kept {
            return;
        }
        let kept = match (&self.book, &self.cover) {
            (Some(book), Some(cover)) => {
                write(book, cover).and_then(|content| files::replace(&self.file, &content))
            }
            _ => match fs::remove_file(&self.file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            },
        };
        if let Err(error) = kept {
            warn!(%error, "the last cover is not kept");
        }
        self.is_kept = true;
    }
}

fn write(book: &Named, cover: &Grey) -> io::Result<Vec<u8>> {
    let mut content = serde_json::to_vec(&Head {
        book: book.clone(),
        width: cover.width,
        height: cover.height,
    })?;
    content.push(b'\n');
    content.extend_from_slice(&cover.pixels);
    Ok(content)
}

fn read(kept: &[u8]) -> io::Result<(Named, Grey)> {
    let end = kept.iter().position(|byte| *byte == b'\n');
    let (head, pixels) = kept.split_at(end.unwrap_or(kept.len()));
    let Head {
        book,
        width,
        height,
    } = serde_json::from_slice(head)?;
    let pixels = pixels.get(1..).unwrap_or_default().to_vec();
    if u64::from(width) * u64::from(height) != pixels.len() as u64 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let cover = Grey {
        width,
        height,
        pixels,
    };
    Ok((book, cover))
}
