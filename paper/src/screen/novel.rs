//! A page of a novel, and what a touch in its middle shows over it.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::gallery::Subject;
use bathynomos_reader_core::novel::reading::{Control, Novel, Over};
use bathynomos_reader_core::novel::text::{Frame, Step, Text, Theme, Typeface};

use super::Scene;
use super::parts::{
    self, bottom, end, height_of_pills, label, read, reading_head, row_of_pills, sheet, title_of,
    told, turns,
};
use crate::action::{Action, Side, TextAction};
use crate::paint::{BAR, BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::pictures::{Fit, Seen, Wanted};
use crate::words::Words;

/// What is around the text: less than on a screen that shines, which is seen from
/// farther away. The title of the book is above, and the number of the page below.
pub const FRAME: Frame = Frame {
    lines: [0.95, 0.91, 0.82],
    spacing: [1.3, 1.4, 1.75],
    top: 0.092,
    bottom: 0.07,
};
/// Where the title of the book is.
const TITLE: i32 = 40;
/// The height of a line of the contents.
const ENTRY: i32 = 116;
/// That of a line of the settings of the text.
const SETTING: i32 = 112;
/// More chapters than this along the line would only be a stain.
const MOST_MARKS: usize = 100;
/// Under the buttons at the top.
const HEAD: i32 = 158;

/// How many lines of the contents are seen at once.
fn entries_seen(paint: &Painter<'_, Action>) -> usize {
    let room = bottom(paint) - paint.px(HEAD);
    (room / paint.px(ENTRY)).max(1) as usize
}

/// The number of the page, or how much of the book is read until it is counted.
pub fn place(novel: &Novel, words: &Words) -> String {
    if let Some((page, last)) = novel.printed() {
        return words.among(&page, &last);
    }
    match novel.numbers() {
        Some((page, _, count)) => words.place(page, count),
        None => {
            let share = read(&novel.book).unwrap_or_default();
            words.percent((share * 100.0) as u8)
        }
    }
}

/// The title of the chapter that is read, or that of the book outside of them.
pub fn heading(novel: &Novel, words: &Words) -> String {
    let chapter = novel.chapter().and_then(|at| novel.contents().get(at));
    chapter.map_or_else(|| title_of(&novel.book, words), |it| it.title.clone())
}

/// Who wrote the book and its title, or the title alone where both do not fit.
fn running_title(
    paint: &mut Painter<'_, Action>,
    novel: &Novel,
    words: &Words,
    width: i32,
) -> String {
    let title = title_of(&novel.book, words);
    if novel.authors().is_empty() {
        return title;
    }
    let whole = format!("{} · {title}", novel.authors().join(", "));
    if paint.width(&whole, Size::Caption) > width {
        title
    } else {
        whole
    }
}

/// A thin line under the page, as long as what is read, and a mark where the chapter
/// ends.
fn line_of_book(paint: &mut Painter<'_, Action>, novel: &Novel) {
    let Some((_, last, count)) = novel.numbers() else {
        return;
    };
    let screen = paint.canvas.bounds();
    let side = paint.px(SIDE);
    let (top, thick) = (screen.bottom() - paint.px(14), paint.px(4).max(1));
    let width = screen.width - 2 * side;
    let length = |page: usize| width * page as i32 / count as i32;
    let line = Rect::new(side, top, length(last), thick);
    paint.canvas.fill(line, FADED);
    if let Some(left) = novel.pages_left() {
        let reach = paint.px(5);
        let end = side + length(last + left);
        let mark = Rect::new(end - thick / 2, top - reach, thick, thick + 2 * reach);
        paint.canvas.fill(mark, FADED);
    }
}

/// Where the chapters start along a line, from 0 to 1, and whether each has others
/// under it, as a part of the book.
fn chapters(novel: &Novel) -> Vec<(f64, bool)> {
    let Some((_, _, count)) = novel.numbers() else {
        return Vec::new();
    };
    let contents = novel.contents();
    let is_part = |at: usize| {
        let next = contents.get(at + 1);
        next.is_some_and(|next| next.depth > contents[at].depth)
    };
    let starts = (0..contents.len()).filter_map(|at| Some((novel.page_of_entry(at)?, is_part(at))));
    let share = |page: usize| (page - 1) as f64 / count.saturating_sub(1).max(1) as f64;
    let marks = marks(starts.collect());
    let marks = marks
        .into_iter()
        .map(|(page, is_part)| (share(page), is_part));
    marks.collect()
}

/// One for each page where a chapter starts, or a part, and no more than can be told
/// from each other.
fn marks(mut starts: Vec<(usize, bool)>) -> Vec<(usize, bool)> {
    starts.sort_unstable();
    starts.dedup_by(|(page, is_part), last| {
        let is_same = *page == last.0;
        last.1 |= is_same && *is_part;
        is_same
    });
    if starts.len() > MOST_MARKS && starts.iter().any(|(_, is_part)| *is_part) {
        starts.retain(|(_, is_part)| *is_part);
    }
    let step = starts.len().div_ceil(MOST_MARKS).max(1);
    starts.into_iter().step_by(step).collect()
}

/// The slider of the pages, with the chapters.
fn line_of_chapters(paint: &mut Painter<'_, Action>, novel: &Novel, row: Rect, share: f64) {
    let at = |share: f64| row.x + (f64::from(row.width) * share).round() as i32;
    let bar = Rect::new(row.x, row.y, row.width, paint.px(BAR));
    let (middle, thin) = (bar.y + bar.height / 2, paint.px(3).max(1));
    let line = Rect::new(bar.x, middle - thin / 2, bar.width, thin);
    paint.canvas.fill(line, BLACK);
    let here = at(share);
    paint
        .canvas
        .fill(Rect::new(bar.x, bar.y, here - bar.x, bar.height), BLACK);
    let ends = [(0.0, true), (1.0, true)];
    for (share, is_long) in chapters(novel).into_iter().chain(ends) {
        let half = paint.px(if is_long { 30 } else { 16 });
        let mark = Rect::new(at(share) - thin / 2, middle - half, thin, 2 * half);
        paint.canvas.fill(mark, BLACK);
    }
    paint.knob(bar, here, Action::Seek);
}

/// False while the page is awaited.
pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) -> bool {
    let words = scene.words;
    let Some(novel) = scene.state.novel() else {
        return true;
    };
    let over = novel.over();
    match over {
        Some(Over::End) => {
            end(paint, scene, &novel.book.name);
            scene.settle(paint, true);
            return true;
        }
        Some(Over::Contents(chapter)) => {
            contents(paint, scene, novel, chapter);
            scene.settle(paint, true);
            return true;
        }
        _ => {}
    }
    let is_whole = pages(paint, scene, novel);
    let is_dark = novel.text().theme == Theme::Dark;
    if over.is_none() {
        let screen = paint.canvas.bounds();
        let line = paint.look(Size::Caption, FADED).line;
        let (side, top) = (paint.px(SIDE), paint.px(TITLE));
        let mut row = Rect::new(side, top, screen.width - 2 * side, line);
        let title = running_title(paint, novel, words, row.width);
        paint.line(&title, Size::Caption, FADED, row, Align::Middle);
        if scene.options.line {
            line_of_book(paint, novel);
        }
        if novel.text().is_counted {
            row.y = screen.bottom() - paint.px(34) - line;
            let place = place(novel, words);
            paint.line(&place, Size::Caption, FADED, row, Align::Middle);
        }
    }
    if is_dark {
        paint.canvas.invert(paint.canvas.bounds());
    }
    scene.settle(paint, is_whole);
    if over.is_none() {
        turns(paint);
        return is_whole;
    }
    // A touch on the page takes away what is over it.
    paint.answer(paint.canvas.bounds(), Action::Controls);
    if let Some(Over::Text(_)) = over {
        text(paint, novel.text(), words);
    } else {
        controls(paint, scene, novel);
    }
    is_whole
}

