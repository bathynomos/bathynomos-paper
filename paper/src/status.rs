//! The battery, the network and the time, at the top of the screen, and the panel that
//! a finger opens from there.

use bathynomos_ink::canvas::{BLACK, Rect, Shade, WHITE};
use bathynomos_ink::text::Align;

use crate::action::{Action, Gauge, Tab};
use crate::device::{Joining, Light, Network, Status};
use crate::paint::{BUTTON, EDGE, FADED, Painter, Pill, SIDE, Size};
use crate::words::Words;

/// What is under this is not the line at the top any more. A finger that goes down from
/// above it opens the panel.
pub const UNDER: i32 = 104;
/// The top of the buttons under the line.
pub const BUTTONS: i32 = 124;

const ICON: i32 = 48;
/// The mark of what a finger pulls.
const HANDLE: (i32, i32) = (120, 8);

/// The height of the panel, and what it has from top to bottom.
const PANEL: i32 = 936;
const CLOCK: i32 = 40;
const LIGHT: i32 = 160;
const GAUGE: i32 = 190;
const TILES: i32 = 554;
const TILE: i32 = 136;
const BETWEEN: i32 = 24;
/// What is less important, over black.
const FADED_ON_BLACK: Shade = 210;

/// What the line and the panel show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub status: Status,
    pub light: Light,
    pub most_light: u8,
    /// As the reader reads them.
    pub time: String,
    pub date: String,
    /// Whether the panel is.
    pub is_open: bool,
}

const fn battery(status: &Status) -> &'static str {
    match status.battery {
        _ if status.is_charging => "battery-charging",
        None | Some(88..) => "battery-full",
        Some(63..) => "battery-high",
        Some(38..) => "battery-medium",
        Some(13..) => "battery-low",
        Some(_) => "battery-empty",
    }
}

/// The network that the Wi-Fi is on.
pub fn connection(now: &Now, words: &Words) -> String {
    let name = &now.status.network_name;
    match now.status.network {
        Network::Airplane | Network::Off => words.is_off.to_owned(),
        Network::Away => words.not_connected.to_owned(),
        Network::Connected => name
            .as_ref()
            .map_or_else(|| words.connected.to_owned(), |it| words.connected_to(it)),
    }
}

/// What becomes of the network that the reader wants, or the one that the Wi-Fi is on.
pub fn joining(now: &Now, words: &Words) -> String {
    match &now.status.wifi.joining {
        Some((name, Joining::UnderWay)) => words.connecting_to(name),
        Some((_, Joining::Refused)) => words.not_joined.to_owned(),
        None => connection(now, words),
    }
}

/// None when there is nothing to tell.
const fn network(network: Network) -> Option<&'static str> {
    match network {
        Network::Airplane => Some("airplane"),
        Network::Off | Network::Away => None,
        Network::Connected => Some("wifi-high"),
    }
}

/// The network and the battery, to the left of `right`. Tells where they start.
fn state(
    paint: &mut Painter<'_, Action>,
    (now, words): (&Now, &Words),
    size: Size,
    (right, top, height): (i32, i32, i32),
) -> i32 {
    let level = now.status.battery.map(|level| words.percent(level));
    let level = level.unwrap_or_default();
    let width = paint.width(&level, size);
    let mut left = right - width;
    let place = Rect::new(left, top, width, height);
    paint.middle_line(&level, size, BLACK, place);
    let icon = paint.px(ICON);
    let icons = [
        Some((battery(&now.status), 12)),
        network(now.status.network).map(|name| (name, 20)),
    ];
    for (name, gap) in icons.into_iter().flatten() {
        left -= paint.px(gap) + icon;
        paint.icon(name, icon, BLACK, Rect::new(left, top, icon, height));
    }
    left
}

fn handle(paint: &mut Painter<'_, Action>, top: i32) {
    let (width, height) = (paint.px(HANDLE.0), paint.px(HANDLE.1));
    let left = (paint.canvas.bounds().width - width) / 2;
    let place = Rect::new(left, top, width, height);
    paint.canvas.round(place, height / 2, BLACK);
}

/// At the top of the pages that are not those of a book.
pub fn line(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    let (width, side) = (paint.canvas.bounds().width, paint.px(SIDE));
    let (top, height) = (paint.px(26), paint.px(80));
    handle(paint, paint.px(14));
    let time = Rect::new(side, top, paint.width(&now.time, Size::Body), height);
    paint.middle_line(&now.time, Size::Body, BLACK, time);
    let left = time.right() + paint.px(24);
    let start = state(
        paint,
        (now, words),
        Size::Caption,
        (width - side, top, height),
    );
    let date = Rect::new(left, top, start - paint.px(24) - left, height);
    paint.middle_line(&now.date, Size::Caption, FADED, date);
    paint.answer(Rect::new(0, 0, width, paint.px(UNDER)), Action::Panel);
}

