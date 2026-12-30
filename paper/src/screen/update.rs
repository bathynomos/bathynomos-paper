//! A newer version of Paper: what it brings, and how far it is.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;

use super::Scene;
use super::parts::{label, tabs};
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

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    match scene.update {
        Some(standing @ (Standing::Found(found) | Standing::Ready(found))) => {
            let place = version(paint, scene, found, "");
            let pill = label(words.update_now, true);
            let left = paint.pill(place, pill, Action::Update).right();
            let told = match standing {
                Standing::Ready(_) => words.copied.to_owned(),
                _ => words.size_of(found.release.size),
            };
            beside(paint, (left, place.1), &told, BUTTON);
        }
        Some(Standing::Fetching(found, share)) => {
            let place = version(paint, scene, found, "");
            let pill = label(words.cancel, false);
            let left = paint.pill(place, pill, Action::NoUpdate).right();
            beside(paint, (left, place.1), &words.fetched(*share), BUTTON / 2);
            let left = left + paint.px(BESIDE);
            let width = paint.canvas.bounds().width - paint.px(SIDE) - left;
            let top = place.1 + paint.px(BUTTON * 2 / 3);
            paint.bar((left, top), width, f64::from(*share) / 100.0);
        }
        Some(Standing::NotFetched(found)) => {
            let place = version(paint, scene, found, words.update_failed);
            paint.pill(place, label(words.try_again, false), Action::Update);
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

/// What is new in this version, then `detail`. Tells where its button goes.
fn version(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    found: &Found,
    detail: &str,
) -> (i32, i32) {
    let words = scene.words;
    let title = format!("Paper {}", found.release.version);
    let top = leaf(paint, scene, &title, words.system);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let caption = paint.look(Size::Caption, FADED).line;
    // Right under the title.
    let place = Rect::new(side, top - paint.px(20), width, caption);
    paint.line(THIS_VERSION, Size::Caption, FADED, place, Align::Left);
    let mut top = place.bottom() + paint.px(40);
    let line = paint.look(Size::Body, BLACK).line;
    let end = paint.canvas.bounds().bottom() - paint.px(660);
    let mark = paint.px(40);
    for sentence in &found.news {
        let height = paint.count_lines(sentence, Size::Body, width - mark, 3) * line;
        if top + height > end {
            paint.line(
                "…",
                Size::Body,
                BLACK,
                Rect::new(side, top, width, line),
                Align::Left,
            );
            top += line;
            break;
        }
        let place = Rect::new(side, top, mark, line);
        paint.line("•", Size::Body, BLACK, place, Align::Left);
        let place = Rect::new(side + mark, top, width - mark, height);
        top += paint.text(sentence, Size::Body, BLACK, place) + paint.px(20);
    }
    top += paint.px(24);
    paint.rule(Rect::new(side, top, width, 0));
    top += paint.px(36);
    let place = Rect::new(side, top, width, 5 * caption);
    let used = paint.text(detail, Size::Caption, FADED, place);
    (side, top + used + paint.px(48))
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
    if let Some(again) = again {
        let place = (side, top + used + paint.px(56));
        paint.pill(place, again, Action::Update);
    }
}
