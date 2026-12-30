//! The downloads: those that are to come, in their order, then those that are whole by
//! their series, and the books of the one that is open.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::copies::{Copy, Downloaded};
use bathynomos_reader_core::shelf::{Book, Cover, Key};
use bathynomos_reader_core::state::State;

use super::Scene;
use super::parts::{
    Answer, alone, copied, cover_of, entry, foot, head, label, pages, tabs, title_of,
};
use crate::action::{Action, Queued, Sort, Tab};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::status;
use crate::words::Words;

/// How many books of a series are on the screen.
const SEEN: usize = 6;
/// The same of the books to come, and of the series.
const ROWS: usize = 4;
const SERIES: usize = 6;
/// From one to the next.
const ROW: i32 = 136;
/// The tops of what is on the page: its title, its sorts, the book under way, those
/// that come next, and the series.
const TITLE: i32 = 250;
const SORTS: i32 = 354;
const UNDER_WAY: i32 = 482;
const NEXT: i32 = 738;
const ALL_SERIES: i32 = 474;
/// The covers of a row, and of the book under way.
const COVER: (i32, i32) = (72, 100);
const LARGE: (i32, i32) = (110, 158);
/// What can be done with a book, one under the other.
const CHOICE: i32 = 124;

impl Sort {
    /// What the page opens on.
    pub fn first(state: &State) -> Self {
        if state.queue().is_empty() && failed(state).next().is_none() {
            Self::Whole
        } else {
            Self::Awaited
        }
    }
}

/// Those that the server did not give: the queue does not hold them any more.
fn failed(state: &State) -> impl Iterator<Item = &Book> {
    let all = state.downloads().books().iter().map(|it| &it.book);
    all.filter(|book| state.copy(&book.key) == Some(Copy::Failed))
}

/// What the reader looks at among the downloads.
#[derive(Debug, Default)]
pub struct Queue {
    pub sort: Sort,
    /// The book whose card is open.
    pub card: Option<Key>,
    /// Those that the page shows: they may have changed since when it is touched.
    seen: Vec<Key>,
}

impl Queue {
    pub fn seen(&self, at: usize) -> Option<Key> {
        self.seen.get(at).cloned()
    }

