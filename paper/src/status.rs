//! The battery, the network and the time, at the top of the screen, and the controls
//! under them, over a page or over that of a book.

use bathynomos_ink::canvas::{BLACK, Rect};
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::action::{Action, Gauge, Tab};
use crate::device::{Bluetooth, Device, Joining, Light, Link, Network, Status};
use crate::paint::{BETWEEN, BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::screen::sheet;
use crate::words::Words;

/// What is under this is not the line at the top any more.
const UNDER: i32 = 104;
/// The top of the buttons under the line.
pub const BUTTONS: i32 = 124;

const ICON: i32 = 48;

/// The controls: the top of the first light, and from one to the next.
const LIGHT: i32 = BUTTONS + BUTTON + 28;
const GAUGE: i32 = BUTTON + 24;
/// As many as the steps of a light have, on most e-readers.
const BLOCKS: i32 = 24;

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

impl Now {
    /// Before it tells the time.
    pub fn of(device: &impl Device) -> Self {
        Self {
            status: device.status(),
            light: device.light(),
            most_light: device.most_light(),
            time: String::new(),
            date: String::new(),
            is_open: false,
        }
    }

    pub fn tell_time(&mut self, words: &Words, zone: &TimeZone) -> Zoned {
        let now = Timestamp::now().to_zoned(zone.clone());
        self.time = now.strftime("%H:%M").to_string();
        self.date = words.date(now.date());
        now
    }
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

/// What Bluetooth does, for what the reader wants of it or else for what it is connected to.
pub fn bluetooth(bluetooth: &Bluetooth, words: &Words) -> String {
    let at = |link| bluetooth.found.iter().find(|it| it.link == link);
    if bluetooth.has_failed {
        words.not_turned_on.to_owned()
    } else if !bluetooth.is_on {
        words.is_off.to_owned()
    } else if let Some(wanted) = at(Link::UnderWay) {
        words.connecting_to(&wanted.name)
    } else if let Some(connected) = at(Link::Connected) {
        words.connected_to(&connected.name)
    } else if bluetooth.is_searching {
        words.searching.to_owned()
    } else {
        words.is_on.to_owned()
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
    let network = network(now.status.network);
    let has_bluetooth = now.status.bluetooth.as_ref().is_some_and(|it| it.is_on);
    let icons = [
        Some((Some(battery(&now.status)), 12)),
        // Bluetooth, on its left, does not move as it comes and goes.
        (network.is_some() || has_bluetooth).then_some((network, 20)),
        has_bluetooth.then_some((Some("bluetooth"), 20)),
    ];
    for (name, gap) in icons.into_iter().flatten() {
        left -= paint.px(gap) + icon;
        if let Some(name) = name {
            paint.icon(name, icon, BLACK, Rect::new(left, top, icon, height));
        }
    }
    left
}

/// At the top of the pages that are not those of a book.
pub fn line(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    let (width, side) = (paint.canvas.bounds().width, paint.px(SIDE));
    let (top, height) = (paint.px(26), paint.px(80));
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

/// A light, how far it goes, and what changes it.
pub fn light(
    paint: &mut Painter<'_, Action>,
    (icon, gauge): (&str, Gauge),
    (step, most): (u8, u8),
    top: i32,
    words: &Words,
) {
    let (side, button, gap) = (paint.px(SIDE), paint.px(BUTTON), paint.px(24));
    let width = paint.canvas.bounds().width - 2 * side;
    let row = Rect::new(side, top, width, button);
    let size = paint.px(ICON);
    paint.icon(icon, size, BLACK, Rect::new(row.x, top, size, button));
    // As wide for all steps, so that nothing beside it moves.
    let number = paint.width(&words.number(most.into()), Size::Body);
    let place = Rect::new(row.right() - number, top, number, button);
    let told = words.number(step.into());
    let left = row.right() - paint.width(&told, Size::Body);
    paint.middle_line(
        &told,
        Size::Body,
        BLACK,
        Rect::new(left, top, number, button),
    );
    let less = paint.pill(
        (row.x + size + gap, top),
        icon_only("minus"),
        Action::Dimmer(gauge),
    );
    let more = place.x - gap - button;
    paint.pill((more, top), icon_only("plus"), Action::Lighter(gauge));
    let left = less.right() + gap;
    let blocks = Rect::new(left, top, more - gap - left, button);
    let share = f64::from(step) / f64::from(most);
    paint.blocks(blocks, (share, BLOCKS), Action::Light(gauge));
}

/// Those that the device has, with their icons and their steps.
pub fn gauges(now: &Now) -> impl Iterator<Item = (&'static str, Gauge, u8)> + Clone {
    let gauges = [("sun", Gauge::Brightness), ("thermometer", Gauge::Warmth)];
    let light = now.light;
    let gauges = gauges.map(|(icon, gauge)| light.step(gauge).map(|step| (icon, gauge, step)));
    gauges.into_iter().flatten()
}

/// The time, the battery, the network and the light, at the top of the screen, over a
/// page or over that of a book. What is at the left of its buttons is the caller's.
pub fn controls(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    let gauges = gauges(now);
    let screen = paint.canvas.bounds();
    let height = paint.px(LIGHT) + gauges.clone().count() as i32 * paint.px(GAUGE);
    sheet(paint, Rect::new(0, 0, screen.width, height));
    line(paint, now, words);
    let network = now.status.network;
    let buttons = [
        (
            "wifi-high",
            matches!(network, Network::Away | Network::Connected),
            Action::Wifi,
        ),
        ("airplane", network == Network::Airplane, Action::Airplane),
        ("moon", false, Action::Sleep),
        ("gear-six", false, Action::Tab(Tab::Settings)),
    ];
    let step = paint.px(BUTTON + BETWEEN);
    let mut left = screen.width - paint.px(SIDE - BETWEEN) - buttons.len() as i32 * step;
    for (icon, is_on, action) in buttons {
        let pill = Pill {
            is_on,
            ..icon_only(icon)
        };
        paint.pill((left, paint.px(BUTTONS)), pill, action);
        left += step;
    }
    for (at, (icon, gauge, step)) in (0..).zip(gauges) {
        let top = paint.px(LIGHT + at * GAUGE);
        light(paint, (icon, gauge), (step, now.most_light), top, words);
    }
}

/// The controls over a page that is not that of a book.
pub fn panel(paint: &mut Painter<'_, Action>, now: &Now, words: &Words) {
    // Anywhere else closes it.
    paint.answer(paint.canvas.bounds(), Action::Panel);
    controls(paint, now, words);
    if matches!(now.status.network, Network::Away | Network::Connected) {
        let (top, height) = (paint.px(BUTTONS), paint.px(BUTTON));
        let width = paint.canvas.bounds().width / 2 - paint.px(SIDE);
        let place = Rect::new(paint.px(SIDE), top, width, height);
        paint.middle_line(&connection(now, words), Size::Body, FADED, place);
    }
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
                bluetooth: None,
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
        let down = (0..1648).filter_map(|y| places.at(150, y));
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
        let brightness = Action::Dimmer(Gauge::Brightness);
        let both = [brightness, Action::Dimmer(Gauge::Warmth)];
        assert_eq!(answers(light, 100), both);
        light.warmth = None;
        assert_eq!(answers(light, 100), [brightness]);
    }
}
