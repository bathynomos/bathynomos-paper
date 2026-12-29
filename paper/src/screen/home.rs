//! The home screen: the book that was read last, what came last on the device, and
//! then what the servers have.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_kit::rows::Row as _;
use bathynomos_reader_core::shelf::{Book, CategoryKind, Cover};
use bathynomos_reader_core::state::{DRIVES, Row};

use super::Scene;
use super::parts::{
    COLUMNS, Card, Trouble, card, card_place, cover_of, foot, label, pages, place_in, read, tabs,
    trouble,
};
use crate::action::Action;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;

/// The top of what the page has: two parts, the last book or a row in each.
const PARTS: [i32; 2] = [142, 752];
/// The cover of the last book.
const LAST: (i32, i32) = (396, 576);
/// From the title of a row to its covers.
const HEADING: i32 = 82;

/// Some cards of a row, that fit side by side.
struct Part {
    title: String,
    row: usize,
    columns: Vec<usize>,
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    status::line(paint, scene.now, scene.words);
    tabs(paint, scene);
    let state = scene.state;
    let rows = state.home.rows.all();
    if let [row] = rows
        && let Some(trouble) = told(scene, row)
    {
        return tell(paint, paint.px(480), &trouble, Action::Choose(0, 0));
    }
    let last = match rows.first() {
        Some(Row::Started(books)) => books.first(),
        _ => None,
    };
    let before = usize::from(last.is_some());
    let strips = strips(scene, PARTS.len() - before);
    scene.list.cut(strips.len() + before, PARTS.len());
    let first = scene.list.at * PARTS.len();
    let mut above = None;
    for (at, top) in PARTS.into_iter().enumerate() {
        let top = paint.px(top);
        match (first + at).checked_sub(before) {
            None => {
                if let Some(book) = last {
                    read_last(paint, scene, book, top);
                }
            }
            Some(strip) => {
                let Some(strip) = strips.get(strip) else {
                    break;
                };
                // A row that goes on is told once.
                let title = (above != Some(strip.row)).then_some(&*strip.title);
                draw_strip(paint, scene, strip, title.unwrap_or_default(), top);
                above = Some(strip.row);
            }
        }
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, scene.words);
}

/// The rows, cut to the width of the screen, with `recent` lines at most of what came
/// last on the device.
fn strips(scene: &Scene<'_>, recent: usize) -> Vec<Part> {
    let words = scene.words;
    let mut strips = Vec::new();
    for (at, row) in scene.state.home.rows.all().iter().enumerate() {
        let title = match row {
            Row::Started(_) => words.under_way.to_owned(),
            Row::Copies(_) => words.downloaded.to_owned(),
            Row::Latest(shelf, None, _) if *shelf == DRIVES => words.recently_added.to_owned(),
            Row::Latest(_, None, _) => String::new(),
            Row::Latest(shelf, Some(category), _) => {
                let name = scene.state.category_name(*shelf, category);
                let account = scene.state.account(*shelf);
                let is_new = account.is_some_and(|it| it.kind.tells_what_is_new());
                match category.kind {
                    CategoryKind::Library if is_new => words.recent(&name),
                    CategoryKind::Library | CategoryKind::Genre => name,
                }
            }
            Row::Link | Row::Notice(..) => String::new(),
        };
        let mut push = |columns: &[usize]| {
            strips.push(Part {
                title: title.clone(),
                row: at,
                columns: columns.to_vec(),
            });
        };
        let columns: Vec<usize> = match row {
            // The first is over the rows, and those of the device are in the library.
            Row::Started(books) => (1..books.len())
                .filter(|&at| books[at].key.shelf != DRIVES)
                .collect(),
            _ => (0..row.count()).collect(),
        };
        match row {
            // The library has the others.
            Row::Latest(shelf, ..) if *shelf == DRIVES => {
                columns.chunks(COLUMNS).take(recent).for_each(push);
            }
            // The last card, which opens them all, stands for those that do not fit.
            Row::Latest(.., part) if part.more && columns.len() > COLUMNS => {
                let mut columns = columns[..COLUMNS - 1].to_vec();
                columns.push(row.count() - 1);
                push(&columns);
            }
            _ => columns.chunks(COLUMNS).for_each(push),
        }
    }
    strips
}