fn pages(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, novel: &Novel) -> bool {
    let mut get = |turned| {
        let seen = novel.seen(turned).into_iter();
        let seen = seen.map(|page| {
            let picture = scene.pictures.get(Wanted {
                subject: Subject::Text(novel.book.key.clone(), page.sight),
                fit: Fit::Own,
            });
            (page.x.round() as i32, picture)
        });
        seen.collect::<Vec<_>>()
    };
    let seen = get(novel.turned());
    // The next one is ready when the reader is.
    get(novel.turned() + 1);
    let (words, screen) = (scene.words, paint.canvas.bounds());
    let mut is_whole = !seen.is_empty();
    for (left, picture) in seen {
        match picture {
            Seen::Awaited => is_whole = false,
            Seen::Away => told(paint, words.unreachable, screen),
            Seen::Missing => told(paint, words.page_missing, screen),
            Seen::There(picture) => {
                let place = Rect::new(left, 0, picture.width as i32, picture.height as i32);
                paint.canvas.picture(place, &picture.pixels);
            }
        }
    }
    is_whole
}

/// The chapters before and after that which is read, on other pages than its first.
fn beside(novel: &Novel) -> [Option<usize>; 2] {
    let entries = 0..novel.contents().len();
    let starts: Vec<_> = entries.map(|at| novel.page_of_entry(at)).collect();
    around(&starts, novel.chapter())
}

