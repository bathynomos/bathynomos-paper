//! The downloads: the books and the albums that are to come, in their order, then those
//! that are whole, the books by their series, and the books of the one that is open.

use std::sync::Arc;

use bathynomos_audio_core::downloads::Progress;
use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::copies::{Copy, Downloaded};
use bathynomos_reader_core::shelf::{Book, Cover, Key};
use bathynomos_reader_core::state::State;

use super::parts::{
    Answer, alone, back_to, copied, cover_of, entry, foot, head, label, pages, tabs, title_of,
};
use super::{Scene, audio};
use crate::action::{Action, Queued, Sort, Tab};
use crate::audio::{Coming, Record};
use crate::library;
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
/// The covers of a row, and of what is under way. That of an album is as wide as high.
const COVER: (i32, i32) = (72, 100);
const LARGE: (i32, i32) = (110, 158);
/// What can be done with a book, one under the other.
const CHOICE: i32 = 124;

impl Sort {
    /// What the page opens on.
    pub fn first(state: &State, albums: &[Coming]) -> Self {
        let is_awaited = |it: &Coming| it.has_failed() || it.awaited().next().is_some();
        let are_whole = state.queue().is_empty() && failed(state).next().is_none();
        if are_whole && !albums.iter().any(is_awaited) {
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

/// One of the downloads, whatever is on the screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Book(Key),
    /// By the identifiers of its songs.
    Album(Vec<String>),
}

/// What the reader looks at among the downloads.
#[derive(Debug, Default)]
pub struct Queue {
    /// Whether the page is over the one that led to it.
    pub is_open: bool,
    pub sort: Sort,
    /// The one whose card is open.
    pub card: Option<Item>,
    /// Those that the page shows: they may have changed since when it is touched.
    seen: Vec<Item>,
}

impl Queue {
    pub fn seen(&self, at: usize) -> Option<Item> {
        self.seen.get(at).cloned()
    }

    /// Tells the place of one that is now seen.
    fn show(&mut self, item: Item) -> usize {
        self.seen.push(item);
        self.seen.len() - 1
    }
}

/// Whose cover it is.
enum Picture<'a> {
    Of(&'a Key, Cover),
    Album(&'a Arc<Record>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Standing {
    Copying,
    Waiting,
    Paused,
    Failed,
}

/// Something that is to come.
struct One<'a> {
    item: Item,
    picture: Picture<'a>,
    title: String,
    /// How far its copy is.
    told: String,
    standing: Standing,
    share: f64,
    /// Another of the same server comes before.
    is_movable: bool,
}

fn book_to_come<'a>(state: &State, book: &'a Book, is_movable: bool, words: &Words) -> One<'a> {
    let copy = state.copy(&book.key);
    let standing = match copy {
        Some(Copy::Part(..)) => Standing::Copying,
        Some(Copy::Paused(..)) => Standing::Paused,
        Some(Copy::Failed) => Standing::Failed,
        _ => Standing::Waiting,
    };
    let share = match copy {
        Some(Copy::Part(there, pages) | Copy::Paused(there, pages)) if pages > 0 => {
            there as f64 / pages as f64
        }
        _ => 0.0,
    };
    One {
        item: Item::Book(book.key.clone()),
        picture: Picture::Of(&book.key, Cover::Book(book.key.id.clone())),
        title: title_of(book, words),
        told: told(state, book, words),
        standing,
        share,
        is_movable,
    }
}

