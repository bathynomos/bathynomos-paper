//! What the ink keeps while the device sleeps: the cover of the book that is read, or
//! that was read last.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_reader_core::gallery::Subject;
use bathynomos_reader_core::shelf::{Book, Cover};
use bathynomos_reader_core::state::{Row, State};

use super::resume;
use crate::action::Action;
use crate::paint::{Painter, Size};
use crate::picture::Grey;
use crate::pictures::{Fit, Pictures, Seen, Wanted};
use crate::words::Words;

/// The words at the bottom: their height, and how far they are from the edge.
const PILL: i32 = 76;
const FOOT: i32 = 32;
const ICON: i32 = 40;

/// False while the picture is awaited.
pub fn draw(
    paint: &mut Painter<'_, Action>,
    state: &State,
    pictures: &mut Pictures,
    words: &Words,
) -> bool {
    let screen = paint.canvas.bounds();
    let seen = book(state).map(|book| cover(book, screen, pictures));
    let (is_whole, seen) = seen.unwrap_or((true, Seen::Missing));
    if let Seen::There(picture) = &seen {
        show(paint, screen, picture);
    }
    let (side, gap) = (paint.px(28), paint.px(14));
    let icon = paint.px(ICON);
    let width = 2 * side + icon + gap + paint.width(words.asleep, Size::Caption);
    let height = paint.px(PILL);
    let top = screen.height - paint.px(FOOT) - height;
    let pill = Rect::new((screen.width - width) / 2, top, width, height);
    paint.frame(pill, false);
    let place = Rect::new(pill.x + side, top, icon, height);
    paint.icon("moon", icon, BLACK, place);
    let left = place.right() + gap;
    let place = Rect::new(left, top, pill.right() - left, height);
    paint.middle_line(words.asleep, Size::Caption, BLACK, place);
    is_whole
}

fn book(state: &State) -> Option<&Book> {
    resume::book(state).or_else(|| match state.home.rows.all().first() {
        Some(Row::Started(books)) => books.first(),
        _ => None,
    })
}

/// A cover in the middle of this place, all of it.
pub fn show(paint: &mut Painter<'_, Action>, place: Rect, cover: &Grey) {
    let (width, height) = (cover.width as i32, cover.height as i32);
    let left = place.x + (place.width - width) / 2;
    let top = place.y + (place.height - height) / 2;
    let whole = Rect::new(left, top, width, height);
    paint.canvas.picture(whole, &cover.pixels);
}

/// The covers are kept small: a comic has its own as its first page. As large as this
/// place allows. False while a better one is awaited.
pub fn cover(book: &Book, place: Rect, pictures: &mut Pictures) -> (bool, Seen) {
    let fit = Fit::Within(place.width as u32, place.height as u32);
    let mut get = |subject| pictures.get(Wanted { subject, fit });
    let first = if book.is_novel {
        Seen::Missing
    } else {
        get(Subject::Page(book.key.clone(), 0))
    };
    if matches!(first, Seen::There(_)) {
        return (true, first);
    }
    let cover = Cover::Book(book.key.id.clone());
    let cover = get(Subject::Cover(book.key.shelf, cover));
    let is_awaited = [&first, &cover]
        .iter()
        .any(|it| matches!(it, Seen::Awaited));
    (!is_awaited, cover)
}