fn around(starts: &[Option<usize>], here: Option<usize>) -> [Option<usize>; 2] {
    let is_there = |at: &usize| starts.get(*at).is_some_and(Option::is_some);
    let Some(here) = here else {
        return [None, Some(0).filter(is_there)];
    };
    [
        (0..here).rev().find(|at| starts[*at] < starts[here]),
        Some(here + 1).filter(is_there),
    ]
}

fn controls(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, novel: &Novel) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    let side = paint.px(SIDE);
    reading_head(paint, scene);
    // Both stay where they are, in the first and the last chapter too.
    let has_chapters = scene.options.chapters && !novel.contents().is_empty();
    let names = [words.previous_chapter, words.next_chapter];
    let chapters = names.into_iter().zip(beside(novel)).map(|(text, entry)| {
        let pill = Pill {
            is_off: entry.is_none(),
            ..label(text, false)
        };
        (pill, entry.map_or(Action::Nothing, Action::Chapter))
    });
    let chapters = chapters.filter(|_| has_chapters);
    let buttons = novel
        .buttons()
        .into_iter()
        .enumerate()
        .filter_map(|(column, control)| {
            let (text, action) = match control {
                Control::Previous => (words.previous_volume, Action::Choose(0, column)),
                Control::Next => (words.next_volume, Action::Choose(0, column)),
                Control::Contents => (words.contents, Action::Contents),
                Control::Text => (words.text, Action::Text),
                Control::Position => return None,
            };
            Some((label(text, false), action))
        });
    let buttons: Vec<_> = chapters.chain(buttons).collect();
    let line = paint.look(Size::Body, BLACK).line;
    let height = 3 * line + paint.px(36 + 40 + 44 + 30 + 48) + height_of_pills(paint, &buttons);
    let rect = Rect::new(0, screen.height - height, screen.width, height);
    sheet(paint, rect);
    let mut row = Rect::new(side, rect.y + paint.px(36), screen.width - 2 * side, line);
    let title = heading(novel, words);
    paint.line(&title, Size::Body, BLACK, row, Align::Middle);
    row.y += line;
    if let Some(left) = novel.pages_left() {
        let text = words.left_in_chapter(left);
        paint.line(&text, Size::Body, FADED, row, Align::Middle);
    }
    row.y += line + paint.px(40);
    match novel.spreads() {
        Some((spread, count)) => {
            let share = spread as f64 / count.saturating_sub(1).max(1) as f64;
            if scene.options.chapters {
                line_of_chapters(paint, novel, row, share);
            } else {
                paint.slider((side, row.y), row.width, (share, Side::Left), Action::Seek);
            }
        }
        None => {
            let share = read(&novel.book).unwrap_or_default();
            paint.bar((side, row.y), row.width, share);
        }
    }
    row.y += paint.px(44);
    paint.line(&place(novel, words), Size::Body, BLACK, row, Align::Middle);
    row_of_pills(paint, row.bottom() + paint.px(30), &buttons);
}

