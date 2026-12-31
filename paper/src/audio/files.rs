//! Finds the audiobooks, or the albums, among the files of a directory, by what these tell of themselves
//! or else by where they are.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bathynomos_audio_core::book::{Book, File, Mark};
use bathynomos_kit::files as kept_files;
use bathynomos_reader_core::archive::in_order;
use bathynomos_sound::{Decoder, EXTENSIONS, Error};
use serde::{Deserialize, Serialize};
use tracing::warn;

use super::{Kind, Record, Sound};

/// Deeper than any collection is sorted.
const DEEPEST: usize = 8;
/// The names of the directories of a book in several parts, before their numbers.
const DISCS: [&str; 6] = ["cd", "disc", "disk", "disque", "part", "partie"];

/// What a file told, for as long as it is the same.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Known {
    size: u64,
    /// Since 1970, in seconds.
    written: u64,
    told: Told,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct Told {
    title: Option<String>,
    album: Option<String>,
    author: Option<String>,
    disc: Option<u64>,
    number: Option<u64>,
    length: Duration,
    marks: Vec<(Option<String>, Duration)>,
}

/// By their places in the directory.
type Sounds = BTreeMap<PathBuf, Known>;

/// The records of this directory, by title.
pub fn read(kind: Kind, directory: &Path, known: &Path) -> Vec<Record> {
    let mut before: Sounds = kept_files::read(known)
        .unwrap_or_else(|error| {
            warn!(%error, "the sounds are read again");
            None
        })
        .unwrap_or_default();
    let mut found = Vec::new();
    find(directory, 0, &mut found);
    let (mut sounds, mut has_changed) = (Sounds::new(), false);
    for path in found {
        let Ok(place) = path.strip_prefix(directory) else {
            continue;
        };
        match look(&path, before.remove(place)) {
            Ok((sound, is_new)) => {
                has_changed |= is_new;
                sounds.insert(place.to_owned(), sound);
            }
            Err(error) => warn!(%error, "a file has no sound"),
        }
    }
    if (has_changed || !before.is_empty())
        && let Err(error) = kept_files::keep(known, &sounds)
    {
        warn!(%error, "what the sounds tell is not kept");
    }
    sort(kind, directory, sounds)
}

fn find(directory: &Path, depth: usize, found: &mut Vec<PathBuf>) {
    let entries = match fs::read_dir(directory) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return,
        Err(error) => return warn!(%error, "a directory of sounds is not read"),
    };
    for entry in entries.flatten() {
        let path = entry.path();
        // macOS writes a hidden file beside each other one.
        if entry.file_name().as_encoded_bytes().starts_with(b".") {
            continue;
        }
        // Links are not followed: they could lead in circles.
        match entry.file_type() {
            Ok(kind) if kind.is_dir() && depth < DEEPEST => find(&path, depth + 1, found),
            Ok(kind) if kind.is_file() && is_sound(&path) => found.push(path),
            _ => {}
        }
    }
}

fn is_sound(path: &Path) -> bool {
    let extension = path.extension().and_then(|it| it.to_str());
    extension.is_some_and(|it| {
        EXTENSIONS
            .iter()
            .any(|sound| sound.eq_ignore_ascii_case(it))
    })
}

/// What a file tells, and whether it was read to know it.
fn look(path: &Path, before: Option<Known>) -> Result<(Known, bool), Error> {
    let about = fs::metadata(path)?;
    let written = about.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    let written = written.duration_since(UNIX_EPOCH).unwrap_or_default();
    let (size, written) = (about.len(), written.as_secs());
    if let Some(before) = before.filter(|it| (it.size, it.written) == (size, written)) {
        return Ok((before, false));
    }
    let told = told(Decoder::open(path)?);
    let known = Known {
        size,
        written,
        told,
    };
    Ok((known, true))
}

fn told(mut decoder: Decoder) -> Told {
    let marks = decoder.marks().iter();
    let marks = marks.map(|it| (it.title.clone(), it.start)).collect();
    let length = decoder.length().unwrap_or_default();
    let tags = decoder.tags();
    Told {
        title: tags.title,
        album: tags.album,
        author: tags.album_artist.or(tags.artist),
        disc: tags.disc,
        number: tags.number,
        length,
        marks,
    }
}

