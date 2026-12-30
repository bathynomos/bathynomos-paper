//! A server that the reader is signed in to, and what can be done with it.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_kit::servers::Account as _;
use bathynomos_reader_core::server::{Account, Side};
use bathynomos_reader_core::shelf::ShelfId;
use bathynomos_reader_core::state::{Notice, ServerOption};
use qrcode::{Color, EcLevel, QrCode};

use super::Scene;
use super::parts::{Answer, back, entry, label, tabs, titled};
use crate::action::Action;
use crate::paint::{FADED, Painter, Pill, SIDE, Size};
use crate::status;
use crate::tailscale;

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, server: ShelfId) {
    let (state, words) = (scene.state, scene.words);
    let (Some(account), Some(name)) = (state.account(server), state.server_name(server)) else {
        return;
    };
    status::line(paint, scene.now, words);
    let top = back(paint, words.servers) + paint.px(36);
    let mut top = titled(paint, top, &name) - paint.px(20);
    let line = paint.look(Size::Caption, FADED).line;
    let side = paint.px(SIDE);
    let row = Rect::new(side, top, paint.canvas.bounds().width - 2 * side, line);
    paint.line(
        standing(scene, server),
        Size::Caption,
        FADED,
        row,
        Align::Left,
    );
    top = row.bottom() + paint.px(28);
    let options = state.server_options(server);
    let choose = |option| {
        let at = options.iter().position(|it| *it == option);
        at.map_or(Action::Nothing, |at| Action::Choose(0, at))
    };
    let mut row = |title, detail: &str, answer, option| {
        let answer = (Answer::Button(answer), choose(option));
        top = entry(paint, top, (title, detail), answer);
    };
    if options.contains(&ServerOption::OtherAddress) {
        for (side, title, missing) in [
            (Side::Home, words.address_home, words.address_home_detail),
            (Side::Away, words.address_away, words.address_away_detail),
        ] {
            let option = if side == account.side {
                ServerOption::Account
            } else {
                ServerOption::OtherAddress
            };
            let Some(address) = account.at(side).map(bare) else {
                row(title, missing, words.add, option);
                continue;
            };
            let told = match side {
                Side::Away if tailscale::is_within(address) => told_of_tailscale(scene, account),
                _ => None,
            };
            let detail = told.map(|told| format!("{address}\n{told}"));
            row(
                title,
                detail.as_deref().unwrap_or(address),
                words.modify,
                option,
            );
        }
    } else {
        row(
            words.address,
            account.host(),
            words.modify,
            ServerOption::Account,
        );
    }
    if !account.person().is_empty() {
        let answer = match state.trouble(server) {
            Some(Notice::SignInAgain) => words.reconnect,
            _ => words.change,
        };
        row(
            words.account,
            account.person(),
            answer,
            ServerOption::Account,
        );
    }
    row(words.name, &name, words.rename, ServerOption::Rename);
    let place = (side, top + paint.px(48));
    let sign_out = choose(ServerOption::SignOut);
    paint.pill(place, label(words.sign_out, false), sign_out);
    tabs(paint, scene);
}

/// What is to be known of Tailscale, which leads to this server.
fn told_of_tailscale(scene: &Scene<'_>, account: &Account) -> Option<&'static str> {
    if scene.is_unknown {
        Some(scene.words.tailscale_unknown)
    } else {
        let has_home = account.at(Side::Home).is_some();
        has_home.then_some(scene.words.tailscale_rests)
    }
}

/// Without how it is reached, which tells its reader nothing.
pub fn bare(address: &str) -> &str {
    address.split_once("://").map_or(address, |(_, rest)| rest)
}

/// How a server answers, and from where.
pub fn standing(scene: &Scene<'_>, server: ShelfId) -> &'static str {
    let (state, words) = (scene.state, scene.words);
    match state.trouble(server) {
        _ if state.is_awaited(server) => words.connecting,
        Some(Notice::Unreachable) => words.not_answering,
        Some(Notice::SignInAgain) => words.reconnect,
        Some(Notice::Failed) => words.in_trouble,
        None => match scene.shelves.side(server) {
            Some(Side::Home) => words.connected_at_home,
            Some(Side::Away) => {
                if state.account(server).is_some_and(tailscale::leads_to) {
                    words.connected_by_tailscale
                } else {
                    words.connected_away
                }
            }
            None => words.connected,
        },
    }
}

/// How large a square of the code is.
const SQUARE: i32 = 18;

/// The title of a page that is there until Tailscale leads to a server. Tells what is
/// left below.
fn linking(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) -> Rect {
    let words = scene.words;
    status::line(paint, scene.now, words);
    let side = paint.px(SIDE);
    let cancel = Pill {
        icon: Some("x"),
        label: Some(words.cancel),
        ..Pill::default()
    };
    let place = (side, paint.px(status::BUTTONS));
    let top = paint.pill(place, cancel, Action::CancelTyping).bottom() + paint.px(36);
    let top = titled(paint, top, words.link_tailscale);
    let screen = paint.canvas.bounds();
    let line = paint.look(Size::Body, BLACK).line;
    Rect::new(side, top, screen.width - 2 * side, 5 * line)
}

pub fn fetching(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, share: u8) {
    let row = linking(paint, scene);
    let told = scene.words.fetching_tailscale(share);
    paint.text(&told, Size::Body, BLACK, row);
}

/// The reader is to open this page, to let the device in.
pub fn link(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, page: &str) {
    let mut row = linking(paint, scene);
    let words = scene.words;
    let line = paint.look(Size::Body, BLACK).line;
    row.y += paint.text(words.link_tailscale_detail, Size::Body, BLACK, row) + paint.px(64);
    // Without it, the page can still be opened by hand.
    if let Ok(code) = QrCode::with_error_correction_level(page, EcLevel::M) {
        row.y = draw_code(paint, &code, row.y) + paint.px(40);
    }
    let caption = paint.look(Size::Caption, FADED).line;
    for (text, size, shade, height) in [
        (words.or_open, Size::Caption, FADED, caption),
        (bare(page), Size::Body, BLACK, 2 * line),
        (words.awaiting_you, Size::Caption, FADED, caption),
    ] {
        row.height = height;
        paint.line(text, size, shade, row, Align::Middle);
        row.y += height;
    }
}

/// Tells where it ends.
fn draw_code(paint: &mut Painter<'_, Action>, code: &QrCode, top: i32) -> i32 {
    let width = code.width() as i32;
    let square = paint.px(SQUARE).max(1);
    let left = (paint.canvas.bounds().width - width * square) / 2;
    for (at, color) in (0..).zip(code.to_colors()) {
        if color == Color::Dark {
            let (x, y) = (left + at % width * square, top + at / width * square);
            paint.canvas.fill(Rect::new(x, y, square, square), BLACK);
        }
    }
    top + width * square
}
