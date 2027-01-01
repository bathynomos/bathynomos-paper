//! The audiobooks and the music of the device and of the servers, and the player of what is listened to.

use std::sync::Arc;
use std::time::Duration;

use bathynomos_audio_core::book::Book;
use bathynomos_audio_core::downloads::Progress;
use bathynomos_audio_core::timer::{CHOICES, Until};
use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;

use super::Scene;
use super::parts::{
    COLUMNS, LINE, alone, back, beside_cloud, card_place, cloud, done, foot, label, line, pages,
    progress, range, tabs, titled,
};
use super::ways::{self, Of};
use crate::action::{Action, Ask, Audio as Asked, Radio};
use crate::audio::{Audio, Here, Kind, Listening, Over, Record};
use crate::library::{Look, Order, Shown, initial_of_author, initial_of_title};
use crate::paint::{BAR, BETWEEN, BUTTON, FADED, ICON, Painter, Pill, SIDE, Size, icon_only};
use crate::player::State;
use crate::status;
use crate::words::Words;

/// From a cover to what is under it, and to the next row.
const UNDER: i32 = 12;
const ROW: i32 = 56;

/// The title of an empty page.
const NOTHING: i32 = 660;

/// The page of a book, and its chapters.
const PAGE: i32 = 252;
const LIST: i32 = 660;

/// The player: the cover, what is heard, the bar, and the buttons.
const COVER: (i32, i32) = (250, 560);
const TITLE: i32 = 846;
const PLACE: i32 = 1044;
const TURNS: i32 = 1160;
const TURN: i32 = 148;
const STEP: i32 = 110;
const OTHERS: i32 = 1406;

/// The height of a chapter in their list.
const CHAPTER: i32 = 92;
/// The width of its number.
const NUMBER: i32 = 76;
/// Where that list starts.
const HEAD: i32 = status::BUTTONS + BUTTON + 24;

/// What is open of them.
pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    match (scene.audio.over, &scene.audio.listening) {
        (Some(Over::Player), Some(listening)) => player(paint, scene, listening),
        (Some(Over::Chapters), Some(listening)) => chapters(paint, scene, listening),
        _ => match scene.audio.page() {
            Some((at, record)) => page(paint, scene, at, &record),
            None => match scene.audio.searched() {
                Some(text) => found(paint, scene, text),
                None => records(paint, scene),
            },
        },
    }
}

/// The cover of a record. Tells where it is.
pub fn cover_of(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    place: Rect,
    record: &Arc<Record>,
) -> Rect {
    let icon = match record.kind {
        Kind::Audiobook => "book-open",
        Kind::Music => "music-notes",
    };
    let seen = scene.audio.cover(record, place.width as u32);
    paint.cover_or(place, &seen, icon)
}

