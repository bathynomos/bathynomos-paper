//! The books of the device and of the servers, as they are looked through: an author,
//! their series, then a volume.

use std::cmp::{Ordering, Reverse};
use std::collections::BTreeMap;

use bathynomos_reader_core::naming;
use bathynomos_reader_core::shelf::{Kind, Series};
use bathynomos_reader_core::state::State;
use serde::{Deserialize, Serialize};

/// Whether books can come from a server.
pub fn has_servers(state: &State) -> bool {
    state
        .servers()
        .iter()
        .any(|(_, server)| server.account.kind.has_books())
}

/// Which series are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shown {
    #[default]
    All,
    Started,
    Unread,
    Finished,
}

impl Shown {
    /// Whether it has what is started, or finished.
    pub const fn has(self, is_started: bool, is_finished: bool) -> bool {
        match self {
            Self::All => true,
            Self::Started => is_started && !is_finished,
            Self::Unread => !is_started && !is_finished,
            Self::Finished => is_finished,
        }
    }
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

/// How they are shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Look {
    #[default]
    Covers,
    List,
}

/// A series of the library.
#[derive(Debug, Clone, Copy)]
pub struct Held<'a> {
    pub series: &'a Series,
    /// One of its books at least can be read without the network.
    pub is_here: bool,
}

/// What is over the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Card {
    /// Goes to a letter.
    Letters,
    /// Which series are shown.
    Shown,
    /// How the library is sorted.
    Order,
}

/// What the reader chose of the library.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Browse {
    /// `None` for all of them.
    pub kind: Option<Kind>,
    /// Only what can be read without the network is shown.
    pub is_only_here: bool,
    pub look: Look,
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
pub fn by_family(name: &str) -> impl Ord + use<> {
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

/// How many books of a series are read, and how many there are, where it is known.
pub fn read(series: &Series) -> Option<(usize, usize)> {
    let books = series.books?;
    Some((books - series.unread.unwrap_or(books).min(books), books))
}

/// Whether the reader has read all of it.
fn is_finished(series: &Series) -> bool {
    read(series).is_some_and(|(read, books)| read == books) || series.unread == Some(0)
}

/// Titles are looked for without their article.
pub fn by_title(title: &str) -> impl Ord + use<> {
    Natural(plain(naming::without_article(title)))
}

impl Browse {
    /// The books that are seen, whatever is over them.
    pub fn without_card(&self) -> Self {
        Self {
            card: None,
            ..self.clone()
        }
    }

    /// The series of all the shelves, each with only its books that are on the device
    /// where only those are shown.
    pub fn held<'a>(&self, state: &'a State, all: &'a [Series]) -> Vec<Held<'a>> {
        let held = all.iter().map(|series| {
            let here = state.on_device(series);
            Held {
                series: here.filter(|_| self.is_only_here).unwrap_or(series),
                is_here: here.is_some(),
            }
        });
        held.collect()
    }

    /// The series that are shown, in their order.
    pub fn shown(&self, all: &[Held<'_>]) -> Vec<usize> {
        let is_shown = |held: &Held<'_>| {
            let series = held.series;
            let is_started =
                series.read.is_some() || read(series).is_some_and(|(read, _)| read > 0);
            self.shown.has(is_started, is_finished(series))
                && (held.is_here || !self.is_only_here)
                && self.kind.is_none_or(|kind| series.kind == Some(kind))
        };
        let shown = all.iter().enumerate().filter(|(_, it)| is_shown(it));
        let mut shown: Vec<usize> = shown.map(|(at, _)| at).collect();
        match self.order {
            Order::Authors | Order::Titles => shown
                .sort_by_cached_key(|&at| (by_title(&all[at].series.title), all[at].series.year)),
            Order::Added => shown.sort_by_key(|&at| Reverse(all[at].series.added)),
            Order::Read => shown.sort_by_key(|&at| Reverse(all[at].series.read)),
        }
        shown
    }

    /// Those who made these series, each with their own: one that several signed is
    /// at each.
    pub fn authors(&self, all: &[Held<'_>]) -> Vec<Author> {
        let mut authors: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for at in self.shown(all) {
            let names = &all[at].series.authors;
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
        authors.sort_by_cached_key(|it| by_family(&it.name));
        authors
    }

    /// The series of the author that is open.
    pub fn of_author(&self, all: &[Held<'_>]) -> Option<Author> {
        let name = self.author.as_ref()?;
        let is_theirs = |series: &Series| match &series.authors[..] {
            [] => name.is_empty(),
            authors => authors.contains(name),
        };
        let mut series = self.shown(all);
        series.retain(|&at| is_theirs(all[at].series));
        (!series.is_empty()).then(|| Author {
            name: name.clone(),
            series,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::slice;

    use bathynomos_reader_core::shelf::Key;

    use super::*;

    fn all_here(all: &[Series]) -> Vec<Held<'_>> {
        let here = |series| Held {
            series,
            is_here: true,
        };
        all.iter().map(here).collect()
    }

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
        let authors = browse.authors(&all_here(&all));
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
            browse.shown(&all_here(&all))
        };
        assert_eq!(shown(Shown::All, None), [0, 1, 2, 3]);
        assert_eq!(shown(Shown::Unread, None), [0]);
        assert_eq!(shown(Shown::Finished, None), [1]);
        assert_eq!(shown(Shown::Started, None), [2, 3]);
        assert_eq!(shown(Shown::Started, Some(Kind::Manga)), [2]);
        assert!(shown(Shown::Finished, Some(Kind::Manga)).is_empty());
    }

    #[test]
    fn what_is_not_on_the_device_is_left_out_if_it_is_wanted() {
        let all = [series("Anchor", &[], (1, 1)), series("Boats", &[], (0, 3))];
        let mut held = all_here(&all);
        held[0].is_here = false;
        let mut browse = Browse::default();
        assert_eq!(browse.shown(&held), [0, 1]);
        browse.is_only_here = true;
        assert_eq!(browse.shown(&held), [1]);
    }

    #[test]
    fn a_series_whose_books_are_not_counted_is_shown_too() {
        let mut one = series("Anchor", &[], (1, 1));
        (one.books, one.unread) = (None, None);
        let shown = |shown| {
            let browse = Browse {
                shown,
                ..Browse::default()
            };
            browse.shown(&all_here(slice::from_ref(&one))).len()
        };
        assert_eq!(shown(Shown::Unread), 1);
        assert_eq!(shown(Shown::Finished) + shown(Shown::Started), 0);
    }
}
