//! What the device reaches by Bluetooth to have its sounds heard, and the way to connect
//! it.

use bathynomos_ink::canvas::{BLACK, Rect};

use super::Scene;
use super::parts::{Answer, entry, label, rows, tabs};
use super::settings::leaf;
use crate::action::{Action, Devices};
use crate::device::{Link, Nearby};
use crate::paint::{BUTTON, FADED, Painter, Pill, SIDE, Size};
use crate::status;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let mut top = leaf(paint, scene, words.bluetooth, words.settings);
    if let Some(bluetooth) = &scene.now.status.bluetooth {
        let told = status::bluetooth(bluetooth, words);
        let turn = Action::Devices(Devices::Turn);
        let answer = (Answer::Switch(bluetooth.is_on), turn);
        top = entry(paint, top, (words.bluetooth, &told), answer);
        if bluetooth.is_on {
            let search = Pill {
                icon: Some("arrow-clockwise"),
                is_off: bluetooth.is_searching,
                ..label(words.search_now, false)
            };
            let action = if bluetooth.is_searching {
                Action::Nothing
            } else {
                Action::Devices(Devices::Search)
            };
            paint.pill((paint.px(SIDE), top + paint.px(36)), search, action);
            top += paint.px(36 + BUTTON + 36);
            let empty = if bluetooth.is_searching {
                words.searching
            } else {
                words.no_device
            };
            for (at, row) in rows(paint, scene, top, bluetooth.found.len(), empty) {
                line(paint, scene, row, (at, &bluetooth.found[at]));
            }
        }
    }
    tabs(paint, scene);
}

fn line(
    paint: &mut Painter<'_, Action>,
    scene: &Scene<'_>,
    row: Rect,
    (at, nearby): (usize, &Nearby),
) {
    let (words, side) = (scene.words, paint.px(SIDE));
    let state = match nearby.link {
        Link::Apart if nearby.is_known => words.saved,
        Link::Apart => "",
        Link::UnderWay => words.connecting,
        Link::Connected => words.connected,
        Link::Refused => words.not_joined,
    };
    let width = paint.width(state, Size::Caption);
    let told = Rect::new(row.width - side - width, row.y, width, row.height);
    paint.middle_line(state, Size::Caption, FADED, told);
    let name = Rect::new(side, row.y, told.x - paint.px(24) - side, row.height);
    paint.middle_line(&nearby.name, Size::Body, BLACK, name);
    paint.answer(row, Action::Devices(Devices::Choose(at)));
}
