//! The cover of a book that is under way, for a moment before its page, with where the
//! reader is in it.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::shelf::Book;
use bathynomos_reader_core::state::State;

use super::parts::{place_in, read, title_of};
use super::sleep;
use crate::action::Action;
use crate::paint::{FADED, Painter, SIDE, Size};
use crate::pictures::{Fit, Pictures, Seen};
use crate::words::Words;

/// What is under the cover.
const FOOT: i32 = 250;

/// The book that is read, of either kind.
pub fn book(state: &State) -> Option<&Book> {
    let novel = state.novel().map(|novel| &novel.book);
    novel.or(state.reading().map(|reading| &reading.book))
}

/// What came of the cover.
pub enum Drawn {
    Whole,
    Awaited,
    Missing,
}

/// Once it `is_late`, a cover that is smaller than the screen will do.
pub fn draw(
    paint: &mut Painter<'_, Action>,
    state: &State,
    pictures: &mut Pictures,
    words: &Words,
    is_late: bool,
) -> Drawn {
    let Some(book) = book(state) else {
        return Drawn::Missing;
    };
    let screen = paint.canvas.bounds();
    let foot = paint.px(FOOT);
    let place = Rect::new(0, 0, screen.width, screen.height - foot);
    let fit = Fit::Filling(place.width as u32, place.height as u32);
    match sleep::cover(book, fit, pictures) {
        (false, _) if !is_late => return Drawn::Awaited,
        (_, Seen::There(picture)) => paint.canvas.picture(place, &picture.pixels),
        _ => return Drawn::Missing,
    }
    paint
        .canvas
        .fill(Rect::new(0, place.height, screen.width, foot), WHITE);
    let edge = Rect::new(0, place.height, screen.width, paint.px(3).max(1));
    paint.canvas.fill(edge, BLACK);

    let side = paint.px(SIDE);
    let width = screen.width - 2 * side;
    let novel = state.novel();
    let title = novel.map_or_else(
        || title_of(book, words),
        |it| super::novel::heading(it, words),
    );
    let at = match novel {
        Some(novel) => super::novel::place(novel, words),
        None => place_in(book, words).unwrap_or_default(),
    };
    let (heading, body) = (
        paint.look(Size::Heading, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let row = Rect::new(side, place.height + paint.px(34), width, heading);
    let taken = paint.width(&at, Size::Body) + paint.px(36);
    let left = Rect::new(side, row.y, width - taken, heading);
    paint.line(&title, Size::Heading, BLACK, left, Align::Left);
    let top = row.y + (heading - body) / 2;
    let right = Rect::new(side, top, width, body);
    paint.line(&at, Size::Body, FADED, right, Align::Right);
    if let Some(pages) = novel.and_then(|it| it.pages_left()) {
        let under = Rect::new(side, row.bottom() + paint.px(8), width, body);
        paint.line(
            &words.left_in_chapter(pages),
            Size::Body,
            FADED,
            under,
            Align::Left,
        );
    }
    let bar = (side, screen.height - paint.px(54));
    paint.bar(bar, width, read(book).unwrap_or_default());
    paint.answer(screen, Action::Page);
    Drawn::Whole
}
