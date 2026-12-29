//! What the reader can change of the whole application.

use bathynomos_reader_core::state::Setting;

use super::Scene;
use super::parts::{Answer, back, entry, head, tabs, titled};
use crate::action::{Action, Leaf, Switch};
use crate::paint::{Painter, Pill, SIDE};
use crate::status;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    if let Some(Leaf::Reading) = scene.leaf {
        return reading(paint, scene);
    }
    let top = head(paint, scene, words.settings);
    let names = scene.state.server_names();
    let (detail, answer) = if names.is_empty() {
        (words.server_detail.to_owned(), words.link)
    } else {
        (names.join(", "), words.open)
    };
    let settings = scene.state.settings();
    let row = settings
        .iter()
        .position(|it| *it == Setting::Servers)
        .unwrap_or_default();
    let choose = Action::Choose(row, 0);
    let bottom = entry(
        paint,
        top,
        (words.servers, &detail),
        (Answer::Button(answer), choose),
    );
    let told = (words.reading, words.reading_detail);
    let open = (Answer::Button(words.open), Action::Leaf(Leaf::Reading));
    let bottom = entry(paint, bottom, told, open);
    let quit = Pill {
        icon: Some("power"),
        label: Some(words.quit),
        ..Pill::default()
    };
    let place = (paint.px(SIDE), bottom + paint.px(48));
    paint.pill(place, quit, Action::Quit);
    tabs(paint, scene);
}

/// Where one is in a book, and what tells it.
fn reading(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, options) = (scene.words, scene.options);
    let mut top = leaf(paint, scene, words.reading);
    let is_printed = scene.state.preferences().text.is_printed;
    for (told, is_on, switch) in [
        (
            (words.cover_first, words.cover_first_detail),
            options.cover,
            Switch::Cover,
        ),
        (
            (words.chapter_line, words.chapter_line_detail),
            options.chapters,
            Switch::Chapters,
        ),
        (
            (words.book_line, words.book_line_detail),
            options.line,
            Switch::Line,
        ),
        (
            (words.printed, words.printed_detail),
            is_printed,
            Switch::Printed,
        ),
    ] {
        let answer = (Answer::Switch(is_on), Action::Switch(switch));
        top = entry(paint, top, told, answer);
    }
    tabs(paint, scene);
}

/// The way back to the settings, and the title of this page of them. Tells where it
/// ends.
fn leaf(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, title: &str) -> i32 {
    status::line(paint, scene.now, scene.words);
    let top = back(paint, scene.words.settings) + paint.px(36);
    titled(paint, top, title)
}
