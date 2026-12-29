//! The date and the time, and where the reader is.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use jiff::Zoned;

use super::Scene;
use super::parts::{Answer, entry, foot, pages, tabs};
use super::settings::leaf;
use crate::action::{Action, Leaf, Switch};
use crate::clock::Part;
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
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

/// The height of the line of a city, and what is between the two columns.
const LINE: i32 = 116;
const GAP: i32 = 56;
const CHECK: i32 = 44;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, options) = (scene.words, scene.options);
    let top = leaf(paint, scene, words.date_and_time, words.settings);
    let told = (words.network_time, words.network_time_detail);
    let switch = Action::Switch(Switch::NetworkTime);
    let answer = (Answer::Switch(options.is_on_network_time), switch);
    let top = entry(paint, top, told, answer);
    let zone = scene.time.time_zone().iana_name();
    let zone = zone.map_or(words.zone_of_device, |it| zones::name(it, words.language()));
    let told = (words.time_zone, zone);
    let change = (Answer::Button(words.change), Action::Leaf(Leaf::Regions));
    let top = entry(paint, top, told, change);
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
        paint.pill((left, up), icon("plus"), Action::Clock(part, true));
        let value = two_digits(time, part);
        centred(
            paint,
            &value,
            (Size::Title, BLACK),
            (middle, number, height),
        );
        let down = (left, number + height);
        paint.pill(down, icon("minus"), Action::Clock(part, false));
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
        paint.pill((left, row), icon(name), Action::Clock(Part::Year, is_up));
    }
}

fn icon(name: &'static str) -> Pill<'static> {
    Pill {
        icon: Some(name),
        ..Pill::default()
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
    let top = leaf(paint, scene, words.time_zone, words.date_and_time);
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

/// In two columns, one after the other.
fn choices(
    paint: &mut Painter<'_, Action>,
    scene: &mut Scene<'_>,
    top: i32,
    all: &[(&str, Action)],
    current: Option<usize>,
) {
    let side = paint.px(SIDE);
    let (height, gap) = (paint.px(LINE), paint.px(GAP));
    let width = (paint.canvas.bounds().width - 2 * side - gap) / 2;
    let foot = foot(paint);
    let lines = ((foot - top) / height).max(1) as usize;
    let seen = 2 * lines;
    scene.list.open_at(current.unwrap_or(0) / seen);
    scene.list.cut(all.len(), seen);
    let first = scene.list.at * seen;
    let check = paint.px(CHECK);
    for column in 0..2 {
        let left = side + column * (width + gap);
        paint.rule(Rect::new(left, top, width, 0));
    }
    for (place, (name, action)) in all.iter().skip(first).take(seen).enumerate() {
        let left = side + (place / lines) as i32 * (width + gap);
        let row = Rect::new(left, top + (place % lines) as i32 * height, width, height);
        let text = Rect::new(row.x, row.y, width - check - paint.px(12), height);
        paint.middle_line(name, Size::Body, BLACK, text);
        if current == Some(first + place) {
            let place = Rect::new(row.right() - check, row.y, check, height);
            paint.icon("check", check, BLACK, place);
        }
        paint.rule(Rect::new(left, row.bottom(), width, 0));
        paint.answer(row, *action);
    }
    pages(paint, foot, *scene.list, scene.words);
    tabs(paint, scene);
}