    /// Tells the place of a book that is now seen.
    fn show(&mut self, book: &Key) -> usize {
        self.seen.push(book.clone());
        self.seen.len() - 1
    }
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    scene.queue.seen.clear();
    if let Some(title) = scene.state.downloads().open_series() {
        return series(paint, scene, title);
    }
    let (state, words) = (scene.state, scene.words);
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    paint.pill(
        (paint.px(SIDE), paint.px(status::BUTTONS)),
        icon_and("caret-left", words.back),
        Action::Tab(Tab::Library),
    );
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let (title, body) = (
        paint.look(Size::Title, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let place = Rect::new(side, paint.px(TITLE), width, title);
    paint.line(words.downloads, Size::Title, BLACK, place, Align::Left);
    let free = Rect::new(side, place.y + (title - body) / 2, width, body);
    let text = words.free(state.free_space());
    paint.line(&text, Size::Body, FADED, free, Align::Right);
    let mut left = side;
    for (name, sort) in [
        (words.to_download, Sort::Awaited),
        (words.whole_downloads, Sort::Whole),
    ] {
        let pill = label(name, scene.queue.sort == sort);
        let action = Action::Queue(Queued::Show(sort));
        let place = (left, paint.px(SORTS));
        left = paint.pill(place, pill, action).right() + paint.px(12);
    }
    match scene.queue.sort {
        Sort::Awaited => awaited(paint, scene),
        Sort::Whole => whole(paint, scene),
    }
}

fn icon_and<'a>(icon: &'a str, label: &'a str) -> Pill<'a> {
    Pill {
        icon: Some(icon),
        label: Some(label),
        ..Pill::default()
    }
}

fn is_paused(state: &State, book: &Book) -> bool {
    matches!(state.copy(&book.key), Some(Copy::Paused(..)))
}

/// How far the copy of a book is.
fn told(state: &State, book: &Book, words: &Words) -> String {
    match state.copy(&book.key) {
        Some(Copy::Paused(there, pages)) if there > 0 && pages > 0 => {
            format!("{}, {}", words.paused, words.pages_among(there, pages))
        }
        Some(Copy::Paused(..)) => words.paused.to_owned(),
        Some(Copy::Part(there, pages)) if !book.is_novel && pages > 0 => {
            words.pages_among(there, pages)
        }
        Some(Copy::Part(..)) => words.under_way_now.to_owned(),
        _ => copied(state, book, words).unwrap_or_default(),
    }
}

fn awaited(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (state, words) = (scene.state, scene.words);
    let queue = state.queue();
    let is_part = |it: &&Downloaded| matches!(state.copy(&it.book.key), Some(Copy::Part(..)));
    let is_going = |it: &&Downloaded| !is_paused(state, &it.book);
    let current = queue.iter().position(is_part);
    let current = current.or_else(|| queue.iter().position(is_going));
    let failed: Vec<&Book> = failed(state).collect();
    if queue.is_empty() && failed.is_empty() {
        return alone(paint, words.nothing_to_download);
    }
    let is_all_paused = current.is_none();
    let (name, sign) = if is_all_paused {
        (words.go_on_with_all, "play")
    } else {
        (words.pause_all, "pause")
    };
    if !queue.is_empty() {
        let pill = icon_and(sign, name);
        let left = paint.canvas.bounds().right() - paint.px(SIDE) - paint.pill_width(pill);
        let action = Action::Queue(Queued::PauseAll(!is_all_paused));
        paint.pill((left, paint.px(status::BUTTONS)), pill, action);
    }
    let current = current.unwrap_or(0);
    if let Some(download) = queue.get(current) {
        under_way(paint, scene, &download.book);
    }
    let after = queue.iter().enumerate().filter(|(at, _)| *at != current);
    let rows: Vec<&Book> = after.map(|(_, it)| &it.book).chain(failed).collect();
    if !rows.is_empty() {
        heading(paint, words.comes_next, NEXT);
    }
    scene.list.cut(rows.len(), ROWS);
    let seen = rows.iter().skip(scene.list.at * ROWS).take(ROWS);
    for (at, book) in seen.enumerate() {
        let top = paint.px(NEXT + 52 + ROW * at as i32);
        let place = scene.queue.show(&book.key);
        let right = paint.canvas.bounds().right() - paint.px(SIDE);
        if state.copy(&book.key) == Some(Copy::Failed) {
            row(paint, scene, (top, right), book, Queued::Series(place));
            continue;
        }
        let up = right - paint.px(2 * BUTTON + 12);
        row(paint, scene, (top, up), book, Queued::Card(place));
        let middle = top + paint.px(24);
        // Each server has an order of its own.
        let at = queue.iter().position(|it| it.book.key == book.key);
        let before = at.and_then(|at| queue.get(at.checked_sub(1)?));
        let is_movable = before.is_some_and(|it| it.book.key.shelf == book.key.shelf);
        let pill = Pill {
            is_off: !is_movable,
            ..icon_only("arrow-fat-up")
        };
        paint.pill((up, middle), pill, Action::Queue(Queued::Up(place)));
        pause(
            paint,
            scene,
            (right - paint.px(BUTTON), middle),
            book,
            place,
        );
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
    card(paint, scene, &queue);
}

fn heading(paint: &mut Painter<'_, Action>, text: &str, top: i32) {
    let line = paint.look(Size::Heading, BLACK).line;
    let width = paint.canvas.bounds().width;
    let place = Rect::new(paint.px(SIDE), paint.px(top), width, line);
    paint.line(text, Size::Heading, BLACK, place, Align::Left);
}

/// Has a book wait, or go on.
fn pause(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    place: (i32, i32),
    book: &Book,
    at: usize,
) {
    let is_paused = is_paused(scene.state, book);
    let sign = if is_paused { "play" } else { "pause" };
    let action = Action::Queue(Queued::Pause(at, !is_paused));
    paint.pill(place, icon_only(sign), action);
}

fn under_way(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, book: &Book) {
    let (state, words) = (scene.state, scene.words);
    let copy = state.copy(&book.key);
    let title = match copy {
        Some(Copy::Paused(..)) => words.paused,
        Some(Copy::Part(..)) => words.under_way_now,
        _ => words.waiting,
    };
    heading(paint, title, UNDER_WAY);
    let side = paint.px(SIDE);
    let right = paint.canvas.bounds().right() - side;
    if let Some(minutes) = scene.left.all {
        let (heading, line) = (
            paint.look(Size::Heading, BLACK).line,
            paint.look(Size::Caption, FADED).line,
        );
        let top = paint.px(UNDER_WAY) + (heading - line) / 2;
        let row = Rect::new(side, top, right - side, line);
        let time = words.about_time_left(minutes);
        paint.line(&time, Size::Caption, FADED, row, Align::Right);
    }
    let top = paint.px(UNDER_WAY + 74);
    let cover = Rect::new(side, top, paint.px(LARGE.0), paint.px(LARGE.1));
    let subject = Cover::Book(book.key.id.clone());
    let seen = cover_of(scene, &book.key, subject, cover);
    paint.cover(cover, &seen);
    let left = cover.right() + paint.px(32);
    let button = right - paint.px(BUTTON);
    let width = button - paint.px(32) - left;
    let mut told = told(state, book, words);
    if let Some(minutes) = scene
        .left
        .book
        .filter(|_| matches!(copy, Some(Copy::Part(..))))
    {
        told = format!("{told}, {}", words.time_left(minutes));
    }
    let place = (left, top + paint.px(6), width);
    two_lines(paint, place, &title_of(book, words), &told);
    let share = match copy {
        Some(Copy::Part(there, pages) | Copy::Paused(there, pages)) if pages > 0 => {
            there as f64 / pages as f64
        }
        _ => 0.0,
    };
    paint.bar((left, top + paint.px(126)), width, share);
    let at = scene.queue.show(&book.key);
    let whole = Rect::new(side, top, button - side, cover.height);
    paint.answer(whole, Action::Queue(Queued::Card(at)));
    pause(paint, scene, (button, top + paint.px(50)), book, at);
}

/// The title of a book, and how far its copy is.
fn lines(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    (left, top, width): (i32, i32, i32),
    book: &Book,
) {
    let words = scene.words;
    let text = told(scene.state, book, words);
    two_lines(paint, (left, top, width), &title_of(book, words), &text);
}

fn two_lines(
    paint: &mut Painter<'_, Action>,
    (left, top, width): (i32, i32, i32),
    title: &str,
    detail: &str,
) {
    let (body, caption) = (
        paint.look(Size::Body, BLACK).line,
        paint.look(Size::Caption, FADED).line,
    );
    let place = Rect::new(left, top, width, body);
    paint.line(title, Size::Body, BLACK, place, Align::Left);
    let place = Rect::new(left, place.bottom() + paint.px(2), width, caption);
    paint.line(detail, Size::Caption, FADED, place, Align::Left);
}

/// A book that is to come, up to the buttons at its right.
fn row(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (top, right): (i32, i32),
    book: &Book,
    action: Queued,
) {
    let cover = Cover::Book(book.key.id.clone());
    let text = small_cover(paint, scene, top, (&book.key, cover));
    let width = right - paint.px(24) - text;
    lines(paint, scene, (text, top + paint.px(22), width), book);
    let side = paint.px(SIDE);
    let place = Rect::new(side, top, right - side, paint.px(ROW));
    paint.answer(place, Action::Queue(action));
}

/// That of a row, over the line that ends it. Tells where its text starts.
fn small_cover(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    top: i32,
    (key, cover): (&Key, Cover),
) -> i32 {
    let side = paint.px(SIDE);
    let size = (paint.px(COVER.0), paint.px(COVER.1));
    let place = Rect::new(side, top + paint.px(20), size.0, size.1);
    let seen = cover_of(scene, key, cover, place);
    paint.cover(place, &seen);
    let width = paint.canvas.bounds().width - 2 * side;
    paint.rule(Rect::new(side, top + paint.px(ROW), width, 0));
    place.right() + paint.px(28)
}

/// What can be done with a book that is to come.
fn card(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, queue: &[&Downloaded]) {
    let words = scene.words;
    let card = scene.queue.card.as_ref();
    let Some(download) = queue.iter().find(|it| Some(&it.book.key) == card) else {
        return;
    };
    let book = &download.book;
    let at = scene.queue.show(&book.key);
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Dismiss);
    let (width, height) = (paint.px(900), paint.px(170 + 3 * CHOICE + 18));
    let place = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    paint.card(place);
    paint.answer(place, Action::Nothing);
    let inside = paint.px(48);
    let size = (paint.px(COVER.0), paint.px(COVER.1));
    let cover = Rect::new(place.x + inside, place.y + paint.px(44), size.0, size.1);
    let subject = Cover::Book(book.key.id.clone());
    let seen = cover_of(scene, &book.key, subject, cover);
    paint.cover(cover, &seen);
    let left = cover.right() + paint.px(28);
    let room = place.right() - inside - left;
    lines(paint, scene, (left, cover.y + paint.px(2), room), book);
    let is_paused = is_paused(scene.state, book);
    let pause = if is_paused {
        ("play", words.go_on)
    } else {
        ("pause", words.pause)
    };
    for (line, ((sign, name), action)) in [
        (("arrow-fat-line-up", words.do_first), Queued::First(at)),
        (pause, Queued::Pause(at, !is_paused)),
        (("trash", words.give_up), Queued::GiveUp(at)),
    ]
    .into_iter()
    .enumerate()
    {
        let top = place.y + paint.px(170 + CHOICE * line as i32);
        let row = Rect::new(place.x + inside, top, width - 2 * inside, paint.px(CHOICE));
        paint.rule(Rect::new(row.x, row.y, row.width, 0));
        paint.labelled(sign, name, row);
        let whole = Rect::new(place.x, top, width, row.height);
        paint.answer(whole, Action::Queue(action));
    }
}

/// The series that have a book on the device.
fn whole(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (state, words) = (scene.state, scene.words);
    let downloads = state.downloads();
    let is_whole = |it: &&Downloaded| state.copy(&it.book.key) == Some(Copy::Whole);
    let lines = downloads.shelf().lines_of(None);
    let there = lines.iter().filter_map(|line| {
        let books: Vec<_> = downloads.of(line).into_iter().filter(is_whole).collect();
        Some((books.first().copied()?, books))
    });
    let there: Vec<_> = there.collect();
    if there.is_empty() {
        return alone(paint, words.nothing_downloaded);
    }
    scene.list.cut(there.len(), SERIES);
    let right = paint.canvas.bounds().right() - paint.px(SIDE);
    let open = label(words.open, false);
    let button = right - paint.pill_width(open);
    let seen = there.iter().skip(scene.list.at * SERIES).take(SERIES);
    for (at, (first, books)) in seen.enumerate() {
        let book = &first.book;
        let action = Action::Queue(Queued::Open(scene.queue.show(&book.key)));
        let top = paint.px(ALL_SERIES + ROW * at as i32);
        let cover = Cover::Series(book.series.id.clone());
        let left = small_cover(paint, scene, top, (&book.series, cover));
        let count = if books.iter().all(|it| it.book.is_novel) {
            words.books(books.len())
        } else {
            words.volumes(books.len())
        };
        let size: u64 = books.iter().filter_map(|it| it.size).sum();
        let detail = format!("{count}, {}", words.size_of(size));
        let place = (left, top + paint.px(22), button - paint.px(24) - left);
        two_lines(paint, place, &book.series_title, &detail);
        paint.pill((button, top + paint.px(24)), open, action);
        let whole = Rect::new(paint.px(SIDE), top, button - paint.px(SIDE), paint.px(ROW));
        paint.answer(whole, action);
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
}

/// The books of a series that was opened.
fn series(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, title: &str) {
    let (state, words) = (scene.state, scene.words);
    let downloads = state.downloads();
    let mut top = head(paint, scene, title);
    let lines = downloads.shelf().lines();
    scene.list.cut(lines.len(), SEEN);
    let books = lines.iter().flat_map(|line| downloads.of(line));
    for download in books.skip(scene.list.at * SEEN).take(SEEN) {
        let book = &download.book;
        let place = scene.queue.show(&book.key);
        let answer = if state.copy(&book.key) == Some(Copy::Whole) {
            words.remove
        } else {
            words.cancel
        };
        let name = words.volume(&book.name);
        let detail = copied(state, book, words).unwrap_or_default();
        let bottom = entry(
            paint,
            top,
            (&name, &detail),
            (Answer::Button(answer), Action::Queue(Queued::Remove(place))),
        );
        // All the rest of the line opens the book.
        let side = paint.px(SIDE);
        let pill = paint.pill_width(label(answer, false));
        let width = paint.canvas.bounds().width - 2 * side - pill;
        let rest = Rect::new(side, top, width, bottom - top);
        paint.answer(rest, Action::Queue(Queued::Open(place)));
        top = bottom;
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
    tabs(paint, scene);
}
