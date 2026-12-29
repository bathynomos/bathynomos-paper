//! All the series of a library of a server, or those that a search found.

use bathynomos_reader_core::shelf::Series;
use bathynomos_reader_core::state::{Grid, Subject};

use super::Scene;
use super::parts::{COLUMNS, Card, alone, card, card_place, foot, head, pages, tabs, trouble};
use crate::action::Action;
use crate::paint::Painter;

/// How many rows are on the screen.
const ROWS: usize = 2;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, grid: &Grid) {
    let (state, words) = (scene.state, scene.words);
    let title = match &grid.subject {
        Subject::Category(shelf, Some(category)) => state.category_name(*shelf, category),
        Subject::Category(_, None) => words.on_device.to_owned(),
        Subject::Search(text) => words.quoted(text),
    };
    let start = head(paint, scene, &title);
    tabs(paint, scene);
    if grid.series.is_empty() {
        let is_search = matches!(grid.subject, Subject::Search(_));
        let text = match grid.trouble {
            Some((server, notice)) => {
                let server = state.server_among(server);
                return alone(paint, &trouble(notice, server.as_deref(), words).title);
            }
            None if grid.waiting => words.loading,
            None if is_search => words.nothing_matches,
            None => words.nothing_here,
        };
        return alone(paint, text);
    }
    let seen = ROWS * COLUMNS;
    scene.list.cut(grid.series.len(), seen);
    let first = scene.list.at * seen;
    let height = (foot(paint) - start) / ROWS as i32;
    // A search tells where each was found.
    let found_in = |series: &Series| match &grid.subject {
        Subject::Search(_) => state.server_among(series.key.shelf),
        Subject::Category(..) => None,
    };
    let told = |series: &Series| {
        let known = [found_in(series).unwrap_or_default(), series.signature()];
        let known: Vec<String> = known.into_iter().filter(|it| !it.is_empty()).collect();
        known.join(" · ")
    };
    let is_told = |series: &Series| !told(series).is_empty();
    let lines = if grid.series.iter().any(is_told) {
        2
    } else {
        1
    };
    let cards = grid.series.iter().enumerate().skip(first).take(seen);
    for (place, (index, series)) in cards.enumerate() {
        let top = start + height * (place / COLUMNS) as i32;
        let mut place = card_place(paint, place % COLUMNS, top);
        // What is left of the row is for the title.
        place.height = height - paint.px(12 + 44 * lines + 18);
        let one = Card::Series(series, told(series));
        card(paint, scene, place, &one, lines, Action::Choose(0, index));
    }
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
}
