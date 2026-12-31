//! The books of the device and of the servers: those who made them, or their series, and
//! those of one author, by their covers or in a list.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::{Cover, Kind, Series};
use bathynomos_reader_core::state::{Grid, Top};

use super::parts::{
    COLUMNS, COVER, LINE, alone, arrows, back, card_place, cloud, cover_of, done, foot, label,
    line, tabs,
};
use super::{List, Scene};
use crate::action::Action;
use crate::library::{self, Author, Browse, Card, Held, Look, Order, Shown};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::status;
use crate::words::Words;

/// The top of what tells how the library is shown, and that of the title of an author.
const WAYS: i32 = status::BUTTONS + BUTTON + 16;
const TITLE: i32 = 238;
/// The top of the lines of a list, and how many there are.
const LIST: i32 = 334;
const LINES: usize = 13;
/// The top of the covers, and their rows.
const COVERS: i32 = 358;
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

/// The letters that a card leads to.
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ#";
const LETTERS_BESIDE: usize = 9;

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
    ways(paint, scene);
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
    let letter = scene.letter.take();
    if let Some(at) = letter.and_then(|letter| initials.iter().position(|it| *it == letter)) {
        scene.list.at = at / seen(scene.browse.look);
    }
    show(paint, scene, all, &shelves);
    turns(paint, scene, &initials);
    let browse = scene.browse;
    match browse.card {
        Some(Card::Letters) => letters(paint, words, &initials),
        Some(Card::Shown) => {
            let name = |it| (shown_name(it, words), browse.shown == it, Action::Shown(it));
            choose(paint, (Card::Shown, words.show), SHOWN.map(name));
        }
        Some(Card::Order) => {
            let name = |it| (order_name(it, words), browse.order == it, Action::Order(it));
            choose(paint, (Card::Order, words.sort_by), ORDERS.map(name));
        }
        None => {}
    }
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
    for (at, icon, page) in [
        (1, "download-simple", Top::Downloads),
        (2, "magnifying-glass", Top::Search),
    ] {
        if let Some(page) = scene.state.place_of(&page) {
            let left = right - at * paint.px(BUTTON + 12) + paint.px(12);
            paint.pill((left, top), icon_only(icon), Action::Top(page));
        }
    }
}

const fn order_name(order: Order, words: &Words) -> &'static str {
    match order {
        Order::Authors => words.by_author,
        Order::Titles => words.by_title,
        Order::Added => words.by_arrival,
        Order::Read => words.by_reading,
    }
}

const fn shown_name(shown: Shown, words: &Words) -> &'static str {
    match shown {
        Shown::All => words.everything,
        Shown::Started => words.under_way,
        Shown::Unread => words.those_unread,
        Shown::Finished => words.those_finished,
    }
}

/// What is shown of the library, each in black while it leaves something out, then how.
fn ways(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, browse) = (scene.words, scene.browse);
    let (side, top, gap) = (paint.px(SIDE), paint.px(WAYS), paint.px(12));
    let mut left = side;
    if !scene.state.servers().is_empty() {
        let pill = label(words.on_device, browse.is_only_here);
        left = paint.pill((left, top), pill, Action::OnlyHere).right() + gap;
    }
    let is_filtered = browse.shown != Shown::All;
    let name = if is_filtered {
        shown_name(browse.shown, words)
    } else {
        words.filter
    };
    let filter = Pill {
        icon: Some("funnel"),
        ..label(name, is_filtered)
    };
    paint.pill((left, top), filter, Action::Card(Card::Shown));
    let (icon, other) = match browse.look {
        Look::Covers => ("list-bullets", Look::List),
        Look::List => ("squares-four", Look::Covers),
    };
    let right = paint.canvas.bounds().right() - side - paint.px(BUTTON);
    paint.pill((right, top), icon_only(icon), Action::Look(other));
    let sort = Pill {
        icon: Some("arrows-down-up"),
        ..label(order_name(browse.order, words), false)
    };
    let left = right - gap - paint.pill_width(sort);
    paint.pill((left, top), sort, Action::Card(Card::Order));
}

