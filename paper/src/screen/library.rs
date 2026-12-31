//! The books of the device and of the servers: those who made them, or their series, and
//! those of one author, by their covers or in a list.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::{Cover, Kind, Series};
use bathynomos_reader_core::state::{Grid, Top};

use super::Scene;
use super::parts::{
    COLUMNS, COVER, LINE, alone, back, card_place, cloud, cover_of, done, foot, label, line, tabs,
};
use super::ways::{self, COVERS, LIST};
use crate::action::Action;
use crate::library::{self, Author, Browse, Held, Look, Order, Shown};
use crate::paint::{BUTTON, FADED, Painter, SIDE, Size, icon_only};
use crate::status;
use crate::words::Words;

/// The top of the title of an author.
const TITLE: i32 = 238;
/// How many lines a list has.
const LINES: usize = 13;
/// The rows of covers.
const ROWS: usize = 2;
/// Under a cover: its title, or a name, and how much is read.
const TITLES: i32 = 12 + 2 * 44;
/// What tells that a card is that of several books goes over it.
const PILE: i32 = 20;
/// The covers in the frame of an author, from its corner, and from one to the next.
const SMALL: (i32, i32) = (110, 158);
const INSIDE: (i32, i32) = (14, 19);
const STEP: (i32, i32) = (120, 176);
const IN_FRAME: usize = 4;

/// How many of these fit on the screen.
const fn seen(look: Look) -> usize {
    match look {
        Look::Covers => ROWS * COLUMNS,
        Look::List => LINES,
    }
}

/// What the library shows.
enum Shelves {
    Authors(Vec<Author>),
    Series(Vec<usize>),
}

