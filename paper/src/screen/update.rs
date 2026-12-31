//! A newer version of Paper: what it brings, and how far it is.

use std::ops::Range;

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;

use super::Scene;
use super::parts::{foot, label, pages, tabs};
use super::settings::leaf;
use crate::action::Action;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::update::{Found, Standing, THIS_VERSION, VERSION};
use crate::words::Words;

/// Between a button and what is beside it.
const BESIDE: i32 = 36;

/// What the settings tell of it.
pub fn told(standing: &Standing, words: &Words) -> String {
    match standing {
        Standing::Failed(version) => words.has_not_started(version),
        _ => THIS_VERSION.to_owned(),
    }
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    match scene.update {
        Some(standing @ (Standing::Found(found) | Standing::Ready(found))) => {
            let place = version(paint, scene, found);
            let pill = label(words.update_now, true);
            let left = paint.pill(place, pill, Action::Update).right();
            let told = match standing {
                Standing::Ready(_) => words.copied.to_owned(),
                _ => words.size_of(found.release.size),
            };
            beside(paint, (left, place.1), &told, BUTTON);
            news(paint, scene, found, place.1);
        }
        Some(Standing::Fetching(found, share)) => {
            let place = version(paint, scene, found);
            let pill = label(words.cancel, false);
            let left = paint.pill(place, pill, Action::NoUpdate).right();
            beside(paint, (left, place.1), &words.fetched(*share), BUTTON / 2);
            let left = left + paint.px(BESIDE);
            let width = paint.canvas.bounds().width - paint.px(SIDE) - left;
            let top = place.1 + paint.px(BUTTON * 2 / 3);
            paint.bar((left, top), width, f64::from(*share) / 100.0);
            news(paint, scene, found, place.1);
        }
        Some(Standing::NotFetched(found)) => {
            let place = version(paint, scene, found);
            let pill = label(words.try_again, false);
            let left = paint.pill(place, pill, Action::Update).right() + paint.px(BESIDE);
            let width = paint.canvas.bounds().width - paint.px(SIDE) - left;
            let line = paint.look(Size::Caption, FADED).line;
            let lines = paint.count_lines(words.update_failed, Size::Caption, width, 3);
            let (height, button) = (lines * line, paint.px(BUTTON));
            let told = Rect::new(left, place.1 + (button - height) / 2, width, height);
            paint.text(words.update_failed, Size::Caption, FADED, told);
            news(paint, scene, found, place.1);
        }
        Some(Standing::Looking) => alone(paint, scene, words.searching, None),
        Some(Standing::NotFound) => {
            let again = label(words.try_again, false);
            alone(paint, scene, words.update_not_found, Some(again));
        }
        Some(Standing::Failed(version)) => {
            let told = [words.has_not_started(version), words.is_back(VERSION)].join(" ");
            alone(paint, scene, &told, Some(label(words.try_again, false)));
        }
        Some(Standing::Unknown) => {
            let look = label(words.search_now, false);
            alone(paint, scene, THIS_VERSION, Some(look));
        }
        Some(Standing::Newest) | None => {
            let told = [THIS_VERSION, words.newest].join(". ");
            alone(paint, scene, &told, None);
        }
    }
    tabs(paint, scene);
}

/// Which version it is. Tells where its button goes.
fn version(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, found: &Found) -> (i32, i32) {
    let title = format!("Paper {}", found.release.version);
    let top = leaf(paint, scene, &title, scene.words.system);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let caption = paint.look(Size::Caption, FADED).line;
    // Right under the title.
    let place = Rect::new(side, top - paint.px(20), width, caption);
    paint.line(THIS_VERSION, Size::Caption, FADED, place, Align::Left);
    (side, place.bottom() + paint.px(36))
}

/// What is new in it, under its button, in as many pages as it takes.
fn news(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, found: &Found, button: i32) {
    let (side, mark, gap) = (paint.px(SIDE), paint.px(40), paint.px(20));
    let width = paint.canvas.bounds().width - 2 * side;
    let rule = button + paint.px(BUTTON + 36);
    paint.rule(Rect::new(side, rule, width, 0));
    let mut top = rule + paint.px(36);
    let end = foot(paint);
    let line = paint.look(Size::Body, BLACK).line;
    let heights = found.news.iter().map(|sentence| {
        let lines = paint.count_lines(sentence, Size::Body, width - mark, usize::MAX);
        lines * line + gap
    });
    let heights: Vec<i32> = heights.collect();
    let parts = parts(&heights, end - top);
    scene.list.cut(parts.len(), 1);
    let seen = parts.get(scene.list.at).cloned().unwrap_or_default();
    for (sentence, height) in found.news[seen.clone()].iter().zip(&heights[seen]) {
        let place = Rect::new(side, top, mark, line);
        paint.line("•", Size::Body, BLACK, place, Align::Left);
        let place = Rect::new(side + mark, top, width - mark, height - gap);
        paint.text(sentence, Size::Body, BLACK, place);
        top += height;
    }
    pages(paint, end, *scene.list, scene.words);
}

/// Those that fit in this room, then the next ones, for all of these heights.
fn parts(heights: &[i32], room: i32) -> Vec<Range<usize>> {
    let (mut parts, mut start, mut used) = (Vec::new(), 0, 0);
    for (at, height) in heights.iter().enumerate() {
        if at > start && used + height > room {
            parts.push(start..at);
            (start, used) = (at, 0);
        }
        used += height;
    }
    parts.push(start..heights.len());
    parts
}

fn beside(paint: &mut Painter<'_, Action>, (left, top): (i32, i32), told: &str, height: i32) {
    let left = left + paint.px(BESIDE);
    let width = paint.canvas.bounds().width - paint.px(SIDE) - left;
    let place = Rect::new(left, top, width, paint.px(height));
    paint.middle_line(told, Size::Caption, FADED, place);
}

/// Without any version to show.
fn alone(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, told: &str, again: Option<Pill<'_>>) {
    let words = scene.words;
    let top = leaf(paint, scene, words.update, words.system) + paint.px(8);
    let side = paint.px(SIDE);
    let line = paint.look(Size::Body, BLACK).line;
    let place = Rect::new(side, top, paint.canvas.bounds().width - 2 * side, 5 * line);
    let used = paint.text(told, Size::Body, BLACK, place);
    let mut top = top + used + paint.px(56);
    if let Some(again) = again {
        top = paint.pill((side, top), again, Action::Update).bottom() + paint.px(28);
    }
    let is_busy = matches!(scene.update, Some(Standing::Looking));
    if let Some(before) = scene.before.filter(|_| !is_busy) {
        let told = words.back_to_version(before);
        let pill = Pill {
            icon: Some("arrow-counter-clockwise"),
            ..label(&told, false)
        };
        paint.pill((side, top), pill, Action::GoBack);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_that_is_new_is_on_a_page() {
        assert_eq!(parts(&[40, 40, 20, 40], 100), [0..3, 3..4]);
        assert_eq!(parts(&[40, 40, 40, 90, 20], 100), [0..2, 2..3, 3..4, 4..5]);
        assert_eq!(parts(&[140, 40], 100), [0..1, 1..2]);
    }
}