/// The way back, and what leads from one of these to the other.
fn head(paint: &mut Painter<'_, Action>, is_text: bool, words: &Words) {
    let screen = paint.canvas.bounds();
    let (side, top) = (paint.px(SIDE), paint.px(32));
    sheet(paint, Rect::new(0, 0, screen.width, paint.px(HEAD)));
    let back = Pill {
        icon: Some("caret-left"),
        label: Some(words.back),
        is_on: false,
        is_off: false,
    };
    paint.pill((side, top), back, Action::Back);
    let mut right = screen.width - side;
    for (text, is_on, action) in [
        (words.text, is_text, Action::Text),
        (words.contents, !is_text, Action::Contents),
    ] {
        let pill = label(text, is_on);
        right -= paint.pill_width(pill);
        paint.pill((right, top), pill, action);
        right -= paint.px(16);
    }
}

/// The list of the chapters, at the one that is read.
fn contents(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, novel: &Novel, chapter: usize) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Nothing);
    head(paint, false, words);
    let seen = entries_seen(paint);
    scene.list.open_at(chapter / seen);
    scene.list.cut(novel.contents().len(), seen);
    let first = scene.list.at * seen;
    let side = paint.px(SIDE);
    let height = paint.px(ENTRY);
    let mut top = paint.px(HEAD);
    let entries = novel.contents().iter().enumerate();
    for (index, entry) in entries.skip(first).take(seen) {
        let row = Rect::new(0, top, screen.width, height);
        let is_here = index == chapter;
        let (shade, faded) = if is_here {
            paint.canvas.fill(row, BLACK);
            (WHITE, WHITE)
        } else {
            paint.rule(Rect::new(0, row.bottom(), row.width, 0));
            (BLACK, FADED)
        };
        let number = novel.page_of_entry(index).map(|page| words.number(page));
        let number = novel.printed_page_of_entry(index).or(number);
        let number = number.unwrap_or_default();
        let width = paint.width(&number, Size::Body);
        let right = screen.width - side - width;
        let place = Rect::new(right, top, width, height);
        paint.middle_line(&number, Size::Body, faded, place);
        let depth = i32::try_from(entry.depth.min(4)).unwrap_or(0);
        let left = side + paint.px(48) * depth;
        let place = Rect::new(left, top, right - left - paint.px(30), height);
        paint.middle_line(&entry.title, Size::Body, shade, place);
        paint.answer(row, Action::Choose(0, index));
        top = row.bottom();
    }
    let bottom = bottom(paint);
    parts::pages(paint, bottom, *scene.list, words);
}

/// A choice of the settings, and whether it is the one that was made.
type Choice<'a> = (&'a str, bool, TextAction);

