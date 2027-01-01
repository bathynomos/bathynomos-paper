//! The home screen, a single page: the book that was read last, then those that are under
//! way, or what came last on the device when there is no other. What is listened to is
//! among them.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_kit::rows::Row as _;
use bathynomos_reader_core::shelf::{Book, Cover, Series};
use bathynomos_reader_core::state::{Notice, Row};

use super::Scene;
use super::parts::{
    COLUMNS, Card, Trouble, card, card_place, cover_of, label, listened, place_in, progress, read,
    tabs, trouble,
};
use crate::action::{Action, Audio as Listen, Tab};
use crate::audio::Started;
use crate::library;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::pictures::Seen;
use crate::status;

/// The top of what the page has: two parts, the last book or a row in each.
const PARTS: [i32; 2] = [142, 752];
/// The top of the second one, under an audiobook, whose cover is lower.
const UNDER_AUDIOBOOK: i32 = 572;
/// The cover of the last book.
const LAST: (i32, i32) = (396, 576);
/// From the title of a row to its covers.
const HEADING: i32 = 82;
/// From the bar of the last book to its button.
const BAR: i32 = 112;

/// Something of the page that opens.
#[derive(Clone, Copy)]
enum One {
    /// The place of a row, and the one in it.
    Row(usize, usize),
    /// The place of an audiobook among those that are under way.
    Audiobook(usize),
}

/// Some cards of a row, that fit side by side.
struct Part {
    title: &'static str,
    ones: Vec<One>,
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    status::line(paint, scene.now, scene.words);
    tabs(paint, scene);
    let state = scene.state;
    let rows = state.home.rows.all();
    let audiobooks = scene.audio.under_way();
    if let [row] = rows
        && audiobooks.is_empty()
        && let Some(trouble) = told(scene, row)
    {
        return tell(paint, paint.px(480), &trouble, Action::Choose(0, 0));
    }
    if rows.is_empty() && audiobooks.is_empty() && library::has_servers(scene.state) {
        let nothing = Trouble {
            title: scene.words.nothing_started.to_owned(),
            detail: "",
            answer: scene.words.library,
        };
        return tell(paint, paint.px(480), &nothing, Action::Tab(Tab::Library));
    }
    let mut ones = under_way(rows, &audiobooks).into_iter();
    let (mut before, mut second) = (0, PARTS[1]);
    match ones.next() {
        Some(One::Row(row, column)) => {
            if let Some(Row::Started(books)) = rows.get(row)
                && let Some(book) = books.get(column)
            {
                read_last(paint, scene, book, Action::Choose(row, column));
                before = 1;
            }
        }
        Some(One::Audiobook(at)) => {
            heard_last(paint, scene, &audiobooks[at]);
            (before, second) = (1, UNDER_AUDIOBOOK);
        }
        None => {}
    }
    let mut above = "";
    let tops = [PARTS[0], second].into_iter().skip(before);
    for (top, strip) in tops.zip(strips(scene, ones.collect())) {
        // A row that goes on is told once.
        let title = if above == strip.title {
            ""
        } else {
            strip.title
        };
        let top = paint.px(top);
        draw_strip(paint, scene, &strip, title, &audiobooks, top);
        above = strip.title;
    }
}

/// The books and the audiobooks that are started, the last one first.
fn under_way(rows: &[Row], audiobooks: &[Started]) -> Vec<One> {
    let mut audiobooks = audiobooks.iter().enumerate().peekable();
    let mut ones = Vec::new();
    for (at, row) in rows.iter().enumerate() {
        let Row::Started(books) = row else {
            continue;
        };
        for (column, book) in books.iter().enumerate() {
            let is_later = |it: &(usize, &Started)| book.progress.at < Some(it.1.heard);
            while let Some((place, _)) = audiobooks.next_if(is_later) {
                ones.push(One::Audiobook(place));
            }
            ones.push(One::Row(at, column));
        }
    }
    ones.extend(audiobooks.map(|(place, _)| One::Audiobook(place)));
    ones
}

