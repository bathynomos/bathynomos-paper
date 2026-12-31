//! What is shown of the books, in which order and how, and what goes through them: the
//! same buttons wherever there are some.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;

use super::parts::{arrows, foot, label};
use super::{List, Scene};
use crate::action::{Action, Audio};
use crate::audio::Kind;
use crate::library::{Browse, Card, Look, Order, Shown};
use crate::paint::{BUTTON, FADED, ICON, Painter, Pill, SIDE, Size};
use crate::status;
use crate::words::Words;

/// Their top, under the kinds of books.
const WAYS: i32 = status::BUTTONS + BUTTON + 16;
/// The top of the lines of a list of books, and that of their covers.
pub const LIST: i32 = WAYS + BUTTON + 10;
pub const COVERS: i32 = WAYS + BUTTON + 34;

/// The width of each half of a button that has two.
const HALF: i32 = 100;

/// The letters that a card leads to.
const LETTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ#";
const LETTERS_BESIDE: usize = 9;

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
        let here = (["cloud", "device-tablet"], browse.is_only_here);
        left = halves(paint, (left, top), here, Action::OnlyHere).right() + gap;
    }
    let is_list = browse.look == Look::List;
    let other = if is_list { Look::Covers } else { Look::List };
    let right = paint.canvas.bounds().right() - side - paint.px(2 * HALF);
    let look = (["squares-four", "list-bullets"], is_list);
    halves(paint, (right, top), look, Action::Look(other));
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

/// Two icons side by side, the black one for what is seen: a touch goes to the other.
fn halves(
    paint: &mut Painter<'_, Action>,
    (left, top): (i32, i32),
    (icons, is_second): ([&str; 2], bool),
    action: Action,
) -> Rect {
    let (half, height) = (paint.px(HALF), paint.px(BUTTON));
    let whole = Rect::new(left, top, 2 * half, height);
    paint.frame(whole, false);
    let seen = usize::from(is_second);
    for (at, icon) in icons.into_iter().enumerate() {
        let place = Rect::new(left + at as i32 * half, top, half, height);
        let mut shade = BLACK;
        if at == seen {
            let inside = place.inset(paint.px(9));
            paint.canvas.round(inside, inside.height / 2, BLACK);
            shade = WHITE;
        }
        paint.icon(icon, paint.px(ICON), shade, place);
    }
    paint.answer(whole, action);
    whole
}

const SHOWN: [Shown; 4] = [Shown::All, Shown::Started, Shown::Unread, Shown::Finished];
const ORDERS: [Order; 4] = [Order::Authors, Order::Titles, Order::Added, Order::Read];

/// What the button that was touched leads to.
pub fn card(
    paint: &mut Painter<'_, Action>,
    (browse, of): (&Browse, Of),
    initials: &[char],
    words: &Words,
) {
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
        Some(Card::Letters) => letters(paint, words, initials),
        None => {}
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

/// Goes to those that start with the letter that was chosen.
pub fn go_to_letter(scene: &mut Scene<'_>, initials: &[char], seen: usize) {
    let letter = scene.letter.take();
    if let Some(at) = letter.and_then(|letter| initials.iter().position(|it| *it == letter)) {
        scene.list.at = at / seen;
    }
}

/// Goes through the pages, or to a letter where there are some.
pub fn turns(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, initials: &[char], seen: usize) {
    let words = scene.words;
    let List { at, parts } = *scene.list;
    if parts < 2 {
        return;
    }
    let top = foot(paint);
    arrows(paint, top, *scene.list);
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
