//! What several screens have.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_kit::downloads::Progress;
use bathynomos_reader_core::copies::Copy;
use bathynomos_reader_core::gallery::Subject;
use bathynomos_reader_core::naming::Name;
use bathynomos_reader_core::reading::Beside;
use bathynomos_reader_core::shelf::{Book, Cover, Key, Series};
use bathynomos_reader_core::state::{DRIVES, Notice, State, Top};

use super::{List, Scene};
use crate::action::{Action, Side, Tab};
use crate::paint::{
    BAR, BETWEEN, BUTTON, EDGE, FADED, Painter, Pill, SIDE, SWITCH, Size, icon_only,
};
use crate::pictures::{Fit, Seen, Wanted};
use crate::status;
use crate::words::Words;

/// How far from the bottom of the screen the last buttons are.
const FOOT: i32 = 44;
/// The height of the tabs, and what is between them and the buttons over them.
const TABS: i32 = 192;
const OVER_TABS: i32 = 14;
/// How many cards are side by side.
pub const COLUMNS: usize = 4;
/// The size of their covers, and the space between them.
pub const COVER: (i32, i32) = (258, 372);
const GAP: i32 = 30;
/// The height of a line of a list.
const ROW: i32 = 116;

/// Why there is no page here.
pub fn told(paint: &mut Painter<'_, Action>, why: &str, place: Rect) {
    let line = paint.look(Size::Body, FADED).line;
    let top = place.y + (place.height - line) / 2;
    let row = Rect::new(place.x, top, place.width, line);
    paint.line(why, Size::Body, FADED, row, Align::Middle);
}

/// A white sheet over a part of a page, with a line where it ends.
pub fn sheet(paint: &mut Painter<'_, Action>, rect: Rect) {
    paint.canvas.fill(rect, WHITE);
    let edge = paint.px(EDGE).max(1);
    let line = if rect.y == 0 {
        rect.bottom() - edge
    } else {
        rect.y
    };
    paint
        .canvas
        .fill(Rect::new(rect.x, line, rect.width, edge), BLACK);
    paint.answer(rect, Action::Nothing);
}

/// Where the buttons of a list are, at the bottom of a page without tabs.
pub fn bottom(paint: &Painter<'_, Action>) -> i32 {
    paint.canvas.bounds().bottom() - paint.px(FOOT + BUTTON)
}

/// The same, over the tabs.
pub fn foot(paint: &Painter<'_, Action>) -> i32 {
    paint.canvas.bounds().bottom() - paint.px(TABS + OVER_TABS + BUTTON)
}

/// The lines, from here, of the part that is seen of a list this long: each is ruled off,
/// with its place in the list. Without any, `empty` is told.
pub fn rows(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    top: i32,
    count: usize,
    empty: &str,
) -> Vec<(usize, Rect)> {
    let (screen, side) = (paint.canvas.bounds(), paint.px(SIDE));
    let (height, foot) = (paint.px(ROW), foot(paint));
    let seen = ((foot - top) / height).max(1);
    scene.list.cut(count, seen as usize);
    let first = scene.list.at * seen as usize;
    let mut rows = Vec::new();
    let rule = |top| Rect::new(side, top, screen.width - 2 * side, 0);
    paint.rule(rule(top));
    for (row, at) in (first..count).take(seen as usize).enumerate() {
        let row = Rect::new(0, top + row as i32 * height, screen.width, height);
        paint.rule(rule(row.bottom()));
        rows.push((at, row));
    }
    if rows.is_empty() {
        let row = Rect::new(side, top, screen.width - 2 * side, height);
        paint.middle_line(empty, Size::Body, FADED, row);
    }
    pages(paint, foot, *scene.list, scene.words);
    rows
}