fn album_to_come<'a>(album: &'a Coming, is_movable: bool, is_away: bool, words: &Words) -> One<'a> {
    let there = album.there().count();
    let count = album.songs.len();
    let kind = album.record.kind;
    // From one song to the next, it does not wait.
    let goes_on = there > 0 && !is_movable && !is_away;
    let current = album.current().or(goes_on.then_some(there));
    let (standing, told) = if album.has_failed() {
        let lacks_room = album.songs.iter().any(|it| it.progress == Progress::NoRoom);
        let told = if lacks_room {
            words.no_room
        } else {
            words.copy_failed
        };
        (Standing::Failed, told.to_owned())
    } else if album.is_paused() {
        let told = if there == 0 {
            words.paused.to_owned()
        } else {
            format!(
                "{}, {}",
                words.paused,
                words.parts_among(kind, there, count)
            )
        };
        (Standing::Paused, told)
    } else if let Some(at) = current {
        (Standing::Copying, words.part_among(kind, at + 1, count))
    } else {
        (Standing::Waiting, words.waiting.to_owned())
    };
    One {
        item: Item::Album(album.ids()),
        picture: Picture::Album(&album.record),
        title: album.record.title.clone(),
        told,
        standing,
        share: album.share(),
        is_movable,
    }
}

/// The books, then the albums, each in the order in which its server gives them. Those
/// that did not come are the last ones.
fn all_to_come<'a>(scene: &Scene<'a>) -> Vec<One<'a>> {
    let (state, words) = (scene.state, scene.words);
    let queue = state.queue();
    let mut before = None;
    let mut all = Vec::new();
    for download in queue {
        let shelf = download.book.key.shelf;
        let is_movable = before.replace(shelf) == Some(shelf);
        all.push(book_to_come(state, &download.book, is_movable, words));
    }
    let mut before = None;
    for album in scene
        .albums
        .iter()
        .filter(|it| it.awaited().next().is_some())
    {
        let server = album.server();
        let is_movable = before.replace(server) == Some(server);
        all.push(album_to_come(album, is_movable, scene.audio.is_away, words));
    }
    all.extend(failed(state).map(|it| book_to_come(state, it, false, words)));
    let failed = scene.albums.iter().filter(|it| it.has_failed());
    all.extend(failed.map(|it| album_to_come(it, false, true, words)));
    all
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    scene.queue.seen.clear();
    if let Some(title) = scene.state.downloads().open_series()
        && !scene.queue.is_open
    {
        return series(paint, scene, title);
    }
    let (state, words) = (scene.state, scene.words);
    status::line(paint, scene.now, words);
    tabs(paint, scene);
    back_to(
        paint,
        words,
        if scene.queue.is_open {
            Action::Back
        } else {
            Action::Tab(Tab::Library)
        },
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
    let words = scene.words;
    let mut all = all_to_come(scene);
    if all.is_empty() {
        return alone(paint, words.nothing_to_download);
    }
    let is_awaited = |it: &&One<'_>| it.standing != Standing::Failed;
    let is_paused = |it: &One<'_>| it.standing == Standing::Paused;
    let mut current = None;
    if all.iter().any(|it| is_awaited(&it)) {
        let is_all_paused = all.iter().filter(is_awaited).all(is_paused);
        let (name, sign) = if is_all_paused {
            (words.go_on_with_all, "play")
        } else {
            (words.pause_all, "pause")
        };
        let pill = icon_and(sign, name);
        let left = paint.canvas.bounds().right() - paint.px(SIDE) - paint.pill_width(pill);
        let action = Action::Queue(Queued::PauseAll(!is_all_paused));
        paint.pill((left, paint.px(status::BUTTONS)), pill, action);
        let first = |standing| all.iter().position(|it| it.standing == standing);
        let at = first(Standing::Copying).or_else(|| first(Standing::Waiting));
        let one = all.remove(at.unwrap_or(0));
        under_way(paint, scene, &one);
        current = Some(one);
    }
    if !all.is_empty() {
        heading(paint, words.comes_next, NEXT);
    }
    scene.list.cut(all.len(), ROWS);
    let seen = all.iter().skip(scene.list.at * ROWS).take(ROWS);
    for (at, one) in seen.enumerate() {
        let top = paint.px(NEXT + 52 + ROW * at as i32);
        let place = scene.queue.show(one.item.clone());
        let right = paint.canvas.bounds().right() - paint.px(SIDE);
        if one.standing == Standing::Failed {
            row(paint, scene, (top, right), one, Queued::Series(place));
            continue;
        }
        let up = right - paint.px(2 * BUTTON + 12);
        row(paint, scene, (top, up), one, Queued::Card(place));
        let middle = top + paint.px(24);
        let pill = Pill {
            is_off: !one.is_movable,
            ..icon_only("arrow-fat-up")
        };
        paint.pill((up, middle), pill, Action::Queue(Queued::Up(place)));
        let button = (right - paint.px(BUTTON), middle);
        pause(paint, button, one.standing, place);
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
    card(paint, scene, current.iter().chain(&all));
}

fn heading(paint: &mut Painter<'_, Action>, text: &str, top: i32) {
    let line = paint.look(Size::Heading, BLACK).line;
    let width = paint.canvas.bounds().width;
    let place = Rect::new(paint.px(SIDE), paint.px(top), width, line);
    paint.line(text, Size::Heading, BLACK, place, Align::Left);
}

/// Has one wait, or go on.
fn pause(paint: &mut Painter<'_, Action>, place: (i32, i32), standing: Standing, at: usize) {
    let is_paused = standing == Standing::Paused;
    let sign = if is_paused { "play" } else { "pause" };
    let action = Action::Queue(Queued::Pause(at, !is_paused));
    paint.pill(place, icon_only(sign), action);
}

fn picture(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    picture: &Picture<'_>,
    place: Rect,
) {
    match picture {
        Picture::Of(key, cover) => {
            let seen = cover_of(scene, key, cover.clone(), place);
            paint.cover(place, &seen);
        }
        Picture::Album(record) => {
            audio::cover_of(paint, scene, place, record);
        }
    }
}

fn under_way(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, one: &One<'_>) {
    let words = scene.words;
    let title = match one.standing {
        Standing::Paused => words.paused,
        Standing::Copying => words.under_way_now,
        Standing::Waiting | Standing::Failed => words.waiting,
    };
    heading(paint, title, UNDER_WAY);
    let side = paint.px(SIDE);
    let right = paint.canvas.bounds().right() - side;
    if let Some(minutes) = scene.left.all.max(scene.left_of_audio.all) {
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
    let (width, left) = match one.item {
        Item::Book(_) => (LARGE.0, scene.left.current),
        Item::Album(_) => (LARGE.1, scene.left_of_audio.current),
    };
    let cover = Rect::new(side, top, paint.px(width), paint.px(LARGE.1));
    picture(paint, scene, &one.picture, cover);
    let start = cover.right() + paint.px(32);
    let button = right - paint.px(BUTTON);
    let width = button - paint.px(32) - start;
    let mut told = one.told.clone();
    if let Some(minutes) = left.filter(|_| one.standing == Standing::Copying) {
        told = format!("{told}, {}", words.time_left(minutes));
    }
    let place = (start, top + paint.px(6), width);
    two_lines(paint, place, &one.title, &told);
    paint.bar((start, top + paint.px(126)), width, one.share);
    let at = scene.queue.show(one.item.clone());
    let whole = Rect::new(side, top, button - side, cover.height);
    paint.answer(whole, Action::Queue(Queued::Card(at)));
    pause(paint, (button, top + paint.px(50)), one.standing, at);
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

/// One that is to come, up to the buttons at its right.
fn row(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (top, right): (i32, i32),
    one: &One<'_>,
    action: Queued,
) {
    let text = small_cover(paint, scene, top, &one.picture);
    let width = right - paint.px(24) - text;
    two_lines(
        paint,
        (text, top + paint.px(22), width),
        &one.title,
        &one.told,
    );
    let side = paint.px(SIDE);
    let place = Rect::new(side, top, right - side, paint.px(ROW));
    paint.answer(place, Action::Queue(action));
}

/// The cover in the square at this corner. Tells where that square ends.
fn squared(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    (left, top): (i32, i32),
    of: &Picture<'_>,
) -> i32 {
    let side = paint.px(COVER.1);
    let width = match of {
        Picture::Of(..) => paint.px(COVER.0),
        Picture::Album(_) => side,
    };
    let place = Rect::new(left + (side - width) / 2, top, width, side);
    picture(paint, scene, of, place);
    left + side
}

/// That of a row, over the line that ends it. Tells where its text starts.
fn small_cover(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    top: i32,
    of: &Picture<'_>,
) -> i32 {
    let side = paint.px(SIDE);
    let right = squared(paint, scene, (side, top + paint.px(20)), of);
    let width = paint.canvas.bounds().width - 2 * side;
    paint.rule(Rect::new(side, top + paint.px(ROW), width, 0));
    right + paint.px(28)
}

/// What can be done with the one of these whose card is open.
fn card<'a>(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    mut all: impl Iterator<Item = &'a One<'a>>,
) {
    let words = scene.words;
    let Some(one) = all.find(|it| Some(&it.item) == scene.queue.card.as_ref()) else {
        return;
    };
    let at = scene.queue.show(one.item.clone());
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
    let corner = (place.x + inside, place.y + paint.px(44));
    let left = squared(paint, scene, corner, &one.picture) + paint.px(28);
    let room = place.right() - inside - left;
    let text = (left, corner.1 + paint.px(2), room);
    two_lines(paint, text, &one.title, &one.told);
    let is_paused = one.standing == Standing::Paused;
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

/// Something that is on the device: what is told of it, and what opens it.
struct Whole<'a> {
    item: Item,
    picture: Picture<'a>,
    title: &'a str,
    count: String,
    size: u64,
}

/// The series that have a book on the device, and the albums that have a song on it, by
/// their titles.
fn whole(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (state, words) = (scene.state, scene.words);
    let downloads = state.downloads();
    let is_whole = |it: &&Downloaded| state.copy(&it.book.key) == Some(Copy::Whole);
    let lines = downloads.shelf().lines_of(None);
    let series = lines.iter().filter_map(|line| {
        let books: Vec<_> = downloads.of(line).into_iter().filter(is_whole).collect();
        let first = &books.first()?.book;
        Some(Whole {
            item: Item::Book(first.key.clone()),
            picture: Picture::Of(&first.series, Cover::Series(first.series.id.clone())),
            title: &first.series_title,
            count: if books.iter().all(|it| it.book.is_novel) {
                words.books(books.len())
            } else {
                words.volumes(books.len())
            },
            size: books.iter().filter_map(|it| it.size).sum(),
        })
    });
    let albums = scene.albums.iter().filter_map(|album| {
        let count = album.there().count();
        (count > 0).then(|| Whole {
            item: Item::Album(album.ids()),
            picture: Picture::Album(&album.record),
            title: &album.record.title,
            count: words.parts(album.record.kind, count),
            size: album.size(),
        })
    });
    let mut there: Vec<_> = series.chain(albums).collect();
    there.sort_by_cached_key(|it| library::by_title(it.title));
    if there.is_empty() {
        return alone(paint, words.nothing_downloaded);
    }
    scene.list.cut(there.len(), SERIES);
    let right = paint.canvas.bounds().right() - paint.px(SIDE);
    let open = label(words.open, false);
    let button = right - paint.pill_width(open);
    let seen = there.iter().skip(scene.list.at * SERIES).take(SERIES);
    for (at, one) in seen.enumerate() {
        let action = Action::Queue(Queued::Open(scene.queue.show(one.item.clone())));
        let top = paint.px(ALL_SERIES + ROW * at as i32);
        let left = small_cover(paint, scene, top, &one.picture);
        let detail = format!("{}, {}", one.count, words.size_of(one.size));
        let place = (left, top + paint.px(22), button - paint.px(24) - left);
        two_lines(paint, place, one.title, &detail);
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
        let place = scene.queue.show(Item::Book(book.key.clone()));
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
