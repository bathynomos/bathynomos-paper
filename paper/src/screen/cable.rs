//! What is shown while a computer has the drive of the books.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;

use crate::action::Action;
use crate::paint::{Painter, Size};
use crate::status::{self, Now};
use crate::words::Words;

const ICON: i32 = 150;
/// The top of the picture, of what it is about, and of what the reader does.
const PICTURE: i32 = 520;
const TITLE: i32 = 724;
const NEXT: i32 = 826;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cable {
    /// The computer has the drive.
    Given,
    /// It was pulled out before the computer had let go of the drive.
    Checked,
}

pub fn draw(paint: &mut Painter<'_, Action>, now: &Now, words: &Words, cable: Cable) {
    status::line(paint, now, words);
    let width = paint.canvas.bounds().width;
    let (top, icon) = (paint.px(PICTURE), paint.px(ICON));
    paint.icon("usb", icon, BLACK, Rect::new(0, top, width, icon));
    let (title, next) = match cable {
        Cable::Given => (words.on_computer, words.eject_to_go_on),
        Cable::Checked => (words.checking_books, ""),
    };
    for (text, size, top) in [(title, Size::Title, TITLE), (next, Size::Body, NEXT)] {
        let line = paint.look(size, BLACK).line;
        let place = Rect::new(0, paint.px(top), width, line);
        paint.line(text, size, BLACK, place, Align::Middle);
    }
}