/// The files of one directory, or of its discs, that tell the same record.
fn sort(kind: Kind, directory: &Path, sounds: Sounds) -> Vec<Record> {
    let mut books: BTreeMap<(PathBuf, String), Vec<(PathBuf, Known)>> = BTreeMap::new();
    for (place, known) in sounds {
        let told = &known.told;
        let within = home(&place).to_owned();
        let name = match &told.album {
            Some(album) => album.clone(),
            // One that nothing gathers with others is a book by itself.
            None if within.as_os_str().is_empty() || is_whole(&place) => stem(&place),
            None => String::new(),
        };
        books
            .entry((within, name))
            .or_default()
            .push((place, known));
    }
    let books = books.into_iter();
    let books =
        books.map(|((within, name), files)| record((kind, directory), &within, name, files));
    let mut books: Vec<_> = books.collect();
    books.sort_by(|a, b| in_order(Path::new(&a.title), Path::new(&b.title)));
    books
}

fn record(
    (kind, directory): (Kind, &Path),
    within: &Path,
    name: String,
    files: Vec<(PathBuf, Known)>,
) -> Record {
    let added = files.iter().map(|(_, known)| known.written).max();
    let files = files.into_iter().map(|(place, known)| (place, known.told));
    let mut files: Vec<_> = files.collect();
    // Numbers put them in order when each has its own.
    let is_numbered = files.iter().all(|(_, told)| told.number.is_some());
    files.sort_by(|(a, one), (b, other)| {
        let names = in_order(a, b);
        if is_numbered {
            let number = |told: &Told| (told.disc, told.number);
            let discs = in_order(directory_of(a), directory_of(b));
            discs.then(number(one).cmp(&number(other))).then(names)
        } else {
            names
        }
    });
    let id = within.join(&name).to_string_lossy().into_owned();
    let of_directory = |path: &Path| {
        let name = path.file_name();
        name.map(|it| it.to_string_lossy().into_owned())
    };
    let first = files.first().map(|(_, told)| told);
    let title = match first {
        Some(Told {
            album: None,
            title: Some(title),
            ..
        }) if !name.is_empty() => title.clone(),
        _ if name.is_empty() => of_directory(within).unwrap_or_default(),
        _ => name.clone(),
    };
    // Without tags, books are sorted as `Author/Title/01.mp3`, or `Author/Title.m4b`.
    let above = if name.is_empty() {
        within.parent().and_then(of_directory)
    } else {
        of_directory(within).filter(|it| *it != title)
    };
    let author = first.and_then(|it| it.author.clone()).or(above);
    let parts = files.iter().map(|(place, told)| {
        // Each file of a book may tell the title of the book in place of its own.
        let is_own = |it: &String| kind == Kind::Music || *it != title;
        let own = told.title.clone().filter(is_own);
        // A song is whole, whatever is marked in it.
        let marks = match kind {
            Kind::Audiobook => &told.marks[..],
            Kind::Music => &[],
        };
        File {
            id: place.to_string_lossy().into_owned(),
            title: own.unwrap_or_else(|| stem(place)),
            length: told.length,
            marks: marks
                .iter()
                .map(|(title, start)| Mark {
                    title: title.clone(),
                    start: *start,
                })
                .collect(),
        }
    });
    let book = Book::new(parts.collect());
    let sounds = files.iter().map(|(at, _)| Sound::Here(directory.join(at)));
    Record {
        kind,
        id,
        author: author.unwrap_or_default(),
        added: added.unwrap_or_default(),
        book,
        sounds: sounds.collect(),
        title,
    }
}

fn directory_of(place: &Path) -> &Path {
    place.parent().unwrap_or(place)
}

/// The directory of the book that a file is of.
fn home(place: &Path) -> &Path {
    let directory = directory_of(place);
    let is_disc = directory.file_name().is_some_and(|name| {
        let name = name.to_string_lossy().to_lowercase();
        DISCS.iter().any(|disc| {
            let number = name.strip_prefix(disc).map(str::trim);
            number.is_some_and(|it| !it.is_empty() && it.bytes().all(|it| it.is_ascii_digit()))
        })
    });
    if is_disc {
        directory_of(directory)
    } else {
        directory
    }
}

/// Whether it is made to hold a book on its own.
fn is_whole(place: &Path) -> bool {
    place
        .extension()
        .is_some_and(|it| it.eq_ignore_ascii_case("m4b"))
}