/// The same in one button, over the page of a book.
pub fn button(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    let time = paint.width(&now.time, Size::Caption);
    let (top, height, inside) = (paint.px(28), paint.px(76), paint.px(28));
    let right = paint.canvas.bounds().right() - paint.px(SIDE);
    let level = now.status.battery.map(|level| words.percent(level));
    let level = paint.width(&level.unwrap_or_default(), Size::Caption);
    let icons = 2 * paint.px(ICON) + paint.px(12 + 20);
    let width = 2 * inside + icons + level + paint.px(24) + time;
    let rect = Rect::new(right - width, top, width, height);
    paint.frame(rect, false);
    let clock = Rect::new(rect.right() - inside - time, top, time, height);
    paint.middle_line(&now.time, Size::Caption, BLACK, clock);
    let end = clock.x - paint.px(24);
    state(paint, (now, words), Size::Caption, (end, top, height));
    paint.answer(rect, Action::Panel);
}

/// One line tells a light and how far it goes, and the other changes it.
fn light(
    paint: &mut Painter<'_, Action>,
    (icon, label, gauge): (&str, &str, Gauge),
    (step, most): (u8, u8),
    (top, width): (i32, i32),
    words: &Words,
) {
    let row = Rect::new(paint.px(SIDE), top, width, paint.px(52));
    paint.labelled(icon, label, row);
    let level = words.number(step.into());
    paint.line(&level, Size::Body, FADED, row, Align::Right);
    let icon = |name| Pill {
        icon: Some(name),
        ..Pill::default()
    };
    let (button, gap) = (paint.px(BUTTON), paint.px(24));
    let top = row.bottom() + paint.px(10);
    paint.pill((row.x, top), icon("minus"), Action::Dimmer(gauge));
    let right = row.right() - button;
    paint.pill((right, top), icon("plus"), Action::Lighter(gauge));
    let left = row.x + button + gap;
    let blocks = Rect::new(left, top, right - gap - left, button);
    let share = f64::from(step) / f64::from(most);
    paint.blocks(blocks, share, Action::Light(gauge));
}

/// Something that the panel turns on, or does.
struct Tile<'a> {
    icon: &'static str,
    title: &'static str,
    detail: Option<&'a str>,
    is_on: bool,
    action: Action,
}

fn tile(paint: &mut Painter<'_, Action>, rect: Rect, tile: &Tile<'_>) {
    let (inside, ink, faded) = if tile.is_on {
        (BLACK, WHITE, FADED_ON_BLACK)
    } else {
        (WHITE, BLACK, FADED)
    };
    let (radius, edge) = (paint.px(32), paint.px(EDGE).max(1));
    paint.canvas.framed(rect, radius, edge, inside);
    let (padding, icon) = (paint.px(36), paint.px(56));
    let place = Rect::new(rect.x + padding, rect.y, icon, rect.height);
    paint.icon(tile.icon, icon, ink, place);
    let left = place.right() + paint.px(28);
    let text = Rect::new(left, rect.y, rect.right() - padding - left, rect.height);
    if let Some(detail) = tile.detail {
        let top = Rect::new(text.x, rect.y + paint.px(20), text.width, paint.px(52));
        paint.line(tile.title, Size::Body, ink, top, Align::Left);
        let under = Rect::new(text.x, top.bottom(), text.width, paint.px(44));
        paint.line(detail, Size::Caption, faded, under, Align::Left);
    } else {
        paint.middle_line(tile.title, Size::Body, ink, text);
    }
    paint.answer(rect, tile.action);
}

