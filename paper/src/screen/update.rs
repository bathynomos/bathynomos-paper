//! A newer version of Paper: what it brings, and how far it is.

use std::ops::Range;

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;

use super::Scene;
use super::parts::{foot, label, pages, tabs};
use super::settings::leaf;
use crate::action::Action;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;
use crate::update::{Found, Standing, THIS_VERSION, VERSION, history};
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
            let pill = Pill {
                icon: Some("download-simple"),
                ..label(words.update_now, true)
            };
            let left = paint.pill(place, pill, Action::Update).right();
            let told = match standing {
                Standing::Ready(_) => words.copied.to_owned(),
                _ => words.size_of(found.release.size),
            };
            beside(paint, (left, place.1), &told, BUTTON);
            new_in(paint, scene, found, place.1);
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
            new_in(paint, scene, found, place.1);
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
            new_in(paint, scene, found, place.1);
        }
        Some(Standing::Looking) => this_one(paint, scene, Some(words.searching), None),
        Some(Standing::NotFound) => {
            this_one(
                paint,
                scene,
                Some(words.update_not_found),
                Some(words.try_again),
            );
        }
        Some(Standing::Failed(version)) => {
            let told = [words.has_not_started(version), words.is_back(VERSION)].join(" ");
            this_one(paint, scene, Some(&told), Some(words.try_again));
        }
        Some(Standing::Unknown) => this_one(paint, scene, None, Some(words.search_now)),
        Some(Standing::Newest) | None => this_one(paint, scene, Some(words.newest), None),
    }
    tabs(paint, scene);
}

/// Which version it is. Tells where its button goes.
fn version(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, found: &Found) -> (i32, i32) {
    let title = format!("Paper {}", found.release.version);
    let top = leaf(paint, scene, &title);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let caption = paint.look(Size::Caption, FADED).line;
    // Right under the title.
    let place = Rect::new(side, top - paint.px(20), width, caption);
    paint.line(THIS_VERSION, Size::Caption, FADED, place, Align::Left);
    (side, place.bottom() + paint.px(36))
}

/// What is new in a version that was found, under its button.
fn new_in(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, found: &Found, button: i32) {
    let news: Vec<_> = found.news.iter().map(|it| News::Sentence(it)).collect();
    all_news(paint, scene, &news, button + paint.px(BUTTON + 36));
}

/// A line of what is new.
enum News<'a> {
    /// The version that brought what follows.
    Version(String),
    Sentence(&'a str),
}

/// What is new, from here on, in as many pages as it takes.
fn all_news(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, news: &[News<'_>], rule: i32) {
    let (side, mark, gap) = (paint.px(SIDE), paint.px(40), paint.px(20));
    let width = paint.canvas.bounds().width - 2 * side;
    paint.rule(Rect::new(side, rule, width, 0));
    let mut top = rule + paint.px(36);
    let end = foot(paint);
    let line = paint.look(Size::Body, BLACK).line;
    let heading = paint.look(Size::Heading, BLACK).line;
    let heights = news.iter().map(|it| match it {
        News::Version(_) => gap + heading + gap,
        News::Sentence(sentence) => {
            let lines = paint.count_lines(sentence, Size::Body, width - mark, usize::MAX);
            lines * line + gap
        }
    });
    let heights: Vec<i32> = heights.collect();
    let is_title = |at: usize| matches!(news.get(at), Some(News::Version(_)));
    let parts = parts(&heights, end - top, is_title);
    scene.list.cut(parts.len(), 1);
    let seen = parts.get(scene.list.at).cloned().unwrap_or_default();
    for (it, height) in news[seen.clone()].iter().zip(&heights[seen]) {
        match it {
            News::Version(version) => {
                let place = Rect::new(side, top + gap, width, heading);
                paint.line(version, Size::Heading, BLACK, place, Align::Left);
            }
            News::Sentence(sentence) => {
                let place = Rect::new(side, top, mark, line);
                paint.line("•", Size::Body, BLACK, place, Align::Left);
                let place = Rect::new(side + mark, top, width - mark, height - gap);
                paint.text(sentence, Size::Body, BLACK, place);
            }
        }
        top += height;
    }
    pages(paint, end, *scene.list, scene.words);
}

/// Those that fit in this room, then the next ones, for all of these heights. A title is
/// not left at the end of a page.
fn parts(heights: &[i32], room: i32, is_title: impl Fn(usize) -> bool) -> Vec<Range<usize>> {
    let (mut parts, mut start, mut used) = (Vec::new(), 0, 0);
    for (at, height) in heights.iter().enumerate() {
        let mut needed = *height;
        if is_title(at) {
            needed += heights.get(at + 1).unwrap_or(&0);
        }
        if at > start && used + needed > room {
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

/// The version that runs, without any newer one to show: what it brought, then those that
/// came before it.
fn this_one(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    told: Option<&str>,
    again: Option<&str>,
) {
    let words = scene.words;
    let all = history(words.code());
    let top = leaf(paint, scene, &format!("Paper {VERSION}"));
    let is_busy = matches!(scene.update, Some(Standing::Looking));
    if let Some(before) = scene.before.filter(|_| !is_busy) {
        let told = words.back_to_version(before);
        let pill = Pill {
            icon: Some("arrow-counter-clockwise"),
            ..label(&told, false)
        };
        let left = paint.canvas.bounds().right() - paint.px(SIDE) - paint.pill_width(pill);
        paint.pill((left, paint.px(status::BUTTONS)), pill, Action::GoBack);
    }
    let side = paint.px(SIDE);
    let date = all.first().map(|it| it.date);
    let under: Vec<_> = date.into_iter().chain(told).collect();
    let line = paint.look(Size::Caption, FADED).line;
    let width = paint.canvas.bounds().width - 2 * side;
    let place = Rect::new(side, top - paint.px(20), width, 3 * line);
    let used = paint.text(&under.join(" · "), Size::Caption, FADED, place);
    let mut bottom = place.y + used + paint.px(36);
    if let Some(again) = again {
        let pill = paint.pill((side, bottom), label(again, false), Action::Update);
        bottom = pill.bottom() + paint.px(36);
    }
    let news = all.iter().enumerate().flat_map(|(at, it)| {
        let title = (at > 0).then(|| News::Version(it.version.to_owned()));
        let sentences = it.news.iter().map(|it| News::Sentence(it));
        title.into_iter().chain(sentences)
    });
    all_news(paint, scene, &news.collect::<Vec<_>>(), bottom);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_that_is_new_is_on_a_page() {
        let none = |_| false;
        assert_eq!(parts(&[40, 40, 20, 40], 100, none), [0..3, 3..4]);
        let split = [0..2, 2..3, 3..4, 4..5];
        assert_eq!(parts(&[40, 40, 40, 90, 20], 100, none), split);
        assert_eq!(parts(&[140, 40], 100, none), [0..1, 1..2]);
        assert_eq!(parts(&[40, 40, 20, 40], 100, |at| at == 2), [0..2, 2..4]);
    }
}