fn draw_strip(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    strip: &Part,
    title: &str,
    top: i32,
) {
    let state = scene.state;
    let Some(row) = state.home.rows.all().get(strip.row) else {
        return;
    };
    if let Some(trouble) = told(scene, row) {
        return tell(paint, top, &trouble, Action::Choose(strip.row, 0));
    }
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let line = paint.look(Size::Heading, BLACK).line;
    let place = Rect::new(side, top, width, line);
    paint.line(title, Size::Heading, BLACK, place, Align::Left);
    for (at, &column) in strip.columns.iter().enumerate() {
        let one = match row {
            Row::Copies(series) => series
                .get(column)
                .map(|it| Card::Series(it, it.signature())),
            Row::Latest(.., part) => part
                .series
                .get(column)
                .map(|it| Card::Series(it, it.signature())),
            Row::Started(books) => books.get(column).map(Card::Book),
            Row::Link | Row::Notice(..) => None,
        };
        let place = card_place(paint, at, top + paint.px(HEADING));
        let action = Action::Choose(strip.row, column);
        card(paint, scene, place, &one.unwrap_or(Card::More), 3, action);
    }
}

/// The book that was read last, in large.
fn read_last(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, book: &Book, top: i32) {
    let words = scene.words;
    let side = paint.px(SIDE);
    let action = Action::Choose(0, 0);
    let place = Rect::new(side, top, paint.px(LAST.0), paint.px(LAST.1));
    let seen = cover_of(scene, &book.key, Cover::Book(book.key.id.clone()), place);
    paint.cover(place, &seen);
    paint.answer(place, action);
    let left = place.right() + paint.px(52);
    let width = paint.canvas.bounds().width - side - left;

    let title = paint.look(Size::Title, BLACK).line;
    let line = paint.look(Size::Body, BLACK).line;
    let row = Rect::new(left, top, width, 3 * title);
    let used = paint.text(&book.series_title, Size::Title, BLACK, row);
    let volume = words.volume(&book.name);
    let under = if volume == book.series_title {
        let about = scene.state.home.about(&book.series);
        about.map_or_else(String::new, |about| about.authors.join(", "))
    } else {
        volume
    };
    let row = Rect::new(left, top + used + paint.px(16), width, line);
    paint.line(&under, Size::Body, FADED, row, Align::Left);
    if let Some((share, at)) = read(book).zip(place_in(book, words)) {
        paint.bar((left, top + paint.px(372)), width, share);
        let line = paint.look(Size::Caption, FADED).line;
        let row = Rect::new(left, top + paint.px(402), width, line);
        paint.line(&at, Size::Caption, FADED, row, Align::Left);
    }
    let pill = Pill {
        icon: Some("book-open"),
        label: Some(if book.progress.is_started() {
            words.resume
        } else {
            words.read
        }),
        is_on: true,
        is_off: false,
    };
    paint.pill((left, place.bottom() - paint.px(BUTTON)), pill, action);
}

/// What a row asks the reader to do, if it has no cards.
fn told(scene: &Scene<'_>, row: &Row) -> Option<Trouble> {
    let (state, words) = (scene.state, scene.words);
    match row {
        Row::Link => Some(Trouble {
            title: words.nothing_to_read.to_owned(),
            detail: words.how_to_start,
            answer: words.link_server,
        }),
        Row::Notice(server, notice) => {
            let server = state.server_among(*server);
            Some(trouble(*notice, server.as_deref(), words))
        }
        _ => None,
    }
}

fn tell(paint: &mut Painter<'_, Action>, top: i32, trouble: &Trouble, action: Action) {
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let line = paint.look(Size::Heading, BLACK).line;
    let place = Rect::new(side, top, width, line);
    paint.line(&trouble.title, Size::Heading, BLACK, place, Align::Left);
    let line = paint.look(Size::Body, FADED).line;
    let mut place = Rect::new(side, place.bottom() + paint.px(12), width, 4 * line);
    place.y += paint.text(trouble.detail, Size::Body, FADED, place);
    let button = (side, place.y + paint.px(28));
    paint.pill(button, label(trouble.answer, true), action);
}
