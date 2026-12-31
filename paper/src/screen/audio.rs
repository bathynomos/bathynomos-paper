//! The audiobooks of the device, and the player of the one that is listened to.

use bathynomos_audio_core::timer::{CHOICES, Until};
use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;

use super::Scene;
use super::parts::{COLUMNS, back, card_place, done, foot, pages, progress, tabs, titled};
use crate::action::{Action, Audio as Asked, Radio};
use crate::audio::{Audio, Audiobook, Listening, Over};
use crate::paint::{BETWEEN, BUTTON, FADED, ICON, Painter, SIDE, Size};
use crate::player::State;
use crate::status;
use crate::words::Words;

/// From a cover to what is under it, and to the next row.
const UNDER: i32 = 12;
const ROW: i32 = 56;
/// How many lines the title of a book has under its cover.
const LINES: i32 = 2;

/// The player: the cover, what is heard, the bar, and the buttons.
const COVER: (i32, i32) = (250, 560);
const TITLE: i32 = 846;
const PLACE: i32 = 1044;
const TURNS: i32 = 1160;
const TURN: i32 = 148;
const STEP: i32 = 110;
const OTHERS: i32 = 1406;

/// The height of a chapter in their list.
const CHAPTER: i32 = 116;
/// Where that list starts.
const HEAD: i32 = status::BUTTONS + BUTTON + 24;

/// What is open of them.
pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    match (scene.audio.over, &scene.audio.listening) {
        (Some(Over::Player), Some(listening)) => player(paint, scene, listening),
        (Some(Over::Chapters), Some(listening)) => chapters(paint, scene, listening),
        _ => books(paint, scene),
    }
}

/// The books, by their covers.
fn books(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    let top = titled(paint, paint.px(status::BUTTONS), words.audiobooks);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let Some(books) = scene.audio.books() else {
        return super::parts::alone(paint, words.loading);
    };
    if books.is_empty() {
        let line = paint.look(Size::Body, FADED).line;
        let place = Rect::new(side, top, width, 4 * line);
        paint.text(words.how_to_listen, Size::Body, FADED, place);
        return;
    }
    let line = paint.look(Size::Caption, BLACK).line;
    let square = card_place(paint, 0, top).width;
    let step = square + paint.px(UNDER) + LINES * line + paint.px(ROW);
    let rows = ((foot(paint) - top) / step).max(1);
    let seen = rows as usize * COLUMNS;
    scene.list.cut(books.len(), seen);
    let first = scene.list.at * seen;
    for (place, (at, book)) in (books.iter().enumerate().skip(first).take(seen)).enumerate() {
        let top = top + (place / COLUMNS) as i32 * step;
        let left = card_place(paint, place % COLUMNS, top).x;
        let cover = Rect::new(left, top, square, square);
        let seen = paint.cover(cover, &scene.audio.cover(book, square as u32));
        match scene.audio.heard(book) {
            Some(1.0) => done(paint, seen),
            Some(share) => progress(paint, seen, share),
            None => {}
        }
        let title = Rect::new(left, cover.bottom() + paint.px(UNDER), square, LINES * line);
        paint.text(&book.title, Size::Caption, BLACK, title);
        let whole = Rect::new(left, top, square, title.bottom() - top);
        paint.answer(whole, Action::Audio(Asked::Book(at)));
    }
    pages(paint, foot(paint), *scene.list, words);
}

/// What a chapter is called.
pub fn chapter(book: &Audiobook, at: usize, words: &Words) -> String {
    let told = book.book.chapters().get(at);
    let title = told.and_then(|it| it.title.clone());
    title.unwrap_or_else(|| words.chapter(at + 1))
}

/// Why there is no sound, if it is not that the reader stopped it.
pub fn trouble(state: State, words: &Words) -> Option<&'static str> {
    match state {
        State::Unreadable => Some(words.unreadable_sound),
        State::Silent => Some(words.no_sound),
        State::Paused | State::Playing | State::Over => None,
    }
}

