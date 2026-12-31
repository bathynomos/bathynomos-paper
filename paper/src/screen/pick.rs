//! The books of a series that the reader picks to have them on the device.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::Details;

use super::Scene;
use super::parts::{back, foot, label, range, tabs};
use super::series::{SEEN, named_cover, place_of};
use crate::action::{Action, Pick};
use crate::choosing::{Choosing, Several, is_missing};
use crate::paint::{EDGE, FADED, Painter, Pill, SIDE, Size};
use crate::status;

/// The tops of what is on the page: its title, what picks several books, and the books.
const TITLE: i32 = 250;
const SEVERAL: i32 = 354;
const BOOKS: i32 = 520;
/// What tells which books are seen is over the button.
const RANGE: i32 = 1238;
/// The mark of what is picked.
const MARK: i32 = 66;

pub fn draw(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    details: &Details,
    choosing: &Choosing,
) {
    let (state, words) = (scene.state, scene.words);
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    back(paint, words);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let (title, body) = (
        paint.look(Size::Title, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let place = Rect::new(side, paint.px(TITLE), width, title);
    paint.line(words.download, Size::Title, BLACK, place, Align::Left);
    let free = Rect::new(side, place.y + (title - body) / 2, width, body);
    let text = words.free(state.free_space());
    paint.line(&text, Size::Body, FADED, free, Align::Right);
    let mut left = side;
    for several in Several::ALL {
        let name = match several {
            Several::Next => words.next_three,
            Several::Unread => words.all_unread,
            Several::All => words.whole_series,
        };
        let books = several.of(state, details);
        let pill = Pill {
            is_off: books.is_empty(),
            ..label(name, !books.is_empty() && books == choosing.books)
        };
        let action = Action::Pick(Pick::Several(several));
        let place = (left, paint.px(SEVERAL));
        left = paint.pill(place, pill, action).right() + paint.px(12);
    }

    // At the book to go on with.
    let next = details.next().unwrap_or_default();
    scene.list.open_at(next / SEEN);
    scene.list.cut(details.books.len(), SEEN);
    let first = scene.list.at * SEEN;
    let books = details.books.iter().enumerate().skip(first).take(SEEN);
    for (place, (index, book)) in books.enumerate() {
        let (whole, cover) = place_of(paint, place, BOOKS);
        let is_missing = is_missing(state, book);
        let shade = if is_missing { BLACK } else { FADED };
        let name = words.volume(&book.name);
        named_cover(paint, scene, book, (whole, cover), (&name, shade));
        if is_missing {
            mark(paint, cover, choosing.books.contains(&book.key));
            paint.answer(whole, Action::Pick(Pick::Book(index)));
        }
    }
    let tops = (paint.px(RANGE), foot(paint));
    range(paint, scene, tops, details.books.len(), SEEN);

    let count = choosing.books.len();
    let are_novels = details.books.iter().all(|book| book.is_novel);
    let text = words.download_all(count, are_novels);
    let (pill, action) = if count == 0 {
        let pill = Pill {
            is_off: true,
            ..label(words.download, false)
        };
        (pill, Action::Nothing)
    } else {
        (label(&text, true), Action::Pick(Pick::Done))
    };
    let pill = Pill {
        icon: Some("download-simple"),
        ..pill
    };
    let left = (paint.canvas.bounds().width - paint.pill_width(pill)) / 2;
    let foot = foot(paint);
    paint.pill((left, foot), pill, action);
}

/// Whether a book is picked, over the corner of its cover.
fn mark(paint: &mut Painter<'_, Action>, cover: Rect, is_picked: bool) {
    let (size, inset) = (paint.px(MARK), paint.px(12));
    let place = Rect::new(cover.right() - size - inset, cover.y + inset, size, size);
    let around = place.inset(-paint.px(4));
    paint.canvas.round(around, around.height / 2, WHITE);
    let (edge, inside) = (paint.px(EDGE).max(1), if is_picked { BLACK } else { WHITE });
    paint.canvas.framed(place, size / 2, edge, inside);
    if is_picked {
        paint.icon("check", paint.px(40), WHITE, place);
    }
}
