//! A series, and its books.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::{Book, Cover, Details};
use bathynomos_reader_core::state::{Copies, SeriesPage};

use super::Scene;
use super::parts::{
    COVER, alone, arrows, back, copied, cover_of, done, foot, place_in, read, tabs, trouble,
};
use crate::action::Action;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;

/// The top of the series, and that of its books.
const SERIES: i32 = 244;
const BOOKS: i32 = 660;
/// The covers of the books, how many are side by side, and from a row to the next.
const SMALL: (i32, i32) = (192, 276);
const COLUMNS: usize = 5;
const ROWS: usize = 2;
const ROW: i32 = 348;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let Some(page) = scene.state.series() else {
        return;
    };
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    let author = scene.browse.author.as_deref();
    let author = author.filter(|it| !it.is_empty() && scene.is_from_library());
    back(paint, author.unwrap_or(words.back));
    let Some(details) = &page.details else {
        let server = scene.state.server_among(page.series.key.shelf);
        let text = page.trouble.map_or(words.loading.to_owned(), |it| {
            trouble(it, server.as_deref(), words).title
        });
        return alone(paint, &text);
    };
    about(paint, scene, page, details, author);
    if let [_] = &details.books[..] {
        let side = paint.px(SIDE);
        let top = paint.px(BOOKS);
        let width = paint.canvas.bounds().width - 2 * side;
        let place = Rect::new(side, top, width, foot(paint) - top);
        paint.text(&details.summary, Size::Body, BLACK, place);
        return;
    }
    let seen = COLUMNS * ROWS;
    // At the book to go on with.
    scene
        .list
        .open_at(details.next().unwrap_or_default() / seen);
    scene.list.cut(details.books.len(), seen);
    let first = scene.list.at * seen;
    let books = details.books.iter().enumerate().skip(first).take(seen);
    for (place, (index, book)) in books.enumerate() {
        volume(paint, scene, (index, book), place);
    }
    if scene.list.parts > 1 {
        let last = (first + seen).min(details.books.len());
        let range = words.from_to(&words.number(first + 1), &words.number(last));
        let at = words.place(scene.list.at + 1, scene.list.parts);
        let top = foot(paint);
        arrows(paint, top, *scene.list);
        let screen = paint.canvas.bounds().width;
        let line = paint.look(Size::Caption, FADED).line;
        let place = Rect::new(0, top + (paint.px(BUTTON) - line) / 2, screen, line);
        let text = format!("{range}  ·  {at}");
        paint.line(&text, Size::Caption, FADED, place, Align::Middle);
    }
}