/// An icon in a circle, in the middle of a place.
fn round(
    paint: &mut Painter<'_, Action>,
    (middle, top, side): (i32, i32, i32),
    (icon, is_on): (&str, bool),
    action: Action,
) -> Rect {
    let place = Rect::new(middle - side / 2, top, side, side);
    paint.frame(place, is_on);
    let shade = if is_on { WHITE } else { BLACK };
    paint.icon(icon, side * ICON / BUTTON, shade, place);
    paint.answer(place, action);
    place
}

fn player(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, listening: &Listening) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    status::line(paint, scene.now, words);
    back(
        paint,
        if scene.audio.is_open {
            words.audio
        } else {
            words.back
        },
    );
    let book = &listening.book;
    let cover = Rect::new(
        (screen.width - paint.px(COVER.1)) / 2,
        paint.px(COVER.0),
        paint.px(COVER.1),
        paint.px(COVER.1),
    );
    paint.cover(cover, &scene.audio.cover(book, cover.width as u32));
    let (side, told) = (paint.px(SIDE), listening.told());
    let title = paint.look(Size::Title, BLACK).line;
    let body = paint.look(Size::Body, BLACK).line;
    let row = Rect::new(side, paint.px(TITLE), screen.width - 2 * side, title);
    let name = chapter(book, listening.chapter(), words);
    paint.line(&name, Size::Title, BLACK, row, Align::Middle);
    let row = Rect::new(row.x, row.bottom() + paint.px(8), row.width, body);
    let under = trouble(told.state, words).unwrap_or(&book.title);
    paint.line(under, Size::Body, FADED, row, Align::Middle);

    let row = Rect::new(side, paint.px(PLACE), row.width, paint.px(BUTTON));
    status::place_or_volume(paint, scene.now, listening, row, words);

    let middle = screen.width / 2;
    let (turn, step) = (paint.px(TURN), paint.px(STEP));
    let under = paint.px(TURNS) + (turn - step) / 2;
    let apart = paint.px(210);
    let icon = if listening.is_playing() {
        "pause"
    } else {
        "play"
    };
    let place = (middle, paint.px(TURNS), turn);
    round(paint, place, (icon, true), Action::Audio(Asked::Turn));
    for (at, icon, action) in [
        (middle - apart, "skip-back", Asked::Previous),
        (middle + apart, "skip-forward", Asked::Next),
    ] {
        round(
            paint,
            (at, under, step),
            (icon, false),
            Action::Audio(action),
        );
    }
    others(paint, scene, listening);
}

/// What else there is to do, each with its name under it.
fn others(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, listening: &Listening) {
    let words = scene.words;
    let bluetooth = scene.now.status.bluetooth.as_ref();
    let volume = bluetooth.and_then(|it| it.volume);
    let mut all = vec![(
        "list-bullets",
        false,
        words.chapters.to_owned(),
        Action::Audio(Asked::Chapters),
    )];
    let end = Audio::end_of_timer(listening, scene.time.time_zone());
    all.push((
        "moon",
        end.is_some(),
        end.unwrap_or_else(|| words.timer.to_owned()),
        Action::Audio(Asked::Timer),
    ));
    if let Some(bluetooth) = bluetooth {
        let connected = bluetooth.connected();
        let icon = connected.map_or("bluetooth", |it| super::bluetooth::kind(it.kind));
        let name = connected.map_or(words.bluetooth, |it| &it.name);
        let action = Action::Known(Radio::Bluetooth);
        all.push((icon, false, name.to_owned(), action));
    }
    if let Some(volume) = volume {
        let name = format!("{} {volume}", words.volume_of_sound);
        let is_open = listening.is_volume_open;
        all.push(("speaker-high", is_open, name, Action::Audio(Asked::Volume)));
    }
    let side = paint.px(SIDE);
    // Where nothing has a volume, its place stays empty: the others do not move.
    let width = (paint.canvas.bounds().width - 2 * side) / 4;
    let line = paint.look(Size::Caption, BLACK).line;
    for (at, (icon, is_on, name, action)) in (0..).zip(&all) {
        let left = side + at * width;
        let place = (left + width / 2, paint.px(OTHERS), paint.px(BUTTON));
        let button = round(paint, place, (icon, *is_on), *action);
        let under = Rect::new(left, button.bottom() + paint.px(12), width, line);
        paint.line(name, Size::Caption, BLACK, under, Align::Middle);
        let whole = Rect::new(left, button.y, width, under.bottom() - button.y);
        paint.answer(whole, *action);
    }
}