/// Those of the kind that is seen, by their covers or in a list.
fn records(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (words, browse, kind) = (scene.words, scene.audio.browse(), scene.audio.kind);
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    let mut left = paint.px(SIDE);
    for (name, it) in [
        (words.audiobooks, Kind::Audiobook),
        (words.music, Kind::Music),
    ] {
        let place = (left, paint.px(status::BUTTONS));
        let pill = paint.pill(
            place,
            label(name, it == kind),
            Action::Audio(Asked::Kind(it)),
        );
        left = pill.right() + paint.px(12);
    }
    let right = paint.canvas.bounds().right() - paint.px(SIDE);
    for (at, icon, action) in [
        (1, "download-simple", Action::Downloads),
        (2, "magnifying-glass", Action::Audio(Asked::Search)),
    ] {
        let left = right - at * paint.px(BUTTON + 12) + paint.px(12);
        let place = (left, paint.px(status::BUTTONS));
        paint.pill(place, icon_only(icon), action);
    }
    let all = scene.audio.shown();
    let of = (browse, Of::Audio(kind));
    let room = ways::draw(paint, of, scene.audio.servers.are_any(), words);
    if kind == Kind::Music {
        let pill = Pill {
            icon: Some("shuffle"),
            is_off: all.is_empty(),
            ..label(words.shuffle, false)
        };
        paint.pill(room, pill, Action::Audio(Asked::Shuffle));
    }
    if scene.audio.is_looking() {
        alone(paint, words.loading);
    } else if scene.audio.is_empty() {
        nothing(paint, scene);
    } else if all.is_empty() && browse.shown == Shown::All {
        alone(paint, words.nothing_on_device);
    } else if all.is_empty() {
        alone(paint, words.nothing_matches);
    }
    let initials: Vec<char> = match browse.order {
        Order::Authors => {
            let names = all.iter().map(|(_, it)| &it.author);
            names.map(|it| initial_of_author(it)).collect()
        }
        Order::Titles => {
            let titles = all.iter().map(|(_, it)| &it.title);
            titles.map(|it| initial_of_title(it)).collect()
        }
        Order::Added | Order::Read => Vec::new(),
    };
    let seen = match browse.look {
        Look::Covers => {
            let top = paint.px(ways::COVERS);
            let seen = seen_from(paint, top);
            ways::go_to_letter(scene, &initials, seen);
            covers(paint, scene, &all, top);
            seen
        }
        Look::List => {
            let top = paint.px(ways::LIST);
            let seen = ((foot(paint) - top) / paint.px(LINE)).max(1) as usize;
            ways::go_to_letter(scene, &initials, seen);
            lines(paint, scene, &all, (top, seen));
            seen
        }
    };
    ways::turns(paint, scene, &initials, seen);
    ways::card(paint, of, &initials, words);
}