fn stem(place: &Path) -> String {
    let stem = place.file_stem().unwrap_or_default();
    stem.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::tests::file;

    fn sounds(files: &[(&str, Told)]) -> Sounds {
        let files = files.iter().map(|(place, told)| {
            let known = Known {
                size: 0,
                written: 0,
                told: told.clone(),
            };
            (PathBuf::from(place), known)
        });
        files.collect()
    }

    /// The titles, the authors and the files.
    fn sorted(files: &[(&str, Told)]) -> Vec<(String, String, Vec<PathBuf>)> {
        let books = sort(Kind::Audiobook, Path::new(""), sounds(files)).into_iter();
        let place = |sound| match sound {
            Sound::Here(file) => file,
            Sound::Far(song) => song.id.into(),
        };
        books
            .map(|it| {
                let files = it.sounds.into_iter().map(place).collect();
                (it.title, it.author, files)
            })
            .collect()
    }

    fn expected(books: &[(&str, &str, &[&str])]) -> Vec<(String, String, Vec<PathBuf>)> {
        let books = books.iter().map(|(title, author, files)| {
            let files = files.iter().map(PathBuf::from).collect();
            ((*title).to_owned(), (*author).to_owned(), files)
        });
        books.collect()
    }

    #[test]
    fn files_without_tags_are_sorted_by_their_places() {
        let none = Told::default();
        let books = sorted(&[
            ("Ada Morel/Lantern/CD 10/1.mp3", none.clone()),
            ("Ada Morel/Lantern/CD 2/1.mp3", none.clone()),
            ("Ada Morel/Harbour.m4b", none.clone()),
            ("Ada Morel/Mill.m4b", none.clone()),
            ("Alone.mp3", none),
        ]);
        let lantern: &[&str] = &[
            "Ada Morel/Lantern/CD 2/1.mp3",
            "Ada Morel/Lantern/CD 10/1.mp3",
        ];
        assert_eq!(
            books,
            expected(&[
                ("Alone", "", &["Alone.mp3"]),
                ("Harbour", "Ada Morel", &["Ada Morel/Harbour.m4b"]),
                ("Lantern", "Ada Morel", lantern),
                ("Mill", "Ada Morel", &["Ada Morel/Mill.m4b"]),
            ])
        );
    }

    #[test]
    fn tags_tell_a_book_and_the_order_of_its_files() {
        let of = |album: &str, title: &str, number| Told {
            title: Some(title.to_owned()),
            album: Some(album.to_owned()),
            author: Some("Ada Morel".to_owned()),
            number: Some(number),
            ..Told::default()
        };
        let files = [
            ("all/a.mp3", of("Harbour", "Storm", 2)),
            ("all/b.mp3", of("Harbour", "Harbour", 1)),
            ("all/c.mp3", of("Mill", "Wheel", 1)),
        ];
        let books = sorted(&files);
        let harbour: &[&str] = &["all/b.mp3", "all/a.mp3"];
        assert_eq!(
            books,
            expected(&[
                ("Harbour", "Ada Morel", harbour),
                ("Mill", "Ada Morel", &["all/c.mp3"]),
            ])
        );
        let books = sort(Kind::Audiobook, Path::new(""), sounds(&files));
        let chapters = books[0].book.chapters().iter();
        let chapters: Vec<_> = chapters.filter_map(|it| it.title.as_deref()).collect();
        assert_eq!(chapters, ["b", "Storm"]);
        // A song often has the name of its album.
        let albums = sort(Kind::Music, Path::new(""), sounds(&files));
        let songs = albums[0].book.chapters().iter();
        let songs: Vec<_> = songs.filter_map(|it| it.title.as_deref()).collect();
        assert_eq!(songs, ["Harbour", "Storm"]);
    }

    #[test]
    fn a_file_is_read_once_for_as_long_as_it_is_the_same() -> io::Result<()> {
        let place = tempfile::tempdir()?;
        let known = place.path().join("known.json");
        let books = place.path().join("audiobooks");
        assert!(read(Kind::Audiobook, &books, &known).is_empty());
        fs::create_dir(&books)?;
        let storm = file(&books, 1, 2)?;
        // One that cannot be read may be on its way to the device.
        fs::write(books.join("nothing.mp3"), "nothing")?;
        assert_eq!(read(Kind::Audiobook, &books, &known).len(), 1);
        let count = || Ok::<_, io::Error>(kept_files::read::<Sounds>(&known)?.map(|it| it.len()));
        assert_eq!(count()?, Some(1));
        let first = fs::metadata(&known)?.modified()?;
        assert_eq!(read(Kind::Audiobook, &books, &known).len(), 1);
        assert_eq!(fs::metadata(&known)?.modified()?, first);
        fs::remove_file(storm)?;
        assert!(read(Kind::Audiobook, &books, &known).is_empty());
        assert_eq!(count()?, Some(0));
        Ok(())
    }
}
