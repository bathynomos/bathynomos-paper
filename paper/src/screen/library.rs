//! The books of the device: those who made them, or their covers, and the series of one
//! author.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::{Cover, Kind, Series};
use bathynomos_reader_core::state::{Grid, Top};

use super::parts::{
    COLUMNS, COVER, alone, arrows, back, card_place, cover_of, done, foot, label, tabs,
};
use super::{List, Scene};
use crate::action::Action;
use crate::library::{self, Author, Browse, Card, Order, Shown};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::status;
use crate::words::Words;

/// The top of what is counted, beside the button that sorts it, and that of the authors
/// under it.
const COUNT: i32 = status::BUTTONS + BUTTON + 14;
const AUTHORS: i32 = COUNT + BUTTON + 8;
/// The height of the line of an author, and how many there are.
const LINE: i32 = 112;
const LINES: usize = 9;
/// The small covers of their series, from one to the next.
const SMALL: (i32, i32) = (72, 100);
const STEP: i32 = 84;
const MOST_SMALL: usize = 5;
/// The top of the covers, under what is counted or under an author, and their rows.
const COVERS: i32 = 360;
const OF_AUTHOR: i32 = 416;
const ROWS: usize = 2;
/// Under a cover: its title, and how much is read.
const TITLES: i32 = 12 + 2 * 44;
/// What tells that a card is that of several books goes over it.
const PILE: i32 = 20;

/// The letters that a card leads to.
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ#";
const LETTERS_BESIDE: usize = 9;

/// How many of these fit on the screen.
fn seen(scene: &Scene<'_>) -> usize {
    if scene.browse.author.is_none() && scene.browse.order == Order::Authors {
        LINES
    } else {
        ROWS * COLUMNS
    }
}

/// What the library shows.
enum Shelves {
    Authors(Vec<Author>),
    Series(Vec<usize>),
}

impl Shelves {
    fn of(browse: &Browse, all: &[Series]) -> Self {
        if browse.order == Order::Authors {
            Self::Authors(browse.authors(all))
        } else {
            Self::Series(browse.shown(all))
        }
    }

