//! The networks that the device hears, and the way to join one.

use bathynomos_ink::canvas::{BLACK, Rect};

use super::Scene;
use super::parts::{Answer, entry, foot, label, pages, tabs};
use super::settings::leaf;
use crate::action::{Action, Networks};
use crate::device::{Found, Joining, Network};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;
use crate::words::Words;

/// The height of the line of a network, and the side of its icons.
const LINE: i32 = 116;
const ICON: i32 = 48;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let top = leaf(paint, scene, words.wifi, words.settings);
    let is_on = !matches!(scene.now.status.network, Network::Airplane | Network::Off);
    let mut top = entry(
        paint,
        top,
        (words.wifi, &status::wifi(scene.now, words)),
        (Answer::Switch(is_on), Action::Wifi),
    );
    if is_on {
        let wifi = &scene.now.status.wifi;
        let height = paint.px(LINE);
        // Over the list, whose end moves with what is found.
        buttons(paint, top + paint.px(36), wifi.is_searching, words);
        top += paint.px(36 + BUTTON + 36);
        let side = paint.px(SIDE);
        paint.rule(Rect::new(
            side,
            top,
            paint.canvas.bounds().width - 2 * side,
            0,
        ));
        let seen = ((foot(paint) - top) / height).max(1) as usize;
        scene.list.cut(wifi.found.len(), seen);
        let first = scene.list.at * seen;
        for (at, found) in wifi.found.iter().enumerate().skip(first).take(seen) {
            let row = Rect::new(0, top, paint.canvas.bounds().width, height);
            line(paint, scene, row, (at, found));
            top = row.bottom();
        }
        if wifi.found.is_empty() && !wifi.is_searching {
            let row = Rect::new(side, top, paint.canvas.bounds().width - 2 * side, height);
            paint.middle_line(words.no_network, Size::Body, FADED, row);
        }
        let foot = foot(paint);
        pages(paint, foot, *scene.list, words);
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
        ..label(
            if is_searching {
                words.looking_for_networks
            } else {
                words.look_for_networks
            },
            false,
        )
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