/// The pages that are always one touch away, at the bottom.
pub fn tabs(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    let top = screen.bottom() - paint.px(TABS);
    paint.rule(Rect::new(0, top, screen.width, 0));
    let edge = paint.px(24);
    let audio = (Tab::Audio, "headphones", words.audio);
    let tabs = [
        Some((Tab::Home, "house", words.home)),
        Some((Tab::Library, "squares-four", words.library)),
        scene.audio.is_there().then_some(audio),
        Some((Tab::Settings, "gear-six", words.settings)),
    ];
    let tabs = tabs.into_iter().flatten();
    let width = (screen.width - 2 * edge) / tabs.clone().count() as i32;
    let here = if scene.audio.is_open {
        Tab::Audio
    } else {
        here(scene.state)
    };
    let (round, height) = (paint.px(140), paint.px(76));
    let line = paint.look(Size::Caption, BLACK).line;
    for (at, (tab, icon, label)) in tabs.enumerate() {
        let left = edge + at as i32 * width;
        let place = Rect::new(left, top + paint.px(24), width, height);
        let mut shade = BLACK;
        if tab == here {
            let middle = Rect::new(left + (width - round) / 2, place.y, round, height);
            paint.canvas.round(middle, height / 2, BLACK);
            shade = WHITE;
        }
        paint.icon(icon, paint.px(52), shade, place);
        let under = Rect::new(left, top + paint.px(112), width, line);
        paint.line(label, Size::Caption, BLACK, under, Align::Middle);
        let whole = Rect::new(left, top, width, screen.bottom() - top);
        paint.answer(whole, Action::Tab(tab));
    }
}

/// The tab of the page that is seen, or of the one under it.
fn here(state: &State) -> Tab {
    match state.home.menu.page() {
        Top::Home => Tab::Home,
        Top::Settings => Tab::Settings,
        Top::Everything | Top::Category(..) | Top::Downloads | Top::Search => Tab::Library,
    }
}

/// What goes through a list that does not fit on the screen, from this height down.
pub fn pages(paint: &mut Painter<'_, Action>, top: i32, list: List, words: &Words) {
    if list.parts < 2 {
        return;
    }
    let text = words.place(list.at + 1, list.parts);
    arrows(paint, top, list);
    let line = paint.look(Size::Caption, FADED).line;
    let top = top + (paint.px(BUTTON) - line) / 2;
    let place = Rect::new(0, top, paint.canvas.bounds().width, line);
    paint.line(&text, Size::Caption, FADED, place, Align::Middle);
}

/// Which part is seen of a list this long, from this height down, between the buttons
/// that lead to the others, which may be lower.
pub fn range(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    (top, buttons): (i32, i32),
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
    arrows(paint, buttons, list);
    let screen = paint.canvas.bounds().width;
    let line = paint.look(Size::Caption, FADED).line;
    let place = Rect::new(0, top + (paint.px(BUTTON) - line) / 2, screen, line);
    let text = format!("{range}  ·  {at}");
    paint.line(&text, Size::Caption, FADED, place, Align::Middle);
}

/// The buttons on both sides of what tells where one is in a list.
pub fn arrows(paint: &mut Painter<'_, Action>, top: i32, list: List) {
    let screen = paint.canvas.bounds();
    if list.at > 0 {
        let left = paint.px(SIDE);
        paint.pill((left, top), icon_only("caret-left"), Action::ListPrevious);
    }
    if list.at + 1 < list.parts {
        let left = screen.right() - paint.px(SIDE + BUTTON);
        paint.pill((left, top), icon_only("caret-right"), Action::ListNext);
    }
}

pub const fn label(label: &str, is_on: bool) -> Pill<'_> {
    Pill {
        icon: None,
        label: Some(label),
        is_on,
        is_off: false,
    }
}

/// The buttons that fit side by side, and those that go under them.
fn rows_of_pills<'a, 'b>(
    paint: &mut Painter<'_, Action>,
    pills: &'b [(Pill<'a>, Action)],
) -> Vec<&'b [(Pill<'a>, Action)]> {
    let room = paint.canvas.bounds().width - 2 * paint.px(SIDE);
    let gap = paint.px(BETWEEN);
    let (mut rows, mut start, mut used) = (Vec::new(), 0, 0);
    for (at, (pill, _)) in pills.iter().enumerate() {
        let width = paint.pill_width(*pill);
        if at > start && used + gap + width > room {
            rows.push(&pills[start..at]);
            (start, used) = (at, width);
        } else {
            used += width + if at > start { gap } else { 0 };
        }
    }
    rows.push(&pills[start..]);
    rows
}