    /// Their letters, one after the other, where they are in this order.
    fn initials(&self, browse: &Browse, all: &[Series]) -> Vec<char> {
        match self {
            Self::Authors(authors) => {
                let names = authors.iter().map(|it| &it.name);
                names.map(|it| library::initial_of_author(it)).collect()
            }
            Self::Series(series) if browse.order == Order::Titles => {
                let titles = series.iter().map(|&at| &all[at].title);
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
    let all = &grid.series;
    if let Some(author) = scene.browse.of_author(all) {
        return of_author(paint, scene, all, &author);
    }
    choices(paint, scene);
    if all.is_empty() {
        let text = if grid.waiting {
            words.loading
        } else {
            words.nothing_here
        };
        return alone(paint, text);
    }
    let shelves = Shelves::of(scene.browse, all);
    let initials = shelves.initials(scene.browse, all);
    let letter = scene.letter.take();
    if let Some(at) = letter.and_then(|letter| initials.iter().position(|it| *it == letter)) {
        scene.list.at = at / seen(scene);
    }
    let count = match &shelves {
        Shelves::Authors(authors) => {
            list(paint, scene, all, authors);
            words.count_authors(authors.len())
        }
        Shelves::Series(shown) => {
            covers(paint, scene, all, (shown, COVERS));
            words.titles(shown.len())
        }
    };
    let width = paint.canvas.bounds().width - 2 * paint.px(SIDE);
    let place = Rect::new(paint.px(SIDE), paint.px(COUNT), width, paint.px(BUTTON));
    paint.middle_line(&count, Size::Caption, FADED, place);
    let sort = Pill {
        icon: Some("arrows-down-up"),
        label: Some(order_name(scene.browse.order, words)),
        ..Pill::default()
    };
    let left = place.right() - paint.pill_width(sort);
    paint.pill((left, place.y), sort, Action::Card(Card::Order));
    turns(paint, scene, &initials);
    match scene.browse.card {
        Some(Card::Letters) => letters(paint, words, &initials),
        Some(Card::Order) => order(paint, scene),
        None => {}
    }
}

/// The kinds of books, and how they are sorted.
fn choices(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let top = paint.px(status::BUTTONS);
    let mut left = paint.px(SIDE);
    for (name, kind) in [
        (words.everything, None),
        (words.mangas, Some(Kind::Manga)),
        (words.comics, Some(Kind::Comic)),
        (words.novels, Some(Kind::Novel)),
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

/// How much there is of some series: those of several books, then all the books.
fn told(words: &Words, all: &[Series], author: &Author) -> String {
    let series = || author.series.iter().map(|&at| &all[at]);
    let books = |it: &Series| it.books.unwrap_or(1);
    let several = series().filter(|it| books(it) > 1).count();
    let count = series().map(books).sum();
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

fn name<'a>(author: &'a Author, words: &Words) -> &'a str {
    if author.name.is_empty() {
        words.unknown_author
    } else {
        &author.name
    }
}

fn list(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, all: &[Series], of: &[Author]) {
    let words = scene.words;
    scene.list.cut(of.len(), LINES);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let (body, caption) = (
        paint.look(Size::Body, BLACK).line,
        paint.look(Size::Caption, FADED).line,
    );
    let mut top = paint.px(AUTHORS);
    let authors = of.iter().enumerate().skip(scene.list.at * LINES);
    for (at, author) in authors.take(LINES) {
        let mut right = side + width;
        // From the right, in their order.
        let few = author.series.len().min(MOST_SMALL);
        for &series in author.series[..few].iter().rev() {
            let series = &all[series];
            let left = right - paint.px(SMALL.0);
            let size = (paint.px(SMALL.0), paint.px(SMALL.1));
            let place = Rect::new(left, top + paint.px(6), size.0, size.1);
            let cover = Cover::Series(series.key.id.clone());
            let seen = cover_of(scene, &series.key, cover, place);
            paint.cover(place, &seen);
            right = left - paint.px(STEP - SMALL.0);
        }
        let row = Rect::new(side, top + paint.px(6), right - paint.px(20) - side, body);
        paint.line(name(author, words), Size::Body, BLACK, row, Align::Left);
        let under = Rect::new(side, row.bottom(), row.width, caption);
        let told = told(words, all, author);
        paint.line(&told, Size::Caption, FADED, under, Align::Left);
        let whole = Rect::new(0, top, paint.canvas.bounds().width, paint.px(LINE));
        // Who made only one thing leads to it.
        let action = match author.series[..] {
            [only] => Action::Choose(0, only),
            _ => Action::Author(at),
        };
        paint.answer(whole, action);
        top = whole.bottom();
        paint.rule(Rect::new(side, top, width, 0));
    }
}

fn of_author(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    all: &[Series],
    author: &Author,
) {
    let words = scene.words;
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let under = back(paint, words.authors);
    let title = paint.look(Size::Title, BLACK).line;
    let row = Rect::new(side, under + paint.px(16), width, title);
    paint.line(name(author, words), Size::Title, BLACK, row, Align::Left);
    let line = paint.look(Size::Body, FADED).line;
    let row = Rect::new(side, row.bottom() + paint.px(4), width, line);
    let told = told(words, all, author);
    paint.line(&told, Size::Body, FADED, row, Align::Left);
    covers(paint, scene, all, (&author.series, OF_AUTHOR));
    turns(paint, scene, &[]);
}

/// Some series by their covers, from this height down.
fn covers(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    all: &[Series],
    (shown, top): (&[usize], i32),
) {
    let words = scene.words;
    let count = ROWS * COLUMNS;
    scene.list.cut(shown.len(), count);
    let top = paint.px(top);
    let step = (foot(paint) - top) / ROWS as i32;
    // As large as the rows leave them.
    let height = (step - paint.px(TITLES + PILE + 8)).min(paint.px(COVER.1));
    let width = height * COVER.0 / COVER.1;
    let shown = shown.iter().skip(scene.list.at * count).take(count);
    for (place, &at) in shown.enumerate() {
        let series = &all[at];
        let whole = card_place(
            paint,
            place % COLUMNS,
            top + step * (place / COLUMNS) as i32,
        );
        let cover = Rect::new(whole.x, whole.y, width, height);
        let (finished, books) = library::read(series);
        if books > 1 {
            pile(paint, cover);
        }
        let seen = cover_of(
            scene,
            &series.key,
            Cover::Series(series.key.id.clone()),
            cover,
        );
        paint.cover(cover, &seen);
        if books > 1 {
            badge(paint, cover, &words.number(books));
        }
        if finished == books {
            done(paint, cover);
        }
        let told = match (finished, series.read) {
            _ if finished == books && books > 1 => words.all_read.to_owned(),
            _ if finished == books => words.finished.to_owned(),
            (0, None) => words.unread.to_owned(),
            _ if books == 1 => words.under_way.to_owned(),
            _ => words.read_among(finished, books),
        };
        let line = paint.look(Size::Caption, BLACK).line;
        let title = Rect::new(cover.x, cover.bottom() + paint.px(12), whole.width, line);
        paint.line(&series.title, Size::Caption, BLACK, title, Align::Left);
        let under = Rect::new(title.x, title.bottom(), title.width, line);
        paint.line(&told, Size::Caption, FADED, under, Align::Left);
        let whole = Rect::new(whole.x, cover.y, whole.width, under.bottom() - cover.y);
        paint.answer(whole, Action::Choose(0, at));
    }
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

/// How many books there are, over the corner of a cover.
fn badge(paint: &mut Painter<'_, Action>, cover: Rect, count: &str) {
    let (height, inside) = (paint.px(54), paint.px(18));
    let width = (paint.width(count, Size::Caption) + 2 * inside).max(height);
    let inset = paint.px(12);
    let place = Rect::new(
        cover.right() - width - inset,
        cover.y + inset,
        width,
        height,
    );
    let around = place.inset(-paint.px(3));
    paint.canvas.round(around, around.height / 2, WHITE);
    paint.canvas.round(place, height / 2, BLACK);
    let line = paint.look(Size::Caption, WHITE).line;
    let row = Rect::new(place.x, place.y + (height - line) / 2, width, line);
    paint.line(count, Size::Caption, WHITE, row, Align::Middle);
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
    let seen = seen(scene);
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

/// Which series are shown, and in which order.
fn order(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, browse) = (scene.words, scene.browse);
    let shown = [
        (words.everything, Shown::All),
        (words.under_way, Shown::Started),
        (words.unread, Shown::Unread),
        (words.finished, Shown::Finished),
    ]
    .map(|(name, it)| (name, browse.shown == it, Action::Shown(it)));
    let orders = [Order::Authors, Order::Titles, Order::Added, Order::Read].map(|it| {
        let name = order_name(it, words);
        (name, browse.order == it, Action::Order(it))
    });
    let place = (paint.px(COUNT + BUTTON + 12), paint.px(480));
    let card = sheet(paint, Card::Order, place);
    let mut top = card.y + paint.px(40);
    for (title, choices) in [(words.show, shown), (words.sort_by, orders)] {
        let line = paint.look(Size::Caption, FADED).line;
        let row = Rect::new(card.x + paint.px(44), top, card.width, line);
        paint.line(title, Size::Caption, FADED, row, Align::Left);
        let mut left = card.x + paint.px(40);
        for (name, is_on, action) in choices {
            let pill = label(name, is_on);
            left = paint.pill((left, top + paint.px(60)), pill, action).right() + paint.px(12);
        }
        top += paint.px(210);
    }
}