const SHOWN: [Shown; 4] = [Shown::All, Shown::Started, Shown::Unread, Shown::Finished];
const ORDERS: [Order; 4] = [Order::Authors, Order::Titles, Order::Added, Order::Read];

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
    back(paint, words.authors);
    let title = paint.look(Size::Title, BLACK).line;
    let row = Rect::new(side, paint.px(TITLE), width, title);
    paint.line(name(&author, words), Size::Title, BLACK, row, Align::Left);
    show(paint, scene, all, &Shelves::Series(author.series));
    turns(paint, scene, &[]);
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

/// Goes through the pages, or to a letter where there are some.
fn turns(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, initials: &[char]) {
    let words = scene.words;
    let List { at, parts } = *scene.list;
    if parts < 2 {
        return;
    }
    let top = foot(paint);
    arrows(paint, top, *scene.list);
    let seen = seen(scene.browse.look);
    let place = words.place(at + 1, parts);
    let mut here = initials.iter().skip(at * seen).take(seen);
    let range = here.clone().next().zip(here.next_back());
    let screen = paint.canvas.bounds().width;
    if let Some((first, last)) = range {
        let range = words.from_to(&first.to_string(), &last.to_string());
        let text = format!("{range}  ·  {place}");
        let pill = Pill {
            icon: Some("caret-up"),
            ..label(&text, false)
        };
        let left = (screen - paint.pill_width(pill)) / 2;
        paint.pill((left, top), pill, Action::Card(Card::Letters));
    } else {
        let line = paint.look(Size::Caption, FADED).line;
        let row = Rect::new(0, top + (paint.px(BUTTON) - line) / 2, screen, line);
        paint.line(&place, Size::Caption, FADED, row, Align::Middle);
    }
}

/// A sheet over the library: a touch beside it takes it away.
fn sheet(paint: &mut Painter<'_, Action>, card: Card, (top, height): (i32, i32)) -> Rect {
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Card(card));
    let side = paint.px(SIDE);
    let rect = Rect::new(side, top, screen.width - 2 * side, height);
    paint.card(rect);
    paint.answer(rect, Action::Nothing);
    rect
}

fn letters(paint: &mut Painter<'_, Action>, words: &Words, initials: &[char]) {
    let height = paint.px(530);
    let top = foot(paint) - paint.px(20) - height;
    let card = sheet(paint, Card::Letters, (top, height));
    let inside = paint.px(48);
    let heading = paint.look(Size::Heading, BLACK).line;
    let width = card.width - 2 * inside;
    let row = Rect::new(card.x + inside, card.y + paint.px(36), width, heading);
    paint.line(words.go_to_letter, Size::Heading, BLACK, row, Align::Left);
    let step = width / LETTERS_BESIDE as i32;
    let side = paint.px(108).min(step - paint.px(12));
    for (at, letter) in LETTERS.chars().enumerate() {
        let (column, line) = ((at % LETTERS_BESIDE) as i32, (at / LETTERS_BESIDE) as i32);
        let place = Rect::new(
            row.x + column * step + (step - side) / 2,
            card.y + paint.px(122 + 124 * line),
            side,
            side,
        );
        let is_there = initials.contains(&letter);
        if is_there {
            paint.frame(place, false);
            paint.answer(place, Action::Letter(letter));
        }
        let shade = if is_there { BLACK } else { NOT_THERE };
        let line = Rect::new(
            place.x,
            place.y + (place.height - heading) / 2,
            place.width,
            heading,
        );
        paint.line(
            &letter.to_string(),
            Size::Heading,
            shade,
            line,
            Align::Middle,
        );
    }
}

/// A letter that nothing starts with.
const NOT_THERE: u8 = 170;

/// What can be chosen, on a card under the buttons.
fn choose(
    paint: &mut Painter<'_, Action>,
    (card, title): (Card, &str),
    choices: impl IntoIterator<Item = (&'static str, bool, Action)>,
) {
    let place = (paint.px(WAYS + BUTTON + 12), paint.px(252));
    let card = sheet(paint, card, place);
    let line = paint.look(Size::Caption, FADED).line;
    let row = Rect::new(
        card.x + paint.px(44),
        card.y + paint.px(36),
        card.width,
        line,
    );
    paint.line(title, Size::Caption, FADED, row, Align::Left);
    let (mut left, top) = (card.x + paint.px(40), card.y + paint.px(100));
    for (name, is_on, action) in choices {
        left = paint.pill((left, top), label(name, is_on), action).right() + paint.px(12);
    }
}