fn text(paint: &mut Painter<'_, Action>, text: &Text, words: &Words) {
    head(paint, true, words);
    let screen = paint.canvas.bounds();
    let typefaces = [
        ("Literata", Typeface::Literata),
        ("Manrope", Typeface::Manrope),
    ]
    .map(|(label, it)| (label, text.typeface == it, TextAction::Typeface(it)));
    let margins = [
        (words.narrow, Step::Less),
        (words.medium, Step::Usual),
        (words.wide, Step::More),
    ]
    .map(|(label, it)| (label, text.margins == it, TextAction::Margins(it)));
    let spacings = [
        (words.tight, Step::Less),
        (words.normal, Step::Usual),
        (words.loose, Step::More),
    ]
    .map(|(label, it)| (label, text.spacing == it, TextAction::Spacing(it)));
    let is_dark = text.theme == Theme::Dark;
    let themes = [
        (words.light, !is_dark, TextAction::Theme(Theme::Light)),
        (words.dark, is_dark, TextAction::Theme(Theme::Dark)),
    ];
    let numbers = [(words.shown, true), (words.hidden, false)]
        .map(|(label, it)| (label, text.is_counted == it, TextAction::Count(it)));
    let settings: [(&str, &[Choice<'_>]); 5] = [
        (words.typeface, &typefaces),
        (words.margins, &margins),
        (words.spacing, &spacings),
        (words.theme, &themes),
        (words.page_number, &numbers),
    ];
    let height = paint.px(SETTING) * 6 + paint.px(60);
    let rect = Rect::new(0, screen.height - height, screen.width, height);
    sheet(paint, rect);
    let mut row = Rect::new(
        paint.px(SIDE),
        rect.y + paint.px(26),
        screen.width - 2 * paint.px(SIDE),
        paint.px(SETTING),
    );
    letters(paint, row, text, words);
    for (name, choices) in settings {
        row.y += row.height;
        paint.middle_line(name, Size::Body, BLACK, row);
        let mut right = row.right();
        for &(text, is_on, action) in choices.iter().rev() {
            let pill = label(text, is_on);
            right -= paint.pill_width(pill);
            let top = row.y + (row.height - paint.px(BUTTON)) / 2;
            paint.pill((right, top), pill, Action::Set(action));
            right -= paint.px(14);
        }
    }
}

/// The size of the letters.
fn letters(paint: &mut Painter<'_, Action>, row: Rect, text: &Text, words: &Words) {
    paint.middle_line(words.size, Size::Body, BLACK, row);
    let (side, gap) = (paint.px(BUTTON), paint.px(24));
    let bar = paint.px(360);
    let top = row.y + (row.height - side) / 2;
    let smaller = Rect::new(row.right() - bar - 2 * (side + gap), top, side, side);
    let larger = Rect::new(row.right() - side, top, side, side);
    for (rect, size, action) in [
        (smaller, Size::Caption, TextAction::Smaller),
        (larger, Size::Title, TextAction::Larger),
    ] {
        paint.frame(rect, false);
        let line = paint.look(size, BLACK).line;
        let place = Rect::new(rect.x, rect.y + (side - line) / 2, side, line);
        paint.line("A", size, BLACK, place, Align::Middle);
        paint.answer(rect, Action::Set(action));
    }
    let place = (
        smaller.right() + gap,
        row.y + (row.height - paint.px(10)) / 2,
    );
    paint.bar(place, bar, text.size());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_where_chapters_start_has_one_mark() {
        let starts = vec![(1, true), (1, false), (4, false), (9, true), (9, false)];
        assert_eq!(marks(starts), [(1, true), (4, false), (9, true)]);
        let flat = |count| marks((1..=count).map(|page| (page, false)).collect());
        assert_eq!(flat(MOST_MARKS).len(), MOST_MARKS);
        assert_eq!(flat(3 * MOST_MARKS + 1).len(), 76);
        let parts = (1..=300).map(|page| (page, page % 100 == 1)).collect();
        assert_eq!(marks(parts), [(1, true), (101, true), (201, true)]);
        assert_eq!(marks(Vec::new()), []);
    }

    #[test]
    fn the_chapter_before_is_on_another_page() {
        let starts = [Some(2), Some(5), Some(5), Some(9)];
        assert_eq!(around(&starts, None), [None, Some(0)]);
        assert_eq!(around(&starts, Some(0)), [None, Some(1)]);
        assert_eq!(around(&starts, Some(2)), [Some(0), Some(3)]);
        assert_eq!(around(&starts, Some(3)), [Some(2), None]);
        assert_eq!(around(&[], None), [None, None]);
    }
}
