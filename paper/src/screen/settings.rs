//! What the reader can change of the whole application.

use bathynomos_reader_core::state::Setting;

use super::parts::{Answer, back, entry, head, tabs, titled};
use super::{Scene, clock, update, wifi};
use crate::action::{Action, Leaf, Switch};
use crate::paint::{Painter, Pill, SIDE};
use crate::status;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    match scene.leaf {
        Some(Leaf::Wifi) => return wifi::draw(paint, scene),
        Some(Leaf::Clock) => return clock::draw(paint, scene),
        Some(Leaf::Regions) => return clock::regions(paint, scene),
        Some(Leaf::Cities(region)) => return clock::cities(paint, scene, region),
        Some(Leaf::Reading) => return reading(paint, scene),
        Some(Leaf::Update) => return update::draw(paint, scene),
        None => {}
    }
    let top = head(paint, scene, words.settings);
    let names = scene.state.server_names();
    let (detail, answer) = if names.is_empty() {
        (words.server_detail.to_owned(), Answer::Button(words.link))
    } else {
        (names.join(", "), Answer::Open)
    };
    let settings = scene.state.settings();
    let row = settings
        .iter()
        .position(|it| *it == Setting::Servers)
        .unwrap_or_default();
    let choose = Action::Choose(row, 0);
    let bottom = entry(paint, top, (words.servers, &detail), (answer, choose));
    let told = (words.wifi, &*status::connection(scene.now, words));
    let open = (Answer::Open, Action::Leaf(Leaf::Wifi));
    let bottom = entry(paint, bottom, told, open);
    let now = format!("{}, {}", scene.now.date, scene.now.time);
    let open = (Answer::Open, Action::Leaf(Leaf::Clock));
    let bottom = entry(paint, bottom, (words.date_and_time, &now), open);
    let told = (words.patience, &*words.sleep_after(scene.options.patience));
    let beside = scene.options.patience_beside();
    let steps = Answer::Steps(Action::Patience(false), beside.map(|it| it.is_some()));
    let change = (steps, Action::Patience(true));
    let bottom = entry(paint, bottom, told, change);
    let told = (words.reading, words.reading_detail);
    let open = (Answer::Open, Action::Leaf(Leaf::Reading));
    let mut bottom = entry(paint, bottom, told, open);
    if let Some(standing) = scene.update {
        let told = (words.update, &*update::told(standing, words));
        let open = (Answer::Open, Action::Leaf(Leaf::Update));
        bottom = entry(paint, bottom, told, open);
    }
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
    let mut top = leaf(paint, scene, words.reading, words.settings);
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

/// The way back to the page above, and the title of this page of the settings. Tells
/// where it ends.
pub fn leaf(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, title: &str, above: &str) -> i32 {
    status::line(paint, scene.now, scene.words);
    let top = back(paint, above) + paint.px(36);
    titled(paint, top, title)
}