/// Over all the rest, from the top of the screen.
pub fn panel(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    let screen = paint.canvas.bounds();
    // Anywhere else closes it.
    paint.answer(screen, Action::Panel);
    let side = paint.px(SIDE);
    let rect = Rect::new(0, 0, screen.width, paint.px(PANEL));
    let (radius, edge) = (paint.px(48), paint.px(4).max(1));
    // Its sides and its top are past those of the screen.
    let sheet = Rect::new(-edge, -radius, rect.width + 2 * edge, rect.height + radius);
    paint.canvas.framed(sheet, radius, edge, WHITE);
    paint.answer(rect, Action::Nothing);

    let (top, line) = (paint.px(CLOCK), paint.px(76));
    let width = paint.width(&now.time, Size::Title);
    let time = Rect::new(side, top, width, line);
    paint.line(&now.time, Size::Title, BLACK, time, Align::Left);
    let end = (screen.width - side, top, line);
    let start = state(paint, (now, words), Size::Body, end);
    let left = time.right() + paint.px(28);
    let date = Rect::new(left, top, start - paint.px(24) - left, line);
    paint.middle_line(&now.date, Size::Body, FADED, date);

    let width = screen.width - 2 * side;
    let mut top = paint.px(LIGHT);
    let gauges = [
        ("sun", words.brightness, Gauge::Brightness),
        ("moon", words.warmth, Gauge::Warmth),
    ];
    for (icon, label, gauge) in gauges {
        if let Some(step) = now.light.step(gauge) {
            let steps = (step, now.most_light);
            light(paint, (icon, label, gauge), steps, (top, width), words);
            top += paint.px(GAUGE);
        }
    }

    let wifi = match (now.status.network, &now.status.network_name) {
        (Network::Connected, Some(name)) => name.clone(),
        _ => connection(now, words),
    };
    let is_airplane = now.status.network == Network::Airplane;
    let tiles = [
        Tile {
            icon: "wifi-high",
            title: words.wifi,
            detail: Some(&wifi),
            is_on: matches!(now.status.network, Network::Away | Network::Connected),
            action: Action::Wifi,
        },
        Tile {
            icon: "airplane",
            title: words.airplane,
            detail: Some(if is_airplane {
                words.is_on
            } else {
                words.is_off
            }),
            is_on: is_airplane,
            action: Action::Airplane,
        },
        Tile {
            icon: "power",
            title: words.sleep,
            detail: None,
            is_on: false,
            action: Action::Sleep,
        },
        Tile {
            icon: "gear-six",
            title: words.settings,
            detail: None,
            is_on: false,
            action: Action::Tab(Tab::Settings),
        },
    ];
    let (gap, height) = (paint.px(BETWEEN), paint.px(TILE));
    let wide = (width - gap) / 2;
    for (at, one) in tiles.iter().enumerate() {
        let (column, row) = (at as i32 % 2, at as i32 / 2);
        let left = side + column * (wide + gap);
        let top = paint.px(TILES) + row * (height + gap);
        tile(paint, Rect::new(left, top, wide, height), one);
    }
    handle(paint, rect.bottom() - paint.px(34));
}

/// Said over a page once the battery is nearly empty.
pub fn low_battery(paint: &mut Painter<'_, Action>, level: u8, words: &Words) {
    let text = words.low_battery(level);
    let (icon, gap) = (paint.px(56), paint.px(16));
    let width = paint.width(&text, Size::Body);
    let whole = 2 * paint.px(40) + icon + gap + width;
    let left = (paint.canvas.bounds().width - whole) / 2;
    let rect = Rect::new(left, paint.px(40), whole, paint.px(100));
    paint.frame(rect, false);
    let place = Rect::new(left + paint.px(40), rect.y, icon, rect.height);
    paint.icon("battery-low", icon, BLACK, place);
    let place = Rect::new(place.right() + gap, rect.y, width, rect.height);
    paint.middle_line(&text, Size::Body, BLACK, place);
    paint.answer(rect, Action::Notice);
}

#[cfg(test)]
mod tests {
    use bathynomos_ink::text::Writer;
    use bathynomos_reader_core::novel::MANROPE;

    use super::*;
    use crate::device::Wifi;
    use crate::words::Language;

    /// What answers from the top of the panel with this light to its bottom, once each.
    fn answers(light: Light, most_light: u8) -> Vec<Action> {
        let now = Now {
            status: Status {
                battery: Some(80),
                is_charging: false,
                network: Network::Away,
                network_name: None,
                wifi: Wifi::default(),
            },
            light,
            most_light,
            time: "12:00".to_owned(),
            date: String::new(),
            is_open: true,
        };
        #[expect(clippy::unwrap_used)]
        let mut writer = Writer::new([MANROPE.into()]).unwrap();
        let mut paint = Painter::new((1236, 1648), &mut writer);
        panel(&mut paint, &now, Language::English.words());
        let (_, places) = paint.finish();
        let down = (0..1648).filter_map(|y| places.at(100, y));
        let mut answers: Vec<_> = down.map(|(_, action)| *action).collect();
        answers.retain(|action| !matches!(action, Action::Nothing | Action::Panel));
        answers.dedup();
        answers
    }

    #[test]
    fn a_light_of_one_colour_has_no_warmth_to_change() {
        let mut light = Light {
            brightness: 50,
            warmth: Some(100),
        };
        let tiles = [Action::Wifi, Action::Sleep];
        let brightness = Action::Dimmer(Gauge::Brightness);
        let all = [[brightness, Action::Dimmer(Gauge::Warmth)], tiles].concat();
        assert_eq!(answers(light, 100), all);
        light.warmth = None;
        let all = [&[brightness][..], &tiles].concat();
        assert_eq!(answers(light, 100), all);
    }
}