pub fn height_of_pills(paint: &mut Painter<'_, Action>, pills: &[(Pill<'_>, Action)]) -> i32 {
    let rows = rows_of_pills(paint, pills).len() as i32;
    rows * paint.px(BUTTON + BETWEEN) - paint.px(BETWEEN)
}

/// Buttons in the middle of the screen, over as many lines as they need.
pub fn row_of_pills(paint: &mut Painter<'_, Action>, mut top: i32, pills: &[(Pill<'_>, Action)]) {
    let gap = paint.px(BETWEEN);
    for row in rows_of_pills(paint, pills) {
        let widths: i32 = row.iter().map(|(pill, _)| paint.pill_width(*pill)).sum();
        let gaps = gap * (row.len() as i32 - 1);
        let mut left = (paint.canvas.bounds().width - widths - gaps) / 2;
        for (pill, action) in row {
            left = paint.pill((left, top), *pill, *action).right() + gap;
        }
        top += paint.px(BUTTON) + gap;
    }
}

/// The part of a screen of this height, at its top, that leads to the time, the light
/// and the controls of a book.
pub const fn top(height: i32) -> i32 {
    height / 8
}

/// The sides of a page turn it, but for their top, which shows the controls as the
/// middle does.
pub fn turns(paint: &mut Painter<'_, Action>) {
    let screen = paint.canvas.bounds();
    let side = screen.width * 3 / 10;
    paint.answer(screen, Action::Controls);
    let top = top(screen.height);
    let height = screen.height - top;
    let left = Rect::new(0, top, side, height);
    paint.answer(left, Action::Aside(Side::Left));
    let right = Rect::new(screen.width - side, top, side, height);
    paint.answer(right, Action::Aside(Side::Right));
}

/// What leads back to where the reader was, over the pages.
pub fn way_back(paint: &mut Painter<'_, Action>, label: &str, action: Action) {
    let pill = Pill {
        label: Some(label),
        ..Pill::default()
    };
    let height = paint.px(BUTTON);
    let left = paint.px(SIDE);
    // Above the line that tells how far the book is read, and its marks.
    let top = paint.canvas.bounds().bottom() - paint.px(20) - height;
    let ground = Rect::new(left, top, paint.pill_width(pill), height);
    paint.canvas.round(ground, height / 2, WHITE);
    paint.pill((left, top), pill, action);
}

/// What leads from the book that is read to the home page, beside the status and the
/// light.
pub fn reading_head(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    status::controls(
        paint,
        scene.now,
        scene.audio.listening.as_ref(),
        scene.words,
    );
    let home = Pill {
        icon: Some("house"),
        label: Some(scene.words.home),
        ..Pill::default()
    };
    let place = (paint.px(SIDE), paint.px(status::BUTTONS));
    paint.pill(place, home, Action::Tab(Tab::Home));
}

