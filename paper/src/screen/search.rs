//! The series that a search found.

use bathynomos_reader_core::shelf::Series;
use bathynomos_reader_core::state::Grid;

use super::Scene;
use super::parts::{COLUMNS, Card, alone, card, card_place, foot, head, pages, tabs, trouble};
use crate::action::Action;
use crate::paint::Painter;

/// How many rows are on the screen.
const ROWS: usize = 2;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, grid: &Grid, text: &str) {
    let (state, words) = (scene.state, scene.words);
    let start = head(paint, scene, &words.quoted(text));
    tabs(paint, scene);
    if grid.series.is_empty() {
        let text = match grid.trouble {
            Some((server, notice)) => {
                let server = state.server_among(server);
                return alone(paint, &trouble(notice, server.as_deref(), words).title);
            }
            None if grid.waiting => words.loading,
            None => words.nothing_matches,
        };
        return alone(paint, text);
    }
    let seen = ROWS * COLUMNS;
    scene.list.cut(grid.series.len(), seen);
    let first = scene.list.at * seen;
    let height = (foot(paint) - start) / ROWS as i32;
    // Where each was found is told.
    let told = |series: &Series| {
        let found_in = state.server_among(series.key.shelf);
        let known = [found_in.unwrap_or_default(), series.signature()];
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
