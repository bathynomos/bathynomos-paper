//! The battery, the network and the time, at the top of the screen, and the controls
//! under them, over a page or over that of a book.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use jiff::tz::TimeZone;
use jiff::{Timestamp, Zoned};

use crate::action::{Action, Audio, Gauge, Radio, Tab};
use crate::audio::Listening;
use crate::device::{Bluetooth, Device, Joining, Light, Link, Network, Status};
use crate::paint::{BETWEEN, BUTTON, EDGE, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::screen::{chapter, sheet, source, trouble};
use crate::words::Words;

/// What is under this is not the line at the top any more.
const UNDER: i32 = 104;
/// The top of the buttons under the line.
pub const BUTTONS: i32 = 124;

const ICON: i32 = 48;

/// The controls: the top of the first gauge, and from one to the next.
const LIGHT: i32 = BUTTONS + BUTTON + 28;
const GAUGE: i32 = BUTTON + 24;
/// As many as the steps of a light have, on most e-readers.
const BLOCKS: i32 = 24;

/// How far something is that the reader changes by steps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Measure {
    pub gauge: Gauge,
    pub step: u8,
    pub most: u8,
}

/// What the line and the panel show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Now {
    pub status: Status,
    pub light: Light,
    pub most_light: u8,
    pub most_volume: u8,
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
            most_volume: device.most_volume(),
            time: String::new(),
            date: String::new(),
            is_open: false,
        }
    }

    /// `None` for what the device cannot change now.
    pub fn measure(&self, gauge: Gauge) -> Option<Measure> {
        let volume = self.status.bluetooth.as_ref().and_then(|it| it.volume);
        let (step, most) = match gauge {
            Gauge::Brightness => (self.light.brightness, self.most_light),
            Gauge::Warmth => (self.light.warmth, self.most_light),
            Gauge::Volume => (volume, self.most_volume),
        };
        step.map(|step| Measure { gauge, step, most })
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
    } else if at(Link::Connected).is_some() {
        let found = bluetooth.found.iter();
        let connected = found.filter(|it| it.link == Link::Connected);
        let names: Vec<_> = connected.map(|it| &*it.name).collect();
        words.connected_to(&names.join(", "))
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

/// What is changed by steps, how far it goes, and what changes it, along a line from this
/// place.
pub fn gauge(
    paint: &mut Painter<'_, Action>,
    measure: Measure,
    (left, top, width): (i32, i32, i32),
    words: &Words,
) {
    let Measure { gauge, step, most } = measure;
    let (button, gap) = (paint.px(BUTTON), paint.px(24));
    let right = left + width;
    let size = paint.px(ICON);
    let icon = match gauge {
        Gauge::Brightness => "sun",
        Gauge::Warmth => "thermometer",
        Gauge::Volume => "speaker-high",
    };
    paint.icon(icon, size, BLACK, Rect::new(left, top, size, button));
    // As wide for all steps, and at least as for those of most lights: the gauges are
    // aligned.
    let widest = words.number(usize::from(most).max(BLOCKS as usize));
    let number = paint.width(&widest, Size::Body);
    let told = words.number(step.into());
    let place = right - paint.width(&told, Size::Body);
    paint.middle_line(
        &told,
        Size::Body,
        BLACK,
        Rect::new(place, top, number, button),
    );
    let less = paint.pill(
        (left + size + gap, top),
        icon_only("minus"),
        Action::Less(gauge),
    );
    let more = right - number - gap - button;
    paint.pill((more, top), icon_only("plus"), Action::More(gauge));
    let left = less.right() + gap;
    let blocks = Rect::new(left, top, more - gap - left, button);
    let share = f64::from(step) / f64::from(most);
    let count = BLOCKS.min(most.into());
    paint.blocks(blocks, (share, count), Action::Gauge(gauge));
}

/// What is listened to, and the buttons that change it, which stay where they are: over
/// the bar of the chapter, or the volume in its place.
fn listened(
    paint: &mut Painter<'_, Action>,
    (now, words): (&Now, &Words),
    listening: &Listening,
    place: Rect,
) {
    let (button, gap) = (paint.px(BUTTON), paint.px(BETWEEN));
    let volume = now.measure(Gauge::Volume);
    let widest = words.number(now.most_volume.into());
    let step = volume.map(|it| words.number(it.step.into()));
    let pill = |label| Pill {
        icon: Some("speaker-high"),
        label: Some(label),
        is_on: listening.is_volume_open,
        is_off: false,
    };
    let mut left = place.right() - paint.pill_width(pill(&widest));
    if let Some(step) = &step {
        paint.pill((left, place.y), pill(step), Action::Audio(Audio::Volume));
    }
    let turn = if listening.is_playing() {
        "pause"
    } else {
        "play"
    };
    for (icon, action) in [
        ("skip-forward", Audio::Next),
        (turn, Audio::Turn),
        ("skip-back", Audio::Previous),
    ] {
        left -= gap + button;
        paint.pill((left, place.y), icon_only(icon), Action::Audio(action));
    }
    let icon = paint.px(ICON);
    let around = Rect::new(place.x, place.y, icon, button);
    paint.icon("headphones", icon, BLACK, around);
    let start = place.x + icon + paint.px(24);
    let line = paint.look(Size::Caption, BLACK).line;
    let title = Rect::new(start, place.y + paint.px(2), left - gap - start, line);
    paint.line(&source(listening), Size::Caption, BLACK, title, Align::Left);
    let under = Rect::new(start, title.bottom(), title.width, line);
    let told = trouble(listening.told().state, words).map(str::to_owned);
    let told = told.unwrap_or_else(|| chapter(&listening.book, listening.chapter(), words));
    paint.line(&told, Size::Caption, FADED, under, Align::Left);
    let whole = Rect::new(place.x, place.y, title.right() - place.x, button);
    paint.answer(whole, Action::Audio(Audio::Open));
}

/// Where the listener is in the chapter, or the volume when it is open.
pub fn place_or_volume(
    paint: &mut Painter<'_, Action>,
    now: &Now,
    listening: &Listening,
    row: Rect,
    words: &Words,
) {
    let volume = now.measure(Gauge::Volume);
    if let Some(volume) = volume.filter(|_| listening.is_volume_open) {
        return gauge(paint, volume, (row.x, row.y, row.width), words);
    }
    let (heard, length) = listening.heard();
    let (passed, whole) = (words.clock(heard), words.clock(length));
    // The bar does not move as the time passes.
    let width = paint.width(&whole, Size::Caption) + paint.px(4);
    let place = Rect::new(row.x, row.y, width, row.height);
    paint.middle_line(&passed, Size::Caption, BLACK, place);
    let place = Rect::new(row.right() - width, row.y, width, row.height);
    paint.middle_line(&whole, Size::Caption, FADED, place);
    let gap = paint.px(28);
    let (left, right) = (row.x + width + gap, place.x - gap);
    let share = heard.as_secs_f64() / length.as_secs_f64().max(1.0);
    let end = left + (f64::from(right - left) * share.min(1.0)).round() as i32;
    let (thin, thick, mark) = (paint.px(EDGE).max(1), paint.px(9), paint.px(60));
    let middle = |height| row.y + (row.height - height) / 2;
    let bar = Rect::new(left, middle(thin), right - left, thin);
    paint.canvas.fill(bar, BLACK);
    paint
        .canvas
        .fill(Rect::new(left, middle(thick), end - left, thick), BLACK);
    for at in [left, right - thin] {
        paint
            .canvas
            .fill(Rect::new(at, middle(mark), thin, mark), BLACK);
    }
    paint.knob(bar, end, Action::Audio(Audio::Seek));
}

/// The time, the battery, the radios, the light and what is listened to, at the top of the
/// screen, over a page or over that of a book. What is at the left of its buttons is the
/// caller's.
pub fn controls(
    paint: &mut Painter<'_, Action>,
    now: &Now,
    listening: Option<&Listening>,
    words: &Words,
) {
    let gauges = [Gauge::Brightness, Gauge::Warmth];
    let gauges = gauges.into_iter().filter_map(|gauge| now.measure(gauge));
    let screen = paint.canvas.bounds();
    // What comes and goes is the last: nothing moves.
    let lights = gauges.clone().count() as i32;
    let rows = lights + if listening.is_some() { 2 } else { 0 };
    let height = paint.px(LIGHT) + rows * paint.px(GAUGE);
    sheet(paint, Rect::new(0, 0, screen.width, height));
    line(paint, now, words);
    let network = now.status.network;
    let is_airplane = network == Network::Airplane;
    let bluetooth = now.status.bluetooth.as_ref();
    let buttons = [
        Some(("wifi-high", network.is_on(), Action::Radio(Radio::Wifi))),
        bluetooth.map(|it| ("bluetooth", it.is_on, Action::Radio(Radio::Bluetooth))),
        Some(("airplane", is_airplane, Action::Airplane)),
        Some(("moon", false, Action::Sleep)),
        Some(("gear-six", false, Action::Tab(Tab::Settings))),
    ];
    let buttons = buttons.into_iter().flatten();
    let step = paint.px(BUTTON + BETWEEN);
    let count = buttons.clone().count() as i32;
    let mut left = screen.width - paint.px(SIDE - BETWEEN) - count * step;
    for (icon, is_on, action) in buttons {
        let pill = Pill {
            is_on,
            ..icon_only(icon)
        };
        paint.pill((left, paint.px(BUTTONS)), pill, action);
        left += step;
    }
    let side = paint.px(SIDE);
    for (at, measure) in (0..).zip(gauges) {
        let top = paint.px(LIGHT + at * GAUGE);
        gauge(paint, measure, (side, top, screen.width - 2 * side), words);
    }
    if let Some(listening) = listening {
        let top = paint.px(LIGHT + lights * GAUGE);
        let row = Rect::new(side, top, screen.width - 2 * side, paint.px(BUTTON));
        listened(paint, (now, words), listening, row);
        let row = Rect::new(side, top + paint.px(GAUGE), row.width, row.height);
        place_or_volume(paint, now, listening, row, words);
    }
}

/// The controls over a page that is not that of a book.
pub fn panel(
    paint: &mut Painter<'_, Action>,
    now: &Now,
    listening: Option<&Listening>,
    words: &Words,
) {
    // Anywhere else closes it.
    paint.answer(paint.canvas.bounds(), Action::Panel);
    controls(paint, now, listening, words);
    if now.status.network.is_on() {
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
    use crate::device::{Address, Kind, Nearby, Wifi};
    use crate::words::Language;

    #[test]
    fn a_page_turner_is_told_beside_what_has_the_sounds() {
        let found = [("Remote", Kind::PageTurner), ("Radio", Kind::Speaker)];
        let found = found.map(|(name, kind)| Nearby {
            address: Address(name.to_owned()),
            name: name.to_owned(),
            kind,
            is_known: true,
            link: Link::Connected,
        });
        let near = Bluetooth {
            is_on: true,
            found: found.into(),
            ..Bluetooth::default()
        };
        let told = bluetooth(&near, Language::English.words());
        assert_eq!(told, "Connected to Remote, Radio");
        assert_eq!(near.connected().map(|it| &*it.name), Some("Radio"));
    }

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
            most_volume: 8,
            time: "12:00".to_owned(),
            date: String::new(),
            is_open: true,
        };
        #[expect(clippy::unwrap_used)]
        let mut writer = Writer::new([MANROPE.into()]).unwrap();
        let mut paint = Painter::new((1236, 1648), &mut writer);
        panel(&mut paint, &now, None, Language::English.words());
        let (_, places) = paint.finish();
        let down = (0..1648).filter_map(|y| places.at(150, y));
        let mut answers: Vec<_> = down.map(|(_, action)| *action).collect();
        answers.retain(|action| !matches!(action, Action::Nothing | Action::Panel));
        answers.dedup();
        answers
    }

    #[test]
    fn only_the_light_that_the_device_has_is_there_to_change() {
        let mut light = Light {
            brightness: Some(50),
            warmth: Some(100),
        };
        let [brightness, warmth] = [Gauge::Brightness, Gauge::Warmth].map(Action::Less);
        assert_eq!(answers(light, 100), [brightness, warmth]);
        light.warmth = None;
        assert_eq!(answers(light, 100), [brightness]);
        light.brightness = None;
        assert_eq!(answers(light, 100), []);
    }
}
