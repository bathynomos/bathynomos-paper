//! What the ink keeps while the device sleeps: the cover of the book that is read, or
//! that was read last.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_reader_core::gallery::Subject;
use bathynomos_reader_core::shelf::{Book, Cover};
use bathynomos_reader_core::state::{Row, State};

use crate::action::Action;
use crate::paint::{Painter, Size};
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
    let fit = Fit::Filling(screen.width as u32, screen.height as u32);
    let (is_whole, seen) =
        book(state).map_or((true, Seen::Missing), |book| cover(book, fit, pictures));
    if let Seen::There(picture) = &seen {
        paint.canvas.picture(screen, &picture.pixels);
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
    let novel = state.novel().map(|novel| &novel.book);
    let read = novel.or(state.reading().map(|reading| &reading.book));
    read.or_else(|| match state.home.rows.all().first() {
        Some(Row::Started(books)) => books.first(),
        _ => None,
    })
}

/// The covers are kept small: a comic has its own as its first page. False while a
/// better one is awaited.
fn cover(book: &Book, fit: Fit, pictures: &mut Pictures) -> (bool, Seen) {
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
