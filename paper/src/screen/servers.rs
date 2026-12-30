//! The servers that the reader is signed in to.

use bathynomos_kit::servers::Account as _;
use bathynomos_reader_core::server::Side;

use super::Scene;
use super::parts::{Answer, entry, foot, head, label, pages, tabs};
use super::server::{bare, standing};
use crate::action::Action;
use crate::paint::{Painter, SIDE};

/// How many are on the screen, with the button that links another.
const SEEN: usize = 4;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let (state, words) = (scene.state, scene.words);
    let mut top = head(paint, scene, words.servers);
    scene.list.cut(state.servers().len(), SEEN);
    let names = state.server_names();
    let servers = state.servers().iter().zip(&names).enumerate();
    for (at, ((shelf, linked), name)) in servers.skip(scene.list.at * SEEN).take(SEEN) {
        let account = &linked.account;
        let home = account.other.as_ref().and_then(|_| account.at(Side::Home));
        let host = home.map_or(account.host(), bare);
        let person = words.person_at(account.person(), host);
        let standing = standing(scene, *shelf);
        let detail = format!("{standing}\n{person}");
        let choose = Action::Choose(at, 0);
        top = entry(paint, top, (name, &detail), (Answer::Open, choose));
    }
    let link = label(words.link_a_server, false);
    let place = (paint.px(SIDE), top + paint.px(48));
    paint.pill(place, link, Action::Choose(names.len(), 0));
    let foot = foot(paint);
    pages(paint, foot, *scene.list, words);
    tabs(paint, scene);
}
