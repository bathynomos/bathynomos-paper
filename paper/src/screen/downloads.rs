//! What was downloaded: the series, or the books of the one that is open.

use bathynomos_ink::canvas::Rect;
use bathynomos_kit::shelf::Line;
use bathynomos_reader_core::copies::Copy;

use super::Scene;
use super::parts::{Answer, copied, entry, foot, head, label, pages, tabs};
use crate::action::Action;
use crate::paint::{Painter, SIDE};

/// How many are on the screen.
const SEEN: usize = 6;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (state, words) = (scene.state, scene.words);
    let downloads = state.downloads();
    let title = downloads.open_series().unwrap_or(words.downloads);
    let mut top = head(paint, scene, title);
    let lines = downloads.shelf().lines();
    scene.list.cut(lines.len(), SEEN);
    let seen = lines.iter().enumerate();
    for (place, line) in seen.skip(scene.list.at * SEEN).take(SEEN) {
        let books = downloads.of(line);
        let Some(book) = books.first().map(|it| &it.book) else {
            continue;
        };
        if let Line::Set(_) = line {
            let told = (&*book.series_title, &*words.books(books.len()));
            top = entry(
                paint,
                top,
                told,
                (Answer::Button(words.open), Action::Choose(0, place)),
            );
            continue;
        }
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
            (Answer::Button(answer), Action::Choose(1, place)),
        );
        // All the rest of the line opens the book.
        let side = paint.px(SIDE);
        let pill = paint.pill_width(label(answer, false));
        let width = paint.canvas.bounds().width - 2 * side - pill;
        let rest = Rect::new(side, top, width, bottom - top);
        paint.answer(rest, Action::Choose(0, place));
        top = bottom;
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
    tabs(paint, scene);
}
