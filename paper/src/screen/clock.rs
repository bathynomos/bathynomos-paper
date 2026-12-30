//! The date and the time, and where the reader is.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use jiff::Zoned;

use super::Scene;
use super::choices::choices;
use super::parts::{Answer, entry, tabs};
use super::settings::leaf;
use crate::action::{Action, Leaf, Switch};
use crate::clock::Part;
use crate::paint::{BUTTON, FADED, Painter, Size, icon_only};
use crate::zones::{self, Region};

/// The middle of what turns, from the left of the screen, and what is between.
const TURNED: [(Part, i32); 4] = [
    (Part::Hour, 288),
    (Part::Minute, 488),
    (Part::Day, 748),
    (Part::Month, 948),
];
const BETWEEN: [(&str, i32); 2] = [(":", 388), ("/", 848)];
const LABEL: i32 = 32;
const ABOVE: i32 = 96;
const NUMBER: i32 = 110;
/// How far its buttons are from the middle of the year.
const BESIDE: i32 = 172;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, options) = (scene.words, scene.options);
    let top = leaf(paint, scene, words.date_and_time, words.locale);
    let told = (words.network_time, "");
    let switch = Action::Switch(Switch::NetworkTime);
    let answer = (Answer::Switch(options.is_on_network_time), switch);
    let top = entry(paint, top, told, answer);
    if !options.is_on_network_time {
        turned(paint, scene, top);
    }
    tabs(paint, scene);
}

fn turned(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, top: i32) {
    let (words, time) = (scene.words, scene.time);
    let button = paint.px(BUTTON);
    let line = paint.look(Size::Caption, FADED).line;
    let label = top + paint.px(LABEL);
    for (text, middle) in [(words.time, 388), (words.day_and_month, 848)] {
        centred(paint, text, (Size::Caption, FADED), (middle, label, line));
    }
    let up = top + paint.px(ABOVE);
    let number = up + button;
    let height = paint.px(NUMBER);
    for (part, middle) in TURNED {
        let left = paint.px(middle) - button / 2;
        paint.pill((left, up), icon_only("plus"), Action::Clock(part, true));
        let value = two_digits(time, part);
        centred(
            paint,
            &value,
            (Size::Title, BLACK),
            (middle, number, height),
        );
        let down = (left, number + height);
        paint.pill(down, icon_only("minus"), Action::Clock(part, false));
    }
    for (text, middle) in BETWEEN {
        centred(paint, text, (Size::Title, BLACK), (middle, number, height));
    }

    let label = number + height + button + paint.px(48);
    centred(
        paint,
        words.year,
        (Size::Caption, FADED),
        (618, label, line),
    );
    let row = label + line + paint.px(8);
    let year = time.year().to_string();
    centred(paint, &year, (Size::Title, BLACK), (618, row, button));
    for (name, middle, is_up) in [
        ("caret-left", 618 - BESIDE, false),
        ("caret-right", 618 + BESIDE, true),
    ] {
        let left = paint.px(middle) - button / 2;
        paint.pill(
            (left, row),
            icon_only(name),
            Action::Clock(Part::Year, is_up),
        );
    }
}

fn two_digits(time: &Zoned, part: Part) -> String {
    let value = match part {
        Part::Hour => time.hour(),
        Part::Minute => time.minute(),
        Part::Day => time.day(),
        Part::Month => time.month(),
        Part::Year => return time.year().to_string(),
    };
    format!("{value:02}")
}

/// A line around this middle, half way down this height.
fn centred(
    paint: &mut Painter<'_, Action>,
    text: &str,
    (size, shade): (Size, u8),
    (middle, top, height): (i32, i32, i32),
) {
    let line = paint.look(size, shade).line;
    let width = paint.width(text, size) + paint.px(4);
    let left = paint.px(middle) - width / 2;
    let place = Rect::new(left, top + (height - line) / 2, width, line);
    paint.line(text, size, shade, place, Align::Middle);
}

pub fn regions(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let top = leaf(paint, scene, words.time_zone, words.locale);
    let mut regions = Region::ALL.map(|it| (words.region(it), Action::Leaf(Leaf::Cities(it))));
    regions.sort_by_key(|(name, _)| *name);
    choices(paint, scene, top, &regions, None);
}

pub fn cities(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, region: Region) {
    let words = scene.words;
    let top = leaf(paint, scene, words.region(region), words.time_zone);
    let zone = scene.time.time_zone().iana_name();
    let cities = zones::cities(region, words.language());
    let current = cities.iter().position(|it| Some(it.zone) == zone);
    let cities = cities.iter().map(|it| (it.name, Action::Zone(it.zone)));
    choices(paint, scene, top, &cities.collect::<Vec<_>>(), current);
}