/// The one that is seen, who made it and how much of it is read, with what goes on
/// with it.
fn about(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    page: &SeriesPage,
    details: &Details,
    author: Option<&str>,
) {
    let (state, words) = (scene.state, scene.words);
    let (side, top) = (paint.px(SIDE), paint.px(SERIES));
    let place = Rect::new(side, top, paint.px(COVER.0), paint.px(COVER.1));
    let cover = Cover::Series(page.series.key.id.clone());
    let seen = cover_of(scene, &page.series.key, cover, place);
    paint.cover(place, &seen);
    let left = place.right() + paint.px(48);
    let width = paint.canvas.bounds().width - side - left;
    let line = |paint: &Painter<'_, Action>, size| paint.look(size, BLACK).line;

    let mut bottom = place.bottom();
    let mut button = |paint: &mut Painter<'_, Action>, pill: Pill<'_>, column| {
        bottom -= paint.px(BUTTON);
        let place = paint.pill((left, bottom), pill, Action::Choose(0, column));
        bottom -= paint.px(16);
        place
    };
    let next = details.next();
    if let Some((at, next)) = next.and_then(|at| Some((at, details.books.get(at)?))) {
        let name = words.volume(&next.name);
        let resume = if next.progress.is_started() {
            words.resume
        } else {
            words.read
        };
        // The only book of a series is called as it is.
        let text = if details.books.len() == 1 {
            resume.to_owned()
        } else {
            words.read_book(&name, &next.progress)
        };
        let pill = |label| Pill {
            icon: Some("book-open"),
            label: Some(label),
            is_on: true,
        };
        let room = width - paint.px(BUTTON + 16);
        let fits = paint.pill_width(pill(&text)) <= room;
        let pill = pill(if fits { &text } else { resume });
        let place = button(paint, pill, 0);
        let more = Pill {
            icon: Some("dots-three"),
            ..Pill::default()
        };
        let place = (place.right() + paint.px(16), place.y);
        paint.pill(place, more, Action::Options(at));
    }
    if page.has_copies() {
        let pill = Pill {
            icon: Some("download-simple"),
            label: Some(match state.copies() {
                Copies::Missing => words.download_series,
                Copies::Pending => words.cancel_downloads,
                Copies::Whole => words.remove_downloads,
            }),
            is_on: false,
        };
        button(paint, pill, 1);
    }

    // The title has two lines where what is under it leaves the room.
    let (title, body, caption) = (
        line(paint, Size::Title),
        line(paint, Size::Body),
        line(paint, Size::Caption),
    );
    let under = body + paint.px(26 + 18) + caption;
    let lines = ((bottom - top - under) / title).clamp(1, 2);
    let row = Rect::new(left, top - paint.px(6), width, lines * title);
    let mut top = row.y + paint.text(&page.series.title, Size::Title, BLACK, row);
    let others = details.authors.iter().map(String::as_str);
    let others: Vec<&str> = others.filter(|it| Some(*it) != author).collect();
    let mut told = Vec::new();
    if !others.is_empty() {
        let others = others.join(", ");
        told.push(if author.is_some() {
            words.with(&others)
        } else {
            others
        });
    }
    told.extend(page.series.year.map(|year| year.to_string()));
    told.extend(page.series.edition.clone());
    let row = Rect::new(left, top + paint.px(4), width, body);
    paint.line(&told.join(" · "), Size::Body, FADED, row, Align::Left);
    top = row.bottom() + paint.px(22);

    let finished = details.books.iter().filter(|book| book.progress.finished);
    let (finished, count) = (finished.count(), details.books.len());
    let (share, text) = match &details.books[..] {
        [book] if book.progress.finished => (1.0, words.finished.to_owned()),
        [book] => match read(book).zip(place_in(book, words)) {
            Some(known) => known,
            None => return,
        },
        books => {
            let under_way = books.iter().filter(|it| !it.progress.finished);
            let under_way: f64 = under_way.filter_map(read).sum();
            let share = (finished as f64 + under_way) / count.max(1) as f64;
            (share, words.read_among(finished, count))
        }
    };
    paint.bar((left, top), width, share);
    let row = Rect::new(left, top + paint.px(10 + 12), width, caption);
    paint.line(&text, Size::Caption, FADED, row, Align::Left);
}

fn volume(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (index, book): (usize, &Book),
    place: usize,
) {
    let words = scene.words;
    let side = paint.px(SIDE);
    let (width, height) = (paint.px(SMALL.0), paint.px(SMALL.1));
    let room = paint.canvas.bounds().width - 2 * side;
    let gap = (room - COLUMNS as i32 * width) / (COLUMNS as i32 - 1);
    let left = side + (place % COLUMNS) as i32 * (width + gap);
    let top = paint.px(BOOKS + ROW * (place / COLUMNS) as i32);
    let cover = Rect::new(left, top, width, height);
    let seen = cover_of(scene, &book.key, Cover::Book(book.key.id.clone()), cover);
    paint.cover(cover, &seen);
    if book.progress.finished {
        done(paint, cover);
    } else if let Some(share) = read(book) {
        let inside = paint.px(14);
        let under = Rect::new(
            left + inside,
            cover.bottom() - paint.px(44),
            width - 2 * inside,
            paint.px(28),
        );
        paint.canvas.round(under, under.height / 2, WHITE);
        let bar = (under.x + paint.px(8), under.y + paint.px(9));
        paint.bar(bar, under.width - 2 * paint.px(8), share);
    }
    let shade = if book.progress.finished { FADED } else { BLACK };
    let line = paint.look(Size::Caption, shade).line;
    let under = Rect::new(left, cover.bottom() + paint.px(8), width, line);
    let name = copied(scene.state, book, words).unwrap_or_else(|| words.volume(&book.name));
    paint.line(&name, Size::Caption, shade, under, Align::Left);
    let whole = Rect::new(left, top, width, under.bottom() - top);
    paint.answer(whole, Action::Choose(1, index));
}