/// The list of the chapters, at the one that is heard.
fn chapters(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, listening: &Listening) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    status::line(paint, scene.now, words);
    back(paint, words.back);
    let (side, height) = (paint.px(SIDE), paint.px(CHAPTER));
    let bottom = super::parts::bottom(paint);
    let mut top = paint.px(HEAD);
    let seen = ((bottom - top) / height).max(1) as usize;
    let here = listening.chapter();
    let all = listening.book.book.chapters();
    scene.list.open_at(here / seen);
    scene.list.cut(all.len(), seen);
    let first = scene.list.at * seen;
    for (at, it) in all.iter().enumerate().skip(first).take(seen) {
        let row = Rect::new(0, top, screen.width, height);
        let (shade, faded) = if at == here {
            let around = Rect::new(side / 2, top, screen.width - side, height);
            paint.canvas.round(around, height / 2, BLACK);
            (WHITE, WHITE)
        } else {
            paint.rule(Rect::new(0, row.bottom(), row.width, 0));
            (BLACK, FADED)
        };
        let length = words.clock(it.length);
        let width = paint.width(&length, Size::Body);
        let right = screen.width - side - width;
        let place = Rect::new(right, top, width, height);
        paint.middle_line(&length, Size::Body, faded, place);
        let place = Rect::new(side, top, right - side - paint.px(30), height);
        let name = chapter(&listening.book, at, words);
        paint.middle_line(&name, Size::Body, shade, place);
        paint.answer(row, Action::Audio(Asked::Chapter(at)));
        top = row.bottom();
    }
    pages(paint, bottom, *scene.list, words);
}

/// When the sound is to stop by itself, on a card over the player.
pub fn timer(paint: &mut Painter<'_, Action>, words: &Words, until: Option<Until>) {
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Dismiss);
    let (padding, gap, button) = (paint.px(56), paint.px(BETWEEN), paint.px(BUTTON));
    // What closes it is set apart.
    let apart = paint.px(48);
    let width = screen.width - 2 * paint.px(168);
    let height = 2 * padding + 6 * button + 4 * gap + apart;
    let place = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    paint.card(place);
    paint.answer(place, Action::Nothing);
    let inside = width - 2 * padding;
    let head = Rect::new(place.x + padding, place.y + padding, inside, button);
    let icon = paint.px(ICON);
    paint.icon("moon", icon, BLACK, Rect::new(head.x, head.y, icon, button));
    let left = head.x + icon + paint.px(24);
    let title = Rect::new(left, head.y, head.right() - left, button);
    paint.middle_line(words.timer, Size::Heading, BLACK, title);

    let line = paint.look(Size::Body, BLACK).line;
    let mut choice = |place: Rect, label: &str, is_on: bool, action| {
        paint.frame(place, is_on);
        let shade = if is_on { WHITE } else { BLACK };
        let middle = Rect::new(place.x, place.y + (button - line) / 2, place.width, line);
        paint.line(label, Size::Body, shade, middle, Align::Middle);
        paint.answer(place, action);
    };
    let half = (inside - gap) / 2;
    let mut place = Rect::new(head.x, head.bottom() + gap, half, button);
    for it in CHOICES {
        let label = match it {
            Until::After(time) => words.duration(time.as_secs() / 60),
            Until::Chapter => words.end_of_chapter.to_owned(),
        };
        if it == Until::Chapter {
            place = Rect::new(head.x, place.y, inside, button);
        }
        let action = Action::Audio(Asked::Until(Some(it)));
        choice(place, &label, until == Some(it), action);
        if place.right() >= head.right() - 1 {
            place = Rect::new(head.x, place.bottom() + gap, half, button);
        } else {
            place.x = head.right() - half;
        }
    }
    place.width = inside;
    let off = Action::Audio(Asked::Until(None));
    choice(place, words.timer_off, until.is_none(), off);
    place.y = place.bottom() + apart;
    choice(place, words.close, false, Action::Dismiss);
}