/// What is read, where the reader is in it, and what else the book has, at the bottom.
/// Tells where the line that goes through the pages is to be, between two buttons when
/// there is something at its ends.
pub fn reading_foot(
    paint: &mut Painter<'_, Action>,
    (title, place): (&str, &str),
    ends: Option<[(&str, Option<Action>); 2]>,
    buttons: &[(Pill<'_>, Action)],
) -> Rect {
    let screen = paint.canvas.bounds();
    let side = paint.px(SIDE);
    let line = paint.look(Size::Body, BLACK).line;
    let (padding, above, under) = (paint.px(36), paint.px(56), paint.px(62));
    let buttons_height = height_of_pills(paint, buttons);
    let height = padding + 2 * line + above + paint.px(BAR) + under + buttons_height;
    let height = height + paint.px(48);
    let rect = Rect::new(0, screen.height - height, screen.width, height);
    sheet(paint, rect);
    let mut row = Rect::new(side, rect.y + padding, screen.width - 2 * side, line);
    paint.line(title, Size::Body, BLACK, row, Align::Middle);
    row.y += line;
    paint.line(place, Size::Body, FADED, row, Align::Middle);
    row = Rect::new(side, row.bottom() + above, row.width, paint.px(BAR));
    row_of_pills(paint, row.bottom() + under, buttons);
    let Some(ends) = ends else {
        return row;
    };
    let button = paint.px(BUTTON);
    let top = row.y + (row.height - button) / 2;
    for ((icon, action), left) in ends.into_iter().zip([row.x, row.right() - button]) {
        let pill = Pill {
            is_off: action.is_none(),
            ..icon_only(icon)
        };
        paint.pill((left, top), pill, action.unwrap_or(Action::Nothing));
    }
    let inside = button + paint.px(48);
    Rect::new(row.x + inside, row.y, row.width - 2 * inside, row.height)
}

pub fn title_of(book: &Book, words: &Words) -> String {
    let name = words.volume(&book.name);
    if name.is_empty() || name == book.series_title {
        book.series_title.clone()
    } else {
        format!("{} · {name}", book.series_title)
    }
}

/// What comes after the last page.
pub fn end(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, name: &Name) {
    let words = scene.words;
    let last_page = Pill {
        icon: Some("caret-left"),
        label: Some(words.back),
        is_on: false,
        is_off: false,
    };
    let screen = paint.canvas.bounds();
    let side = paint.px(SIDE);
    status::line(paint, scene.now, words);
    let top = paint.px(status::BUTTONS);
    paint.pill((side, top), last_page, Action::LastPage);
    let width = screen.width - 2 * side;
    let mut top = paint.px(330);
    let title = paint.look(Size::Heading, BLACK).line;
    let place = Rect::new(side, top, width, title);
    let text = words.end_of(&words.volume(name));
    paint.line(&text, Size::Heading, BLACK, place, Align::Middle);
    top += title + paint.px(56);
    let mut buttons = Vec::new();
    if let Some(next) = scene.state.beside(Beside::Next) {
        let place = Rect::new(
            (screen.width - paint.px(330)) / 2,
            top,
            paint.px(330),
            paint.px(489),
        );
        let seen = cover_of(scene, &next.key, Cover::Book(next.key.id.clone()), place);
        paint.cover(place, &seen);
        paint.answer(place, Action::Choose(0, 0));
        top = place.bottom() + paint.px(24);
        let line = paint.look(Size::Body, FADED).line;
        let place = Rect::new(side, top, width, line);
        paint.line(
            &words.volume(&next.name),
            Size::Body,
            FADED,
            place,
            Align::Middle,
        );
        top += line + paint.px(56);
        let read_on = Pill {
            icon: Some("book-open"),
            label: Some(words.read_on),
            is_on: true,
            is_off: false,
        };
        buttons.push((read_on, Action::Choose(0, 0)));
    }
    let is_only = buttons.is_empty();
    buttons.push((label(words.close_book, is_only), Action::Choose(0, 1)));
    row_of_pills(paint, top, &buttons);
}

/// The status, the way back where the page is under another, and its title. Tells
/// where the page starts.
pub fn head(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, title: &str) -> i32 {
    status::line(paint, scene.now, scene.words);
    let mut top = paint.px(status::BUTTONS);
    if scene.state.above() > 0 {
        top = back(paint, scene.words) + paint.px(36);
    }
    titled(paint, top, title)
}

/// The title of a page. Tells where it ends.
pub fn titled(paint: &mut Painter<'_, Action>, top: i32, title: &str) -> i32 {
    let left = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * left;
    let place = Rect::new(left, top, width, paint.px(76));
    paint.line(title, Size::Title, BLACK, place, Align::Left);
    place.bottom() + paint.px(28)
}

/// The button that leads to the page under this one. Tells where it ends.
pub fn back(paint: &mut Painter<'_, Action>, words: &Words) -> i32 {
    back_to(paint, words, Action::Back)
}

/// The same where this leads to it.
pub fn back_to(paint: &mut Painter<'_, Action>, words: &Words, action: Action) -> i32 {
    let pill = Pill {
        icon: Some("caret-left"),
        label: Some(words.back),
        is_on: false,
        is_off: false,
    };
    let place = (paint.px(SIDE), paint.px(status::BUTTONS));
    paint.pill(place, pill, action).bottom()
}

/// A line in the middle of the screen, in place of what is not there.
pub fn alone(paint: &mut Painter<'_, Action>, text: &str) {
    let screen = paint.canvas.bounds();
    let line = paint.look(Size::Body, FADED).line;
    let place = Rect::new(0, (screen.height - line) / 2, screen.width, line);
    paint.line(text, Size::Body, FADED, place, Align::Middle);
}

pub fn cover_of(scene: &mut Scene<'_>, key: &Key, cover: Cover, place: Rect) -> Seen {
    let subject = Subject::Cover(key.shelf, cover);
    let fit = Fit::Filling(place.width.max(1) as u32, place.height.max(1) as u32);
    scene.pictures.get(Wanted { subject, fit })
}

/// How much of a book is read, from 0 to 1, if it is started.
pub fn read(book: &Book) -> Option<f64> {
    let last = book.pages.checked_sub(1).filter(|last| *last > 0)?;
    let is_started = book.progress.is_started();
    is_started.then(|| (book.progress.page as f64 / last as f64).min(1.0))
}

/// Where the reader is in a book, if it is started.
pub fn place_in(book: &Book, words: &Words) -> Option<String> {
    let share = read(book)?;
    Some(if book.is_novel {
        words.percent((share * 100.0) as u8)
    } else {
        words.place(book.progress.page + 1, book.pages)
    })
}

/// How far the copy of a book is, if there is one.
pub fn copied(state: &State, book: &Book, words: &Words) -> Option<String> {
    let told = match state.progress(&book.key)? {
        Progress::Copying(part) => return Some(words.percent((100.0 * part).min(100.0) as u8)),
        Progress::Done => words.copied,
        Progress::NoRoom => words.no_room,
        Progress::Waiting | Progress::WaitingForWifi => words.waiting,
        Progress::Refused | Progress::Gone | Progress::Failed => words.copy_failed,
    };
    Some(told.to_owned())
}

/// The same, until it is whole.
pub fn coming(state: &State, book: &Book, words: &Words) -> Option<String> {
    let is_whole = state.copy(&book.key) == Some(Copy::Whole);
    copied(state, book, words).filter(|_| !is_whole)
}

/// A cover and what is under it.
pub enum Card<'a> {
    Book(&'a Book),
    /// With what is told of it.
    Series(&'a Series, String),
}

/// The place of a card among those of its row, from the top of its cover.
pub fn card_place(paint: &Painter<'_, Action>, column: usize, top: i32) -> Rect {
    let step = paint.px(COVER.0) + paint.px(GAP);
    let left = paint.px(SIDE) + step * column as i32;
    Rect::new(left, top, paint.px(COVER.0), paint.px(COVER.1))
}

/// Its title goes over so many `lines` at most, with what is told of it.
pub fn card(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    place: Rect,
    card: &Card<'_>,
    lines: i32,
    action: Action,
) {
    let words = scene.words;
    let line = paint.look(Size::Caption, BLACK).line;
    let top = place.bottom() + paint.px(12);
    let (title, detail) = match card {
        Card::Book(book) => {
            let seen = cover_of(scene, &book.key, Cover::Book(book.key.id.clone()), place);
            paint.cover(place, &seen);
            if let Some(share) = read(book) {
                progress(paint, place, share);
            }
            (&book.series_title, words.volume(&book.name))
        }
        Card::Series(series, detail) => {
            let cover = Cover::Series(series.key.id.clone());
            let seen = cover_of(scene, &series.key, cover, place);
            paint.cover(place, &seen);
            if scene.state.on_device(series).is_none() {
                cloud(paint, place);
            }
            (&series.title, detail.clone())
        }
    };
    let has_detail = !detail.is_empty() && detail != *title;
    let room = Rect::new(place.x, top, place.width, line * lines);
    let title_room = if has_detail && lines > 1 {
        Rect::new(room.x, room.y, room.width, room.height - line)
    } else {
        room
    };
    let used = paint.text(title, Size::Caption, BLACK, title_room);
    if has_detail && lines > 1 {
        let place = Rect::new(room.x, top + used, room.width, line);
        paint.line(&detail, Size::Caption, FADED, place, Align::Left);
    }
    let whole = Rect::new(place.x, place.y, place.width, room.bottom() - place.y);
    paint.answer(whole, action);
}

/// How much of a book is read, over the bottom of its cover.
pub fn progress(paint: &mut Painter<'_, Action>, cover: Rect, share: f64) {
    let inside = paint.px(14);
    let under = Rect::new(
        cover.x + inside,
        cover.bottom() - paint.px(44),
        cover.width - 2 * inside,
        paint.px(28),
    );
    paint.canvas.round(under, under.height / 2, WHITE);
    let bar = (under.x + paint.px(8), under.y + paint.px(9));
    paint.bar(bar, under.width - 2 * paint.px(8), share);
}

/// The mark of what is read, over the corner of a cover.
pub fn done(paint: &mut Painter<'_, Action>, cover: Rect) {
    let (size, inset) = (paint.px(54), paint.px(12));
    let place = Rect::new(
        cover.right() - size - inset,
        cover.bottom() - size - inset,
        size,
        size,
    );
    let around = place.inset(-paint.px(4));
    paint.canvas.round(around, around.height / 2, WHITE);
    paint.canvas.round(place, size / 2, BLACK);
    paint.icon("check", paint.px(32), WHITE, place);
}

/// The mark of what cannot be read without the network, over the other corner.
pub fn cloud(paint: &mut Painter<'_, Action>, cover: Rect) {
    let from_top = cover.height - paint.px(54 + 12);
    mark(paint, cover, from_top, "cloud");
}

/// What the cloud leaves of a cover, for what tells how much of it was read.
pub fn beside_cloud(paint: &Painter<'_, Action>, cover: Rect) -> Rect {
    let taken = paint.px(12 + 54);
    Rect::new(
        cover.x + taken,
        cover.y,
        cover.width - taken,
        cover.height - paint.px(11),
    )
}

/// The mark of what is listened to, at the top of a cover.
pub fn listened(paint: &mut Painter<'_, Action>, cover: Rect) {
    let from_top = paint.px(12);
    mark(paint, cover, from_top, "headphones");
}

fn mark(paint: &mut Painter<'_, Action>, cover: Rect, from_top: i32, icon: &str) {
    let size = paint.px(54);
    let place = Rect::new(cover.x + paint.px(12), cover.y + from_top, size, size);
    let around = place.inset(-paint.px(4));
    paint.canvas.round(around, around.height / 2, WHITE);
    let edge = paint.px(EDGE).max(1);
    paint.canvas.framed(place, size / 2, edge, WHITE);
    paint.icon(icon, paint.px(34), BLACK, place);
}

/// Whether a book can be read without the network.
pub fn is_here(state: &State, book: &Book) -> bool {
    book.key.shelf == DRIVES || state.copy(&book.key) == Some(Copy::Whole)
}

/// The height of a line of a list.
pub const LINE: i32 = 77;

/// A line of a list: a name, what is told of it, and whether it is on the device.
pub fn line(
    paint: &mut Painter<'_, Action>,
    top: i32,
    (name, detail, is_here): (&str, &str, bool),
    action: Action,
) {
    let side = paint.px(SIDE);
    let screen = paint.canvas.bounds().width;
    let whole = Rect::new(0, top, screen, paint.px(LINE));
    let cloud = paint.px(40);
    let right = screen - side;
    if !is_here {
        let place = Rect::new(right - cloud, top, cloud, whole.height);
        paint.icon("cloud", cloud, BLACK, place);
    }
    // Under one another, whether the cloud is there or not.
    let right = right - cloud - paint.px(24);
    let width = paint.width(detail, Size::Caption);
    let place = Rect::new(right - width, top, width, whole.height);
    paint.middle_line(detail, Size::Caption, FADED, place);
    let place = Rect::new(side, top, place.x - paint.px(24) - side, whole.height);
    paint.middle_line(name, Size::Body, BLACK, place);
    paint.rule(Rect::new(side, whole.bottom(), screen - 2 * side, 0));
    paint.answer(whole, action);
}

/// What is wrong, and what the reader can do about it.
pub struct Trouble {
    pub title: String,
    pub detail: &'static str,
    pub answer: &'static str,
}

/// Of the `server` of this name, when there are several.
pub fn trouble(notice: Notice, server: Option<&str>, words: &Words) -> Trouble {
    match notice {
        Notice::Unreachable => Trouble {
            title: server.map_or(words.unreachable.to_owned(), |it| {
                words.unreachable_named(it)
            }),
            detail: words.check_server,
            answer: words.try_again,
        },
        Notice::SignInAgain => Trouble {
            title: server.map_or(words.sign_in_again.to_owned(), |it| {
                words.sign_in_again_to(it)
            }),
            detail: "",
            answer: words.sign_in,
        },
        Notice::Failed => Trouble {
            title: words.went_wrong.to_owned(),
            detail: "",
            answer: words.try_again,
        },
    }
}

/// What is at the end of an entry.
#[derive(Clone, Copy)]
pub enum Answer<'a> {
    Button(&'a str),
    Switch(bool),
    /// It has a page of its own.
    Open,
    /// It only tells something.
    Nothing,
    /// It goes from step to step: what comes before, as the action does, and whether
    /// there is any on both sides.
    Steps(Action, [bool; 2]),
}

/// Something that can be chosen between two rules, with what is told of it.
/// Returns where it ends.
pub fn entry(
    paint: &mut Painter<'_, Action>,
    top: i32,
    (title, detail): (&str, &str),
    (answer, action): (Answer<'_>, Action),
) -> i32 {
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    paint.rule(Rect::new(side, top, width, 0));
    let taken = match answer {
        Answer::Button(text) => paint.pill_width(label(text, false)),
        Answer::Switch(_) => paint.px(SWITCH.0),
        Answer::Open => paint.px(BUTTON),
        Answer::Nothing => 0,
        Answer::Steps(..) => paint.px(2 * BUTTON + BETWEEN),
    };
    let right = side + width - taken;
    let line = paint.look(Size::Body, BLACK).line;
    let text = right - paint.px(36) - side;
    let place = Rect::new(side, top + paint.px(32), text, line);
    paint.line(title, Size::Body, BLACK, place, Align::Left);
    let caption = paint.look(Size::Caption, FADED).line;
    let between = paint.px(if detail.is_empty() { 0 } else { 4 });
    let place = Rect::new(side, place.bottom() + between, text, 3 * caption);
    let used = paint.text(detail, Size::Caption, FADED, place);
    let bottom = place.y + used + paint.px(32);
    let middle = |height| (top + bottom - height) / 2;
    match answer {
        Answer::Button(text) => {
            let place = (right, middle(paint.px(BUTTON)));
            paint.pill(place, label(text, false), action);
        }
        Answer::Switch(is_on) => {
            let place = (right, middle(paint.px(SWITCH.1)));
            paint.toggle(place, is_on);
            paint.answer(Rect::new(side, top, width, bottom - top), action);
        }
        Answer::Open => {
            let place = (right, middle(paint.px(BUTTON)));
            paint.pill(place, icon_only("caret-right"), action);
            paint.answer(Rect::new(side, top, width, bottom - top), action);
        }
        Answer::Nothing => {}
        Answer::Steps(less, are_there) => {
            let mut left = right;
            for (sign, action, is_there) in [
                ("minus", less, are_there[0]),
                ("plus", action, are_there[1]),
            ] {
                let pill = Pill {
                    is_off: !is_there,
                    ..icon_only(sign)
                };
                let action = if is_there { action } else { Action::Nothing };
                let place = (left, middle(paint.px(BUTTON)));
                left = paint.pill(place, pill, action).right() + paint.px(BETWEEN);
            }
        }
    }
    paint.rule(Rect::new(side, bottom, width, 0));
    bottom
}
