//! What is shown of the books, and in which order: the same buttons wherever there are
//! some.

use bathynomos_ink::canvas::Rect;
use bathynomos_ink::text::Align;

use super::parts::label;
use crate::action::{Action, Audio};
use crate::audio::Kind;
use crate::library::{Browse, Card, Look, Order, Shown};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::status;
use crate::words::Words;

/// Their top, under the kinds of books.
const WAYS: i32 = status::BUTTONS + BUTTON + 16;
/// The top of the lines of a list of books, and that of their covers.
pub const LIST: i32 = WAYS + BUTTON + 10;
pub const COVERS: i32 = WAYS + BUTTON + 34;

/// What the books are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Of {
    Library,
    Audio(Kind),
}

const fn order_name(order: Order, of: Of, words: &Words) -> &'static str {
    match order {
        Order::Authors if matches!(of, Of::Audio(Kind::Music)) => words.by_artist,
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

/// What is there at the left, and at the right what is shown of it, in which order, and
/// how. What leaves something out is black.
pub fn draw(
    paint: &mut Painter<'_, Action>,
    (browse, of): (&Browse, Of),
    has_servers: bool,
    words: &Words,
) {
    let (side, top, gap) = (paint.px(SIDE), paint.px(WAYS), paint.px(12));
    let mut left = side;
    if has_servers {
        let pill = label(words.on_device, browse.is_only_here);
        left = paint.pill((left, top), pill, Action::OnlyHere).right() + gap;
    }
    let (icon, other) = match browse.look {
        Look::Covers => ("list-bullets", Look::List),
        Look::List => ("squares-four", Look::Covers),
    };
    let right = paint.canvas.bounds().right() - side - paint.px(BUTTON);
    paint.pill((right, top), icon_only(icon), Action::Look(other));
    let sort = Pill {
        icon: Some("arrows-down-up"),
        ..label(order_name(browse.order, of, words), false)
    };
    let right = right - gap - paint.pill_width(sort);
    paint.pill((right, top), sort, Action::Card(Card::Order));
    if of == Of::Audio(Kind::Music) {
        // It is heard again and again: none of it is finished.
        let shuffle = Pill {
            icon: Some("shuffle"),
            ..label(words.shuffle, false)
        };
        paint.pill((left, top), shuffle, Action::Audio(Audio::Shuffle));
        return;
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
    let right = right - gap - paint.pill_width(filter);
    paint.pill((right, top), filter, Action::Card(Card::Shown));
}

const SHOWN: [Shown; 4] = [Shown::All, Shown::Started, Shown::Unread, Shown::Finished];
const ORDERS: [Order; 4] = [Order::Authors, Order::Titles, Order::Added, Order::Read];

/// What the button that was touched leads to.
pub fn card(paint: &mut Painter<'_, Action>, (browse, of): (&Browse, Of), words: &Words) {
    match browse.card {
        Some(Card::Shown) => {
            let name = |it| (shown_name(it, words), browse.shown == it, Action::Shown(it));
            choose(paint, (Card::Shown, words.show), &SHOWN.map(name));
        }
        Some(Card::Order) => {
            let name = |it| {
                (
                    order_name(it, of, words),
                    browse.order == it,
                    Action::Order(it),
                )
            };
            let choices = ORDERS.map(name);
            // Where the listener is in the music is not kept.
            let count = ORDERS.len() - usize::from(of == Of::Audio(Kind::Music));
            choose(paint, (Card::Order, words.sort_by), &choices[..count]);
        }
        Some(Card::Letters) | None => {}
    }
}

/// A sheet over the books: a touch beside it takes it away.
pub fn sheet(paint: &mut Painter<'_, Action>, card: Card, (top, height): (i32, i32)) -> Rect {
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Card(card));
    let side = paint.px(SIDE);
    let rect = Rect::new(side, top, screen.width - 2 * side, height);
    paint.card(rect);
    paint.answer(rect, Action::Nothing);
    rect
}

/// What can be chosen, on a card under the buttons.
fn choose(
    paint: &mut Painter<'_, Action>,
    (card, title): (Card, &str),
    choices: &[(&str, bool, Action)],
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
    for &(name, is_on, action) in choices {
        left = paint.pill((left, top), label(name, is_on), action).right() + paint.px(12);
    }
}