/// There is none of the kind that is seen yet: what there is to do about it.
fn nothing(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let servers = &scene.audio.servers;
    if scene.audio.has_servers() && (servers.is_lacking || scene.audio.is_away) {
        return alone(paint, words.server_silent);
    }
    let is_music = scene.audio.kind == Kind::Music;
    let link = label(words.link_a_server, true);
    let (title, lines, button) = match (is_music, scene.audio.has_servers()) {
        (true, false) => (
            words.no_music,
            &[words.link_jellyfin, words.or_copy_music][..],
            Some(link),
        ),
        (true, true) => (words.no_music, &[words.how_to_hear][..], None),
        (false, false) => (
            words.no_audiobook,
            &[words.link_audiobookshelf, words.or_copy_audiobooks][..],
            Some(link),
        ),
        (false, true) => (words.no_audiobook, &[words.how_to_listen][..], None),
    };
    let screen = paint.canvas.bounds();
    let (heading, body) = (
        paint.look(Size::Heading, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let row = Rect::new(0, paint.px(NOTHING), screen.width, heading);
    paint.line(title, Size::Heading, BLACK, row, Align::Middle);
    let mut row = Rect::new(0, row.bottom() + paint.px(20), screen.width, body);
    for line in lines {
        paint.line(line, Size::Body, FADED, row, Align::Middle);
        row.y += body;
    }
    if let Some(button) = button {
        let left = (screen.width - paint.pill_width(button)) / 2;
        let place = (left, row.y + paint.px(40));
        paint.pill(place, button, Action::Audio(Asked::Link));
    }
}

/// What was looked for among those of the kind that is seen.
fn found(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, text: &str) {
    status::line(paint, scene.now, scene.words);
    tabs(paint, scene);
    let top = back(paint, scene.words) + paint.px(36);
    let top = titled(paint, top, &scene.words.quoted(text));
    let all = scene.audio.shown();
    if all.is_empty() {
        alone(paint, scene.words.nothing_matches);
    }
    covers(paint, scene, &all, top);
    pages(paint, foot(paint), *scene.list, scene.words);
}

/// From a row of covers to the next one.
fn step(paint: &mut Painter<'_, Action>) -> i32 {
    let line = paint.look(Size::Caption, BLACK).line;
    card_place(paint, 0, 0).width + paint.px(UNDER) + 2 * line + paint.px(ROW)
}

/// How many covers fit from this height down.
fn seen_from(paint: &mut Painter<'_, Action>, top: i32) -> usize {
    let rows = ((foot(paint) - top) / step(paint)).max(1);
    rows as usize * COLUMNS
}

fn covers(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    books: &[(usize, Arc<Record>)],
    top: i32,
) {
    let line = paint.look(Size::Caption, BLACK).line;
    let square = card_place(paint, 0, top).width;
    let (step, seen) = (step(paint), seen_from(paint, top));
    scene.list.cut(books.len(), seen);
    let first = scene.list.at * seen;
    for (place, (at, book)) in books.iter().skip(first).take(seen).enumerate() {
        let top = top + (place / COLUMNS) as i32 * step;
        let left = card_place(paint, place % COLUMNS, top).x;
        let cover = Rect::new(left, top, square, square);
        let seen = cover_of(paint, scene, cover, book);
        let is_here = scene.audio.here(book) == Here::Whole;
        if !is_here {
            cloud(paint, seen);
        }
        match scene.audio.heard(book) {
            Some(1.0) => done(paint, seen),
            Some(share) if is_here => progress(paint, seen, share),
            Some(share) => progress(paint, beside_cloud(paint, seen), share),
            None => {}
        }
        let title = Rect::new(left, cover.bottom() + paint.px(UNDER), square, line);
        paint.line(&book.title, Size::Caption, BLACK, title, Align::Left);
        let author = Rect::new(left, title.bottom(), square, line);
        paint.line(&book.author, Size::Caption, FADED, author, Align::Left);
        let whole = Rect::new(left, top, square, author.bottom() - top);
        paint.answer(whole, Action::Audio(Asked::Page(*at)));
    }
}

fn lines(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    books: &[(usize, Arc<Record>)],
    (top, seen): (i32, usize),
) {
    let words = scene.words;
    scene.list.cut(books.len(), seen);
    let first = scene.list.at * seen;
    for (place, (at, book)) in books.iter().skip(first).take(seen).enumerate() {
        let heard = scene.audio.heard(book).map(|share| match share {
            1.0 => words.finished.to_owned(),
            _ => words.percent((share * 100.0) as u8),
        });
        let told = [Some(book.author.clone()), heard];
        let told: Vec<_> = told
            .into_iter()
            .flatten()
            .filter(|it| !it.is_empty())
            .collect();
        let top = top + paint.px(LINE * place as i32);
        let is_here = scene.audio.here(book) == Here::Whole;
        let told = (&*book.title, &*told.join(" · "), is_here);
        line(paint, top, told, Action::Audio(Asked::Page(*at)));
    }
}

/// An audiobook with how much of it was heard, or an album, then its chapters or its
/// songs.
fn page(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, at: usize, book: &Arc<Record>) {
    let words = scene.words;
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    back(paint, words);
    let is_music = book.kind == Kind::Music;
    if book.songs().next().is_some() {
        let copied = scene.audio.copied(book);
        let (icon, name) = match copied {
            None => ("download-simple", words.download),
            Some(Progress::Done) => ("trash", words.remove_download),
            Some(_) => ("trash", words.cancel_download),
        };
        let action = match copied {
            None => Action::Audio(Asked::Copy),
            Some(Progress::Done) => Action::Ask(Ask::Copies),
            Some(_) => Action::Audio(Asked::NoCopy),
        };
        let pill = Pill {
            icon: Some(icon),
            ..label(name, false)
        };
        let left = paint.canvas.bounds().right() - paint.px(SIDE) - paint.pill_width(pill);
        paint.pill((left, paint.px(status::BUTTONS)), pill, action);
    }
    let (side, top) = (paint.px(SIDE), paint.px(PAGE));
    let square = paint.px(super::parts::COVER.0);
    let cover = Rect::new(side, top, square, square);
    cover_of(paint, scene, cover, book);

    let left = cover.right() + paint.px(48);
    let width = paint.canvas.bounds().width - side - left;
    let (title, body, caption) = (
        paint.look(Size::Title, BLACK).line,
        paint.look(Size::Body, BLACK).line,
        paint.look(Size::Caption, BLACK).line,
    );
    let row = Rect::new(left, top - paint.px(6), width, 2 * title);
    let used = paint.text(&book.title, Size::Title, BLACK, row);
    let row = Rect::new(left, row.y + used, width, body);
    paint.line(&book.author, Size::Body, FADED, row, Align::Left);
    let (heard, place) = (scene.audio.heard(book), scene.audio.place_in(book));
    let minutes = |time: Duration| time.as_secs().div_ceil(60);
    let mut under = row.bottom() + paint.px(10);
    if let Some(share) = heard {
        paint.bar((left, under), width, share);
        under += paint.px(BAR + 6);
    }
    let told = match (heard, place) {
        (Some(share), Some((_, left))) => {
            let share = words.percent((share * 100.0) as u8);
            format!("{share}, {}", words.time_left(minutes(left)))
        }
        (Some(_), None) => words.finished.to_owned(),
        (None, _) => {
            let length = words.duration(minutes(book.book.length()));
            if is_music {
                format!("{}, {length}", words.songs(book.sounds.len()))
            } else {
                length
            }
        }
    };
    let row = Rect::new(left, under, width, caption);
    paint.line(&told, Size::Caption, FADED, row, Align::Left);

    let is_heard = heard == Some(1.0);
    let whole = if is_music {
        Asked::Album
    } else {
        Asked::Book(at)
    };
    let (icon, name, action) = match heard {
        _ if scene.audio.plays(book) => ("pause", words.pause, Asked::Turn),
        Some(share) if share < 1.0 => ("play", words.go_on, whole),
        _ if is_music && scene.audio.is_paused(book) => ("play", words.go_on, whole),
        _ => ("play", words.listen, whole),
    };
    let play = Pill {
        icon: Some(icon),
        ..label(name, true)
    };
    let top = paint.px(LIST - 36 - BUTTON);
    let play = paint.pill((left, top), play, Action::Audio(action));
    let (other, action) = if is_music {
        let shuffle = Pill {
            icon: Some("shuffle"),
            ..label(words.shuffle, false)
        };
        (shuffle, Asked::Shuffle)
    } else if is_heard {
        (label(words.mark_unread, false), Asked::Mark(false))
    } else {
        (label(words.mark_read, false), Asked::Mark(true))
    };
    let beside = (play.right() + paint.px(16), top);
    paint.pill(beside, other, Action::Audio(action));

    let here = if is_music {
        scene.audio.song_of(book)
    } else {
        let place = place.filter(|_| heard.is_some());
        place.map(|(chapter, _)| chapter)
    };
    let top = paint.px(LIST);
    paint.rule(Rect::new(
        side,
        top,
        paint.canvas.bounds().width - 2 * side,
        0,
    ));
    all_chapters(
        paint,
        scene,
        (&book.book, Some(book)),
        (top, foot(paint)),
        here,
        Asked::From,
    );
}

/// What a chapter is called.
pub fn chapter(book: &Book, at: usize, words: &Words) -> String {
    let told = book.chapters().get(at);
    let title = told.and_then(|it| it.title.clone());
    title.unwrap_or_else(|| words.chapter(at + 1))
}

/// What is heard, under the name of its chapter: a song also tells whose it is.
pub fn source(listening: &Listening) -> String {
    let record = &listening.now().0;
    if record.kind == Kind::Audiobook || record.author.is_empty() {
        return record.title.clone();
    }
    format!("{} · {}", record.author, record.title)
}

/// Why there is no sound, if it is not that the reader stopped it.
pub fn trouble(state: State, words: &Words) -> Option<&'static str> {
    match state {
        State::Unreadable => Some(words.unreadable_sound),
        State::Unsupported => Some(words.unsupported_sound),
        State::Unanswered => Some(words.server_silent),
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
    back(paint, words);
    let record = &listening.now().0;
    let cover = Rect::new(
        (screen.width - paint.px(COVER.1)) / 2,
        paint.px(COVER.0),
        paint.px(COVER.1),
        paint.px(COVER.1),
    );
    cover_of(paint, scene, cover, record);
    let (side, told) = (paint.px(SIDE), listening.told());
    let title = paint.look(Size::Title, BLACK).line;
    let body = paint.look(Size::Body, BLACK).line;
    let row = Rect::new(side, paint.px(TITLE), screen.width - 2 * side, title);
    let name = chapter(&listening.book, listening.chapter(), words);
    paint.line(&name, Size::Title, BLACK, row, Align::Middle);
    let row = Rect::new(row.x, row.bottom() + paint.px(8), row.width, body);
    let under = trouble(told.state, words).map(str::to_owned);
    let under = under.unwrap_or_else(|| source(listening));
    paint.line(&under, Size::Body, FADED, row, Align::Middle);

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
        match listening.now().0.kind {
            Kind::Audiobook => words.chapters.to_owned(),
            Kind::Music => words.songs_heard.to_owned(),
        },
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
    status::line(paint, scene.now, scene.words);
    back(paint, scene.words);
    let between = (paint.px(HEAD), super::parts::bottom(paint));
    let here = Some(listening.chapter());
    let book = (&listening.book, None);
    all_chapters(paint, scene, book, between, here, Asked::Chapter);
}

/// Those of a book between these heights, over the buttons that go through them. How far
/// their copies are is told for those of a record.
fn all_chapters(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (book, record): (&Book, Option<&Record>),
    (mut top, bottom): (i32, i32),
    here: Option<usize>,
    choose: fn(usize) -> Asked,
) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    let (side, height) = (paint.px(SIDE), paint.px(CHAPTER));
    let seen = ((bottom - top) / height).max(1) as usize;
    let all = book.chapters();
    scene.list.open_at(here.unwrap_or(0) / seen);
    scene.list.cut(all.len(), seen);
    let first = scene.list.at * seen;
    for (at, it) in all.iter().enumerate().skip(first).take(seen) {
        let row = Rect::new(0, top, screen.width, height);
        let (shade, faded) = if Some(at) == here {
            let around = Rect::new(side / 2, top, screen.width - side, height);
            paint.canvas.round(around, height / 2, BLACK);
            (WHITE, WHITE)
        } else {
            paint.rule(Rect::new(side, row.bottom(), row.width - 2 * side, 0));
            (BLACK, FADED)
        };
        let sound = record.and_then(|record| record.sounds.get(it.file));
        let copy = sound.map(|it| scene.audio.copy_of(it));
        let mut right = screen.width - side;
        if let Some(copy) = copy {
            let cloud = paint.px(40);
            if copy != Some(Progress::Done) {
                let place = Rect::new(right - cloud, top, cloud, height);
                paint.icon("cloud", cloud, shade, place);
            }
            // Under one another, whether the cloud is there or not.
            right -= cloud + paint.px(24);
        }
        let told = match copy.flatten() {
            Some(Progress::Copying(part)) => words.percent((part * 100.0) as u8),
            Some(Progress::Waiting | Progress::WaitingForWifi) => words.waiting.to_owned(),
            Some(Progress::NoRoom) => words.no_room.to_owned(),
            Some(Progress::Refused | Progress::Gone | Progress::Failed) => {
                words.copy_failed.to_owned()
            }
            Some(Progress::Done) | None => words.clock(it.length),
        };
        let width = paint.width(&told, Size::Caption);
        right -= width;
        let place = Rect::new(right, top, width, height);
        paint.middle_line(&told, Size::Caption, faded, place);
        let number = Rect::new(side, top, paint.px(NUMBER), height);
        paint.middle_line(&(at + 1).to_string(), Size::Body, faded, number);
        let left = number.right();
        let place = Rect::new(left, top, right - left - paint.px(30), height);
        let name = chapter(book, at, words);
        paint.middle_line(&name, Size::Body, shade, place);
        paint.answer(row, Action::Audio(choose(at)));
        top = row.bottom();
    }
    range(paint, scene, (bottom, bottom), all.len(), seen);
}

/// When the sound is to stop by itself, on a card over the player.
pub fn timer(paint: &mut Painter<'_, Action>, words: &Words, listening: Option<&Listening>) {
    let until = listening.and_then(Listening::until);
    let is_music = listening.is_some_and(|it| it.now().0.kind == Kind::Music);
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
            Until::Chapter if is_music => words.end_of_song.to_owned(),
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
