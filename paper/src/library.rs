//! The books of the device, as they are looked through: an author, their series, then
//! a volume.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;

use bathynomos_reader_core::naming;
use bathynomos_reader_core::shelf::{Kind, Series};

/// Which series are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    All,
    Started,
    Unread,
    Finished,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Order {
    #[default]
    Authors,
    Titles,
    /// The last that came is the first.
    Added,
    Read,
}

/// What is over the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// Goes to a letter.
    Letters,
    /// How the library is sorted.
    Order,
}

/// What the reader chose of the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browse {
    /// `None` for all of them.
    pub kind: Option<Kind>,
    pub shown: Shown,
    pub order: Order,
    /// The one whose series are seen. It is empty for those that nobody signed.
    pub author: Option<String>,
    pub card: Option<Card>,
}

/// Some of the series of the library, by their places in it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Author {
    /// Empty for the series that nobody signed.
    pub name: String,
    pub series: Vec<usize>,
}

/// What a name of a family may start with, when it has a capital.
const PARTICLES: [&str; 7] = ["De", "Des", "Du", "La", "Le", "Van", "Von"];

/// The name that people look for: that of the family, which is the last, before what
/// a comma sets apart.
fn family(name: &str) -> &str {
    let name = name.split(',').next().unwrap_or(name);
    let Some((given, last)) = name.rsplit_once(' ') else {
        return name;
    };
    let particle = given.rsplit(' ').next().unwrap_or(given);
    if PARTICLES.contains(&particle) {
        &name[name.len() - last.len() - 1 - particle.len()..]
    } else {
        last
    }
}

/// Those that nobody signed come last.
fn by_family(author: &Author) -> (bool, Natural, Natural) {
    let name = &*author.name;
    let family = Natural(plain(family(name)));
    (name.is_empty(), family, Natural(plain(name)))
}

/// Without the accents, which do not count in alphabetical order.
pub fn plain(text: &str) -> String {
    text.chars().map(letter).collect()
}

fn letter(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'à' | 'á' | 'â' | 'ä' | 'ã' | 'å' | 'æ' => 'a',
        'ç' => 'c',
        'è' | 'é' | 'ê' | 'ë' => 'e',
        'ì' | 'í' | 'î' | 'ï' => 'i',
        'ñ' => 'n',
        'ò' | 'ó' | 'ô' | 'ö' | 'õ' | 'ø' | 'œ' => 'o',
        'ù' | 'ú' | 'û' | 'ü' => 'u',
        'ý' | 'ÿ' => 'y',
        c => c,
    }
}

/// A text in the order in which people count.
#[derive(PartialEq, Eq)]
struct Natural(String);

impl Ord for Natural {
    fn cmp(&self, other: &Self) -> Ordering {
        naming::order(&self.0, &other.0).then_with(|| self.0.cmp(&other.0))
    }
}

impl PartialOrd for Natural {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The letter that a name is looked for under; '#' for what is not one.
fn initial(name: &str) -> char {
    let first = name.chars().find(|c| c.is_alphanumeric());
    let first = first.map(letter).filter(char::is_ascii_alphabetic);
    first.map_or('#', |c| c.to_ascii_uppercase())
}

pub fn initial_of_author(name: &str) -> char {
    initial(family(name))
}

pub fn initial_of_title(title: &str) -> char {
    initial(naming::without_article(title))
}

/// How many books of a series are read, and how many there are.
pub fn read(series: &Series) -> (usize, usize) {
    let books = series.books.unwrap_or(1);
    (books - series.unread.unwrap_or(books).min(books), books)
}

impl Browse {
    /// The series that are shown, in their order.
    pub fn shown(&self, all: &[Series]) -> Vec<usize> {
        let is_shown = |series: &Series| {
            let (read, books) = read(series);
            let is_shown = match self.shown {
                Shown::All => true,
                Shown::Started => series.read.is_some() && read < books,
                Shown::Unread => series.read.is_none() && read == 0,
                Shown::Finished => read == books,
            };
            is_shown && self.kind.is_none_or(|kind| series.kind == Some(kind))
        };
        let shown = all.iter().enumerate().filter(|(_, it)| is_shown(it));
        let mut shown: Vec<usize> = shown.map(|(at, _)| at).collect();
        match self.order {
            Order::Authors | Order::Titles => shown.sort_by_cached_key(|&at| {
                let title = plain(naming::without_article(&all[at].title));
                (Natural(title), all[at].year)
            }),
            Order::Added => shown.sort_by_key(|&at| Reverse(all[at].added)),
            Order::Read => shown.sort_by_key(|&at| Reverse(all[at].read)),
        }
        shown
    }

