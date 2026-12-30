//! The networks that the device hears, and the way to join one.

use bathynomos_ink::canvas::{BLACK, Rect};

use super::Scene;
use super::parts::{Answer, entry, label, rows, tabs};
use super::settings::leaf;
use crate::action::{Action, Networks};
use crate::device::{Found, Joining, Network};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;
use crate::words::Words;

/// The side of the icons of a network.
const ICON: i32 = 48;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let top = leaf(paint, scene, words.wifi, words.settings);
    let is_on = !matches!(scene.now.status.network, Network::Airplane | Network::Off);
    let mut top = entry(
        paint,
        top,
        (words.wifi, &status::joining(scene.now, words)),
        (Answer::Switch(is_on), Action::Wifi),
    );
    if is_on {
        let wifi = &scene.now.status.wifi;
        // Over the list, whose end moves with what is found.
        buttons(paint, top + paint.px(36), wifi.is_searching, words);
        top += paint.px(36 + BUTTON + 36);
        let empty = if wifi.is_searching {
            words.searching
        } else {
            words.no_network
        };
        for (at, row) in rows(paint, scene, top, wifi.found.len(), empty) {
            line(paint, scene, row, (at, &wifi.found[at]));
        }
    }
    tabs(paint, scene);
}

fn line(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    row: Rect,
    (at, found): (usize, &Found),
) {
    let (status, words) = (&scene.now.status, scene.words);
    let (side, icon) = (paint.px(SIDE), paint.px(ICON));
    let place = |left| Rect::new(left, row.y, icon, row.height);
    let shade = if found.is_supported { BLACK } else { FADED };
    let strength = match found.strength {
        3.. => "wifi-high",
        2 => "wifi-medium",
        _ => "wifi-low",
    };
    paint.icon(strength, icon, shade, place(side));
    let mut right = row.width - side - icon;
    if found.is_secured {
        paint.icon("lock-simple", icon, FADED, place(right));
    }
    let joining = status.wifi.joining.as_ref();
    let joining = joining.filter(|(name, _)| *name == found.name);
    let is_joined =
        status.network == Network::Connected && status.network_name.as_ref() == Some(&found.name);
    let state = match joining {
        _ if !found.is_supported => words.not_supported,
        Some((_, Joining::UnderWay)) => words.connecting,
        Some((_, Joining::Refused)) => words.not_joined,
        None if is_joined => words.connected,
        None if found.is_known => words.saved,
        None => "",
    };
    let width = paint.width(state, Size::Caption);
    right -= paint.px(24) + width;
    let told = Rect::new(right, row.y, width, row.height);
    paint.middle_line(state, Size::Caption, FADED, told);
    let left = side + icon + paint.px(28);
    let name = Rect::new(left, row.y, right - paint.px(24) - left, row.height);
    paint.middle_line(&found.name, Size::Body, shade, name);
    paint.rule(Rect::new(side, row.bottom(), row.width - 2 * side, 0));
    if found.is_supported {
        paint.answer(row, Action::Networks(Networks::Choose(at)));
    }
}

fn buttons(paint: &mut Painter<'_, Action>, top: i32, is_searching: bool, words: &Words) {
    let search = Pill {
        icon: Some("arrow-clockwise"),
        is_off: is_searching,
        ..label(words.search_now, false)
    };
    let action = if is_searching {
        Action::Nothing
    } else {
        Action::Networks(Networks::Search)
    };
    let search = paint.pill((paint.px(SIDE), top), search, action);
    let other = Pill {
        icon: Some("plus"),
        ..label(words.other_network, false)
    };
    let left = search.right() + paint.px(18);
    paint.pill((left, top), other, Action::Networks(Networks::Other));
}
