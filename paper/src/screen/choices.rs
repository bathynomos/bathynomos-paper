//! A long list of names, one of which is the choice of the reader.

use bathynomos_ink::canvas::{BLACK, Rect};

use super::Scene;
use super::parts::{foot, pages, tabs};
use crate::action::Action;
use crate::paint::{Painter, SIDE, Size};

/// The height of a line, and what is between the two columns.
const LINE: i32 = 116;
const GAP: i32 = 56;
const CHECK: i32 = 44;

/// In two columns, one after the other.
pub fn choices(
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
    let columns = if all.len() > lines { 2 } else { 1 };
    for column in 0..columns {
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