    /// Those who made these series, each with their own: one that several signed is
    /// at each.
    pub fn authors(&self, all: &[Series]) -> Vec<Author> {
        let mut authors: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for at in self.shown(all) {
            let names = &all[at].authors;
            for name in names {
                authors.entry(name).or_default().push(at);
            }
            if names.is_empty() {
                authors.entry("").or_default().push(at);
            }
        }
        let authors = authors.into_iter().map(|(name, series)| Author {
            name: name.to_owned(),
            series,
        });
        let mut authors: Vec<Author> = authors.collect();
        authors.sort_by_cached_key(by_family);
        authors
    }

    /// The series of the author that is open.
    pub fn of_author(&self, all: &[Series]) -> Option<Author> {
        let name = self.author.as_ref()?;
        let is_theirs = |series: &Series| match &series.authors[..] {
            [] => name.is_empty(),
            authors => authors.contains(name),
        };
        let mut series = self.shown(all);
        series.retain(|&at| is_theirs(&all[at]));
        (!series.is_empty()).then(|| Author {
            name: name.clone(),
            series,
        })
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_reader_core::shelf::Key;

    use super::*;

    fn series(title: &str, authors: &[&str], (unread, books): (usize, usize)) -> Series {
        let key = Key {
            shelf: 0,
            id: title.to_owned(),
        };
        Series {
            authors: authors.iter().map(|&it| it.to_owned()).collect(),
            unread: Some(unread),
            books: Some(books),
            ..Series::named(key, title)
        }
    }

    #[test]
    fn a_family_is_looked_for_as_people_do() {
        for (name, letter) in [
            ("Ada Morel", 'M'),
            ("Ada K. Le Marin", 'L'),
            ("Le Marin", 'L'),
            ("Bo de Lin", 'L'),
            ("Hugo Marin, Jr.", 'M'),
            ("Eri Œrsted", 'O'),
            ("Orchard", 'O'),
            ("", '#'),
        ] {
            assert_eq!(initial_of_author(name), letter, "{name}");
        }
    }

    #[test]
    fn authors_are_sorted_by_family_and_have_all_their_series() {
        let all = [
            series("Anchor", &["Émile Dorin", "Ada Morel"], (1, 1)),
            series("Boats", &[], (1, 1)),
            series("Citadel", &["Ada Morel"], (1, 1)),
            series("Dawn", &["Zoe Eck"], (1, 1)),
        ];
        let browse = Browse::default();
        let authors = browse.authors(&all);
        let told: Vec<_> = authors.iter().map(|it| (&*it.name, &*it.series)).collect();
        assert_eq!(
            told,
            [
                ("Émile Dorin", &[0][..]),
                ("Zoe Eck", &[3]),
                ("Ada Morel", &[0, 2]),
                ("", &[1])
            ]
        );
        let initials: Vec<char> = authors
            .iter()
            .map(|it| initial_of_author(&it.name))
            .collect();
        assert_eq!(initials, ['D', 'E', 'M', '#']);
        assert_eq!(initial_of_title("Les Écluses"), 'E');
    }

    #[test]
    fn only_some_series_are_shown() {
        let mut all = [
            series("Anchor", &[], (1, 1)),
            series("Boats", &[], (0, 3)),
            series("Citadel", &[], (2, 3)),
            series("Dawn", &[], (1, 1)),
        ];
        all[2].kind = Some(Kind::Manga);
        all[2].read = Some(jiff::Timestamp::UNIX_EPOCH);
        all[3].read = Some(jiff::Timestamp::UNIX_EPOCH);
        let shown = |shown, kind| {
            let browse = Browse {
                shown,
                kind,
                ..Browse::default()
            };
            browse.shown(&all)
        };
        assert_eq!(shown(Shown::All, None), [0, 1, 2, 3]);
        assert_eq!(shown(Shown::Unread, None), [0]);
        assert_eq!(shown(Shown::Finished, None), [1]);
        assert_eq!(shown(Shown::Started, None), [2, 3]);
        assert_eq!(shown(Shown::Started, Some(Kind::Manga)), [2]);
        assert!(shown(Shown::Finished, Some(Kind::Manga)).is_empty());
    }
}