impl Shelves {
    fn of(browse: &Browse, all: &[Held<'_>]) -> Self {
        if browse.order == Order::Authors {
            Self::Authors(browse.authors(all))
        } else {
            Self::Series(browse.shown(all))
        }
    }

    const fn len(&self) -> usize {
        match self {
            Self::Authors(authors) => authors.len(),
            Self::Series(series) => series.len(),
        }
    }

    /// Their letters, one after the other, where they are in this order.
    fn initials(&self, browse: &Browse, all: &[Held<'_>]) -> Vec<char> {
        match self {
            Self::Authors(authors) => {
                let names = authors.iter().map(|it| &it.name);
                names.map(|it| library::initial_of_author(it)).collect()
            }
            Self::Series(series) if browse.order == Order::Titles => {
                let titles = series.iter().map(|&at| &all[at].series.title);
                titles.map(|it| library::initial_of_title(it)).collect()
            }
            Self::Series(_) => Vec::new(),
        }
    }
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, grid: &Grid) {
    let words = scene.words;
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    let all = &scene.browse.held(scene.state, &grid.series)[..];
    if let Some(author) = scene.browse.of_author(all) {
        return of_author(paint, scene, all, author);
    }
    choices(paint, scene);
    let has_servers = !scene.state.servers().is_empty();
    ways::draw(paint, (scene.browse, ways::Of::Library), has_servers, words);
    let shelves = Shelves::of(scene.browse, all);
    if shelves.len() == 0 {
        alone(
            paint,
            if grid.waiting {
                words.loading
            } else if scene.browse.shown != Shown::All {
                words.nothing_matches
            } else {
                words.nothing_here
            },
        );
    }
    let initials = shelves.initials(scene.browse, all);
    let seen = seen(scene.browse.look);
    ways::go_to_letter(scene, &initials, seen);
    show(paint, scene, all, &shelves);
    ways::turns(paint, scene, &initials, seen);
    ways::card(paint, (scene.browse, ways::Of::Library), &initials, words);
}

/// The kinds of books, and what leads to the others.
fn choices(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let top = paint.px(status::BUTTONS);
    let mut left = paint.px(SIDE);
    for (name, kind) in [
        (words.everything, None),
        (words.novels, Some(Kind::Novel)),
        (words.comics, Some(Kind::Comic)),
        (words.mangas, Some(Kind::Manga)),
    ] {
        let pill = label(name, scene.browse.kind == kind);
        let rect = paint.pill((left, top), pill, Action::Kind(kind));
        left = rect.right() + paint.px(12);
    }
    // Each stays where it is, whether the others are there or not.
    let right = paint.canvas.bounds().right() - paint.px(SIDE);
    let has_copies = scene.state.place_of(&Top::Downloads).is_some();
    let has_copies = has_copies || scene.audio.servers.has_downloads();
    let search = scene.state.place_of(&Top::Search);
    for (at, icon, action) in [
        (
            1,
            "download-simple",
            has_copies.then_some(Action::Downloads),
        ),
        (2, "magnifying-glass", search.map(Action::Top)),
    ] {
        if let Some(action) = action {
            let left = right - at * paint.px(BUTTON + 12) + paint.px(12);
            paint.pill((left, top), icon_only(icon), action);
        }
    }
}

/// How much there is of some series: those of several books, then all the books, as far
/// as they are counted.
fn told(words: &Words, all: &[Held<'_>], author: &Author) -> String {
    let series = || author.series.iter().map(|&at| all[at].series);
    let Some(count) = series().map(|it| it.books).sum::<Option<usize>>() else {
        return words.series(author.series.len());
    };
    let several = series().filter(|it| it.books > Some(1)).count();
    let is_text = series().all(|it| it.kind == Some(Kind::Novel));
    let count = if is_text {
        words.books(count)
    } else {
        words.volumes(count)
    };
    if several == 0 {
        count
    } else {
        format!("{}, {count}", words.series(several))
    }
}

/// How much of a series is read.
fn how_far(words: &Words, series: &Series) -> String {
    match (library::read(series), series.read) {
        (Some((read, books)), _) if read == books && books > 1 => words.all_read.to_owned(),
        (Some((read, books)), _) if read == books => words.finished.to_owned(),
        (Some((0, _)), None) => words.unread.to_owned(),
        (Some((_, 1)), _) | (None, Some(_)) => words.under_way.to_owned(),
        (Some((read, books)), _) => words.read_among(read, books),
        (None, None) => String::new(),
    }
}

fn name<'a>(author: &'a Author, words: &Words) -> &'a str {
    if author.name.is_empty() {
        words.unknown_author
    } else {
        &author.name
    }
}

fn show(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    all: &[Held<'_>],
    shelves: &Shelves,
) {
    let look = scene.browse.look;
    let count = seen(look);
    scene.list.cut(shelves.len(), count);
    let first = scene.list.at * count;
    for (place, at) in (first..shelves.len()).take(count).enumerate() {
        match (look, shelves) {
            (Look::List, Shelves::Authors(authors)) => {
                let author = &authors[at];
                let detail = told(scene.words, all, author);
                let name = name(author, scene.words);
                let told = (name, &*detail, is_here(all, author));
                line(paint, line_top(paint, place), told, opening(author, at));
            }
            (Look::List, Shelves::Series(series)) => {
                let (at, held) = (series[at], all[series[at]]);
                let detail = how_far(scene.words, held.series);
                let told = (&*held.series.title, &*detail, held.is_here);
                line(paint, line_top(paint, place), told, Action::Choose(0, at));
            }
            (Look::Covers, Shelves::Authors(authors)) => {
                of_covers(paint, scene, all, (&authors[at], at), place);
            }
            (Look::Covers, Shelves::Series(series)) => {
                series_card(paint, scene, (all[series[at]], series[at]), place);
            }
        }
    }
}

fn line_top(paint: &Painter<'_, Action>, place: usize) -> i32 {
    paint.px(LIST + LINE * place as i32)
}

fn is_here(all: &[Held<'_>], author: &Author) -> bool {
    author.series.iter().any(|&at| all[at].is_here)
}

/// Who made only one thing leads to it.
const fn opening(author: &Author, at: usize) -> Action {
    match author.series.as_slice() {
        [only] => Action::Choose(0, *only),
        _ => Action::Author(at),
    }
}

fn of_author(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    all: &[Held<'_>],
    author: Author,
) {
    let words = scene.words;
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    back(paint, words);
    let title = paint.look(Size::Title, BLACK).line;
    let row = Rect::new(side, paint.px(TITLE), width, title);
    paint.line(name(&author, words), Size::Title, BLACK, row, Align::Left);
    show(paint, scene, all, &Shelves::Series(author.series));
    ways::turns(paint, scene, &[], 1);
}

/// Where a card is among those of the page, and its cover at the top of it.
fn card(paint: &Painter<'_, Action>, place: usize) -> (Rect, Rect) {
    let top = paint.px(COVERS);
    let step = (foot(paint) - top) / ROWS as i32;
    // As large as the rows leave them.
    let height = (step - paint.px(TITLES + PILE + 4)).min(paint.px(COVER.1));
    let width = height * COVER.0 / COVER.1;
    let top = top + step * (place / COLUMNS) as i32;
    let whole = card_place(paint, place % COLUMNS, top);
    let cover = Rect::new(whole.x, whole.y, width, height);
    let whole = Rect::new(whole.x, whole.y, whole.width, height + paint.px(TITLES));
    (whole, cover)
}

fn series_cover(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    series: &Series,
    place: Rect,
) {
    if series.books.is_some_and(|books| books > 1) {
        pile(paint, place);
    }
    let cover = Cover::Series(series.key.id.clone());
    let seen = cover_of(scene, &series.key, cover, place);
    paint.cover(place, &seen);
}

fn series_card(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (held, at): (Held<'_>, usize),
    place: usize,
) {
    let series = held.series;
    let (whole, cover) = card(paint, place);
    series_cover(paint, scene, series, cover);
    if !held.is_here {
        cloud(paint, cover);
    }
    if library::read(series).is_some_and(|(read, books)| read == books) {
        done(paint, cover);
    }
    let line = paint.look(Size::Caption, BLACK).line;
    let title = Rect::new(cover.x, cover.bottom() + paint.px(12), whole.width, line);
    paint.line(&series.title, Size::Caption, BLACK, title, Align::Left);
    let under = Rect::new(title.x, title.bottom(), title.width, line);
    let told = how_far(scene.words, series);
    paint.line(&told, Size::Caption, FADED, under, Align::Left);
    paint.answer(whole, Action::Choose(0, at));
}

/// An author by the covers of their series: the only one, or a few in a frame.
fn of_covers(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    all: &[Held<'_>],
    (author, at): (&Author, usize),
    place: usize,
) {
    let (whole, cover) = card(paint, place);
    if let [only] = author.series[..] {
        series_cover(paint, scene, all[only].series, cover);
    } else {
        let edge = paint.px(2).max(1);
        paint.canvas.framed(cover, paint.px(14), edge, WHITE);
        // The frame may be smaller than it was drawn.
        let share = |measure: i32| measure * cover.height / COVER.1;
        for (at, &series) in author.series.iter().take(IN_FRAME).enumerate() {
            let (column, row) = ((at % 2) as i32, (at / 2) as i32);
            let place = Rect::new(
                cover.x + share(INSIDE.0 + STEP.0 * column),
                cover.y + share(INSIDE.1 + STEP.1 * row),
                share(SMALL.0),
                share(SMALL.1),
            );
            let key = &all[series].series.key;
            let seen = cover_of(scene, key, Cover::Series(key.id.clone()), place);
            paint.cover(place, &seen);
        }
    }
    if !is_here(all, author) {
        cloud(paint, cover);
    }
    let line = paint.look(Size::Caption, BLACK).line;
    let under = Rect::new(
        cover.x,
        cover.bottom() + paint.px(12),
        cover.width,
        2 * line,
    );
    paint.text(name(author, scene.words), Size::Caption, BLACK, under);
    paint.answer(whole, opening(author, at));
}

/// Two more books under a cover.
fn pile(paint: &mut Painter<'_, Action>, cover: Rect) {
    for depth in [2, 1] {
        let (inside, over) = (paint.px(12 * depth), paint.px(PILE / 2 * depth));
        let width = cover.width - 2 * inside;
        let book = Rect::new(cover.x + inside, cover.y - over, width, paint.px(60));
        let edge = paint.px(2).max(1);
        paint.canvas.framed(book, paint.px(14), edge, WHITE);
    }
}
