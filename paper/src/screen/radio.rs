//! What is known of the Wi-Fi or of Bluetooth, on a card over the page: a touch connects
//! it, or no longer does.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;

use super::{Scene, bluetooth, wifi};
use crate::action::{Action, Devices, Leaf, Networks, Radio};
use crate::device::Link;
use crate::paint::{BUTTON, FADED, ICON, Painter, SWITCH, Size};

/// How many are shown. They always have their place: what comes after them does not move
/// as they are found.
const MOST: usize = 3;
const ROW: i32 = 116;
/// Under the light: the buttons that open the card are seen.
const TOP: i32 = 500;

/// One that is known: its icon, its name, its state, and what a touch does.
type Line<'a> = (&'static str, &'a str, &'static str, Action);

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, radio: Radio) {
    let (words, status) = (scene.words, &scene.now.status);
    let bluetooth = status.bluetooth.as_ref();
    let (title, icon, is_on, turn, settings, leaf) = match radio {
        Radio::Wifi => (
            words.wifi,
            "wifi-high",
            status.network.is_on(),
            Action::Wifi,
            words.wifi_settings,
            Leaf::Wifi,
        ),
        Radio::Bluetooth => (
            words.bluetooth,
            "bluetooth",
            bluetooth.is_some_and(|it| it.is_on),
            Action::Devices(Devices::Turn),
            words.bluetooth_settings,
            Leaf::Bluetooth,
        ),
    };
    let screen = paint.canvas.bounds();
    paint.answer(screen, Action::Dismiss);
    let (padding, gap) = (paint.px(56), paint.px(18));
    let (row, button) = (paint.px(ROW), paint.px(BUTTON));
    let width = screen.width - 2 * paint.px(168);
    let list = row * MOST as i32;
    let height = 2 * padding + button + paint.px(24) + list + paint.px(36) + 2 * button + gap;
    let place = Rect::new(
        (screen.width - width) / 2,
        paint.px(TOP).min(screen.height - height),
        width,
        height,
    );
    paint.card(place);
    paint.answer(place, Action::Nothing);
    let (left, inside) = (place.x + padding, width - 2 * padding);
    let head = Rect::new(left, place.y + padding, inside, button);
    let size = paint.px(ICON);
    paint.icon(icon, size, BLACK, Rect::new(left, head.y, size, button));
    let text = left + size + paint.px(24);
    let switch = (paint.px(SWITCH.0), paint.px(SWITCH.1));
    let right = head.right() - switch.0;
    let name = Rect::new(text, head.y, right - text, button);
    paint.middle_line(title, Size::Heading, BLACK, name);
    paint.toggle((right, head.y + (button - switch.1) / 2), is_on);
    paint.answer(head, turn);
    let mut top = head.bottom() + paint.px(24);
    let first = Rect::new(left, top, inside, row);
    if is_on {
        let (lines, is_searching, unknown) = match radio {
            Radio::Wifi => (
                networks(scene),
                status.wifi.is_searching,
                words.no_known_network,
            ),
            Radio::Bluetooth => (
                devices(scene),
                bluetooth.is_some_and(|it| it.is_searching),
                words.no_known_device,
            ),
        };
        let empty = if is_searching {
            words.searching
        } else {
            unknown
        };
        paint.rule(Rect::new(left, top, inside, 0));
        if lines.is_empty() {
            paint.middle_line(empty, Size::Body, FADED, first);
        }
        for (at, it) in (0..).zip(&lines) {
            line(paint, Rect::new(left, top + at * row, inside, row), it);
        }
    } else {
        let has_failed = radio == Radio::Bluetooth && bluetooth.is_some_and(|it| it.has_failed);
        let state = if has_failed {
            words.not_turned_on
        } else {
            words.is_off
        };
        paint.middle_line(state, Size::Body, FADED, first);
    }
    top += list + paint.px(36);
    let line = paint.look(Size::Body, BLACK).line;
    for (label, action) in [
        (settings, Action::Leaf(leaf)),
        (words.close, Action::Dismiss),
    ] {
        let place = Rect::new(left, top, inside, button);
        paint.frame(place, false);
        let middle = Rect::new(left, top + (button - line) / 2, inside, line);
        paint.line(label, Size::Body, BLACK, middle, Align::Middle);
        paint.answer(place, action);
        top += button + gap;
    }
}

fn line(paint: &mut Painter<'_, Action>, row: Rect, (icon, name, state, action): &Line<'_>) {
    let size = paint.px(ICON);
    paint.icon(icon, size, BLACK, Rect::new(row.x, row.y, size, row.height));
    let width = paint.width(state, Size::Caption);
    let told = Rect::new(row.right() - width, row.y, width, row.height);
    paint.middle_line(state, Size::Caption, FADED, told);
    let left = row.x + size + paint.px(24);
    let place = Rect::new(left, row.y, told.x - paint.px(24) - left, row.height);
    paint.middle_line(name, Size::Body, BLACK, place);
    paint.rule(Rect::new(row.x, row.bottom(), row.width, 0));
    paint.answer(row, *action);
}

/// The first of them, with the one that is `connected` in any case.
fn chosen<T>(
    known: impl Iterator<Item = (usize, T)>,
    connected: impl Fn(&T) -> bool,
) -> Vec<(usize, T)> {
    let mut known: Vec<_> = known.collect();
    if let Some(at) = known.iter().skip(MOST).position(|(_, it)| connected(it)) {
        known.swap(MOST - 1, MOST + at);
    }
    known.truncate(MOST);
    known
}

fn networks<'a>(scene: &Scene<'a>) -> Vec<Line<'a>> {
    let status = &scene.now.status;
    let known = status.wifi.found.iter().enumerate();
    let known = known.filter(|(_, it)| it.is_known && it.is_supported);
    let lines = chosen(known, |it| status.is_joined(&it.name)).into_iter();
    let lines = lines.map(|(at, it)| {
        let state = wifi::state(status, it, scene.words);
        let action = if status.is_joined(&it.name) {
            Action::Nothing
        } else {
            Action::Networks(Networks::Reach(at))
        };
        (wifi::strength(it), &*it.name, state, action)
    });
    lines.collect()
}

fn devices<'a>(scene: &Scene<'a>) -> Vec<Line<'a>> {
    let found = scene.now.status.bluetooth.iter().flat_map(|it| &it.found);
    let known = found.enumerate();
    let known = known.filter(|(_, it)| it.is_known || it.link == Link::Connected);
    let lines = chosen(known, |it| it.link == Link::Connected).into_iter();
    let lines = lines.map(|(at, it)| {
        let state = bluetooth::state(it, scene.words);
        let action = Action::Devices(Devices::Reach(at));
        (bluetooth::kind(it.kind), &*it.name, state, action)
    });
    lines.collect()
}