/// The rows, cut to the width of the screen, after what is `under_way`. The page has the
/// first ones, and the library has the others.
fn strips(scene: &Scene<'_>, under_way: Vec<One>) -> Vec<Part> {
    let words = scene.words;
    let (mut urgent, mut others) = (Vec::new(), Vec::new());
    for (at, row) in scene.state.home.rows.all().iter().enumerate() {
        let ones = (0..row.count()).map(|column| One::Row(at, column));
        match row {
            Row::Started(_) => {}
            // Nothing else on the page tells that a server waits for the reader.
            Row::Notice(_, Notice::SignInAgain) => urgent.push(("", ones.collect())),
            Row::Latest(..) | Row::Copies(_) => {
                others.push((words.recently_added, ones.collect()));
            }
            Row::Link | Row::Notice(..) => others.push(("", ones.collect())),
        }
    }
    let rows = urgent.into_iter().chain([(words.under_way, under_way)]);
    let cut = |(title, ones): (_, Vec<One>)| {
        let parts = ones.chunks(COLUMNS).map(|ones| Part {
            title,
            ones: ones.to_vec(),
        });
        parts.collect::<Vec<_>>()
    };
    rows.chain(others).flat_map(cut).collect()
}

fn series_at(series: &[Series], column: usize) -> Option<Card<'_>> {
    let one = series.get(column)?;
    Some(Card::Series(one, one.signature()))
}

fn draw_strip(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    strip: &Part,
    title: &str,
    audiobooks: &[Started],
    top: i32,
) {
    let rows = scene.state.home.rows.all();
    if let Some(&One::Row(at, _)) = strip.ones.first()
        && let Some(trouble) = rows.get(at).and_then(|row| told(scene, row))
    {
        return tell(paint, top, &trouble, Action::Choose(at, 0));
    }
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let line = paint.look(Size::Heading, BLACK).line;
    let place = Rect::new(side, top, width, line);
    paint.line(title, Size::Heading, BLACK, place, Align::Left);
    for (at, &one) in strip.ones.iter().enumerate() {
        let place = card_place(paint, at, top + paint.px(HEADING));
        let (row, column) = match one {
            One::Audiobook(at) => {
                audiobook(paint, scene, &audiobooks[at], place);
                continue;
            }
            One::Row(row, column) => (row, column),
        };
        let one = match rows.get(row) {
            Some(Row::Copies(series)) => series_at(series, column),
            Some(Row::Latest(.., part)) => series_at(&part.series, column),
            Some(Row::Started(books)) => books.get(column).map(Card::Book),
            Some(Row::Link | Row::Notice(..)) | None => None,
        };
        if let Some(one) = one {
            card(paint, scene, place, &one, 3, Action::Choose(row, column));
        }
    }
}

/// The card of an audiobook, whose cover ends where those of the books do.
fn audiobook(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, it: &Started, place: Rect) {
    let side = place.width;
    let cover = Rect::new(place.x, place.bottom() - side, side, side);
    let seen = paint.cover(cover, &scene.audio.cover(&it.book, side as u32));
    listened(paint, seen);
    progress(paint, seen, it.share);
    let line = paint.look(Size::Caption, BLACK).line;
    let title = Rect::new(place.x, cover.bottom() + paint.px(12), side, 3 * line);
    paint.text(&it.book.title, Size::Caption, BLACK, title);
    let whole = Rect::new(place.x, cover.y, side, title.bottom() - cover.y);
    paint.answer(whole, Action::Audio(Listen::Book(it.at)));
}

/// The book that was read last, in large.
fn read_last(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, book: &Book, action: Action) {
    let words = scene.words;
    let place = Rect::new(
        paint.px(SIDE),
        paint.px(PARTS[0]),
        paint.px(LAST.0),
        paint.px(LAST.1),
    );
    let seen = cover_of(scene, &book.key, Cover::Book(book.key.id.clone()), place);
    let volume = words.volume(&book.name);
    let under = if volume == book.series_title {
        let about = scene.state.home.about(&book.series);
        about.map_or_else(String::new, |about| about.authors.join(", "))
    } else {
        volume
    };
    let is_started = book.progress.is_started();
    let last = Last {
        title: &book.series_title,
        under: &under,
        progress: read(book).zip(place_in(book, words)),
        icon: "book-open",
        label: if is_started { words.resume } else { words.read },
        answer: action,
    };
    large(paint, (place, &seen), &last, action);
}

