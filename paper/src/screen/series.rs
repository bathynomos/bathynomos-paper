//! A series, and its books.

use bathynomos_ink::canvas::{BLACK, Rect, Shade};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::{Book, Cover, Details};
use bathynomos_reader_core::state::{Copies, SeriesPage};

use super::Scene;
use super::parts::{
    COVER, LINE, alone, arrows, back, cloud, coming, cover_of, done, foot, is_here, label, line,
    place_in, progress, read, tabs, trouble,
};
use crate::action::{Action, Pick};
use crate::library::Look;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;

/// The top of the series, and that of its books, by their covers or in a list.
const SERIES: i32 = 244;
const BOOKS: i32 = 660;
const LIST: i32 = 640;
const LINES: usize = 9;
/// The covers of the books, how many are side by side, and from a row to the next.
const SMALL: (i32, i32) = (192, 276);
const COLUMNS: usize = 5;
const ROWS: usize = 2;
pub const SEEN: usize = COLUMNS * ROWS;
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
    let look = scene.browse.look;
    let seen = match look {
        Look::Covers => SEEN,
        Look::List => LINES,
    };
    // At the book to go on with.
    scene
        .list
        .open_at(details.next().unwrap_or_default() / seen);
    scene.list.cut(details.books.len(), seen);
    let first = scene.list.at * seen;
    let books = details.books.iter().enumerate().skip(first).take(seen);
    for (place, (index, book)) in books.enumerate() {
        let action = Action::Choose(1, index);
        match look {
            Look::Covers => volume(paint, scene, book, place, action),
            Look::List => volume_line(paint, scene, book, place, action),
        }
    }
    let foot = foot(paint);
    range(paint, scene, foot, details.books.len(), seen);
}

/// Which books are seen, between the buttons that lead to the others.
pub fn range(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    top: i32,
    count: usize,
    seen: usize,
) {
    let (words, list) = (scene.words, *scene.list);
    if list.parts < 2 {
        return;
    }
    let first = list.at * seen;
    let last = (first + seen).min(count);
    let range = words.from_to(&words.number(first + 1), &words.number(last));
    let at = words.place(list.at + 1, list.parts);
    arrows(paint, foot(paint), list);
    let screen = paint.canvas.bounds().width;
    let line = paint.look(Size::Caption, FADED).line;
    let place = Rect::new(0, top + (paint.px(BUTTON) - line) / 2, screen, line);
    let text = format!("{range}  ·  {at}");
    paint.line(&text, Size::Caption, FADED, place, Align::Middle);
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
    let next = details.next();
    if let Some((at, next)) = next.and_then(|at| Some((at, details.books.get(at)?))) {
        let resume = if next.progress.is_started() {
            words.resume
        } else {
            words.read
        };
        let pill = Pill {
            icon: Some("book-open"),
            label: Some(resume),
            is_on: true,
            is_off: false,
        };
        let place = (left, bottom - paint.px(BUTTON));
        let place = paint.pill(place, pill, Action::Choose(0, 0));
        bottom = place.y - paint.px(16);
        let is_read = next.progress.finished;
        // A long series that is finished starts again: nothing is to be marked.
        if !is_read || details.books.len() == 1 {
            let mark = if is_read {
                words.mark_unread
            } else {
                words.mark_read
            };
            let place = (place.right() + paint.px(16), place.y);
            paint.pill(place, label(mark, false), Action::Mark(at, !is_read));
        }
    }
    if page.has_copies() {
        let (icon, label, action) = match state.copies() {
            Copies::Missing if details.books.len() > 1 => {
                ("download-simple", words.download, Action::Pick(Pick::Open))
            }
            Copies::Missing => ("download-simple", words.download, Action::Choose(0, 1)),
            Copies::Pending => ("trash", words.cancel_downloads, Action::Choose(0, 1)),
            Copies::Whole => ("trash", words.remove_downloads, Action::Choose(0, 1)),
        };
        let pill = Pill {
            icon: Some(icon),
            label: Some(label),
            ..Pill::default()
        };
        // Across from the button that leads back.
        let right = paint.canvas.bounds().right() - side - paint.pill_width(pill);
        let place = (right, paint.px(status::BUTTONS));
        paint.pill(place, pill, action);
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
    // The one that is read next is told on the left.
    match next.and_then(|at| details.books.get(at)) {
        Some(next) if count > 1 => {
            let name = words.volume(&next.name);
            let room = width - paint.width(&text, Size::Caption) - paint.px(24);
            let place = Rect { width: room, ..row };
            paint.line(&name, Size::Caption, BLACK, place, Align::Left);
            paint.line(&text, Size::Caption, FADED, row, Align::Right);
        }
        _ => paint.line(&text, Size::Caption, FADED, row, Align::Left),
    }
}

/// Where a book is among those of the page, from the top of its cover to under its
/// name, and its cover.
pub fn place_of(paint: &Painter<'_, Action>, place: usize, top: i32) -> (Rect, Rect) {
    let side = paint.px(SIDE);
    let (width, height) = (paint.px(SMALL.0), paint.px(SMALL.1));
    let room = paint.canvas.bounds().width - 2 * side;
    let gap = (room - COLUMNS as i32 * width) / (COLUMNS as i32 - 1);
    let left = side + (place % COLUMNS) as i32 * (width + gap);
    let top = paint.px(top + ROW * (place / COLUMNS) as i32);
    let cover = Rect::new(left, top, width, height);
    let line = paint.look(Size::Caption, BLACK).line;
    let whole = Rect::new(left, top, width, height + paint.px(8) + line);
    (whole, cover)
}

/// A book by its cover, without what is told of it.
pub fn named_cover(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    book: &Book,
    (whole, cover): (Rect, Rect),
    (name, shade): (&str, Shade),
) {
    let seen = cover_of(scene, &book.key, Cover::Book(book.key.id.clone()), cover);
    paint.cover(cover, &seen);
    let line = paint.look(Size::Caption, shade).line;
    let under = Rect::new(whole.x, whole.bottom() - line, whole.width, line);
    paint.line(name, Size::Caption, shade, under, Align::Left);
}

fn volume(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    book: &Book,
    place: usize,
    action: Action,
) {
    let (state, words) = (scene.state, scene.words);
    let (whole, cover) = place_of(paint, place, BOOKS);
    let shade = if book.progress.finished { FADED } else { BLACK };
    let name = coming(state, book, words).unwrap_or_else(|| words.volume(&book.name));
    named_cover(paint, scene, book, (whole, cover), (&name, shade));
    if book.progress.finished {
        done(paint, cover);
    } else if let Some(share) = read(book) {
        progress(paint, cover, share);
    }
    if !is_here(state, book) {
        cloud(paint, cover);
    }
    paint.answer(whole, action);
}

fn volume_line(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    book: &Book,
    place: usize,
    action: Action,
) {
    let (state, words) = (scene.state, scene.words);
    let told = coming(state, book, words).unwrap_or_else(|| {
        if book.progress.finished {
            words.finished.to_owned()
        } else {
            place_in(book, words).unwrap_or_default()
        }
    });
    let top = paint.px(LIST + LINE * place as i32);
    let name = words.volume(&book.name);
    line(paint, top, (&name, &told, is_here(state, book)), action);
}