/// The same, when it was listened to.
fn heard_last(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, it: &Started) {
    let words = scene.words;
    let side = paint.px(LAST.0);
    let place = Rect::new(paint.px(SIDE), paint.px(PARTS[0]), side, side);
    let seen = scene.audio.cover(&it.book, side as u32);
    let chapter = super::audio::chapter(&it.book.book, it.chapter, words);
    let left = words.time_left(it.left.as_secs().div_ceil(60));
    let action = Action::Audio(Listen::Book(it.at));
    let (icon, label, answer) = if scene.audio.plays(&it.book) {
        ("pause", words.pause, Action::Audio(Listen::Turn))
    } else {
        ("play", words.resume_listening, action)
    };
    let last = Last {
        title: &it.book.title,
        under: &it.book.author,
        progress: Some((it.share, format!("{chapter} · {left}"))),
        icon,
        label,
        answer,
    };
    large(paint, (place, &seen), &last, action);
}

/// What is told of the last book.
struct Last<'a> {
    title: &'a str,
    under: &'a str,
    /// How much of it, and where that is.
    progress: Option<(f64, String)>,
    icon: &'a str,
    label: &'a str,
    /// What the button does, where the cover opens it.
    answer: Action,
}

fn large(
    paint: &mut Painter<'_, Action>,
    (place, seen): (Rect, &Seen),
    last: &Last<'_>,
    action: Action,
) {
    paint.cover(place, seen);
    paint.answer(place, action);
    let left = place.right() + paint.px(52);
    let width = paint.canvas.bounds().width - paint.px(SIDE) - left;
    let title = paint.look(Size::Title, BLACK).line;
    let line = paint.look(Size::Body, BLACK).line;
    let button = place.bottom() - paint.px(BUTTON);
    let bar = button - paint.px(BAR);
    let under = place.y + paint.px(16);
    let lines = ((bar - under - line) / title).clamp(1, 3);
    let row = Rect::new(left, place.y, width, lines * title);
    let used = paint.text(last.title, Size::Title, BLACK, row);
    let row = Rect::new(left, under + used, width, line);
    paint.line(last.under, Size::Body, FADED, row, Align::Left);
    if let Some((share, at)) = &last.progress {
        paint.bar((left, bar), width, *share);
        let line = paint.look(Size::Caption, FADED).line;
        let row = Rect::new(left, bar + paint.px(30), width, line);
        paint.line(at, Size::Caption, FADED, row, Align::Left);
    }
    let pill = Pill {
        icon: Some(last.icon),
        label: Some(last.label),
        is_on: true,
        is_off: false,
    };
    paint.pill((left, button), pill, last.answer);
}

/// What a row asks the reader to do, if it has no cards.
fn told(scene: &Scene<'_>, row: &Row) -> Option<Trouble> {
    let (state, words) = (scene.state, scene.words);
    match row {
        Row::Link => Some(Trouble {
            title: words.nothing_to_read.to_owned(),
            detail: words.how_to_start,
            answer: words.link_server,
        }),
        Row::Notice(server, notice) => {
            let server = state.server_among(*server);
            Some(trouble(*notice, server.as_deref(), words))
        }
        _ => None,
    }
}

fn tell(paint: &mut Painter<'_, Action>, top: i32, trouble: &Trouble, action: Action) {
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let line = paint.look(Size::Heading, BLACK).line;
    let place = Rect::new(side, top, width, line);
    paint.line(&trouble.title, Size::Heading, BLACK, place, Align::Left);
    let line = paint.look(Size::Body, FADED).line;
    let mut place = Rect::new(side, place.bottom() + paint.px(12), width, 4 * line);
    place.y += paint.text(trouble.detail, Size::Body, FADED, place);
    let button = (side, place.y + paint.px(28));
    paint.pill(button, label(trouble.answer, true), action);
}
