//! What the reader can change of the whole application, and of the device.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::state::Setting;

use super::choices::choices;
use super::parts::{Answer, back, entry, head, tabs, titled};
use super::{Scene, bluetooth, clock, update, wifi};
use crate::action::{Action, Ask, Gauge, Leaf, Switch};
use crate::paint::{BETWEEN, BUTTON, FADED, Painter, Pill, SIDE, Size, icon_only};
use crate::status;
use crate::update::THIS_VERSION;
use crate::words::Language;
use crate::zones;

/// The height of the line of a category, its icon, and where its name starts.
const LINE: i32 = 140;
const ICON: i32 = 60;
const NAME: i32 = SIDE + 104;

/// Where the source code of this version is.
const SOURCE: &str = "github.com/bathynomos/bathynomos-paper";

pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    match scene.leaf {
        None => categories(paint, scene),
        Some(Leaf::Wifi) => wifi::draw(paint, scene),
        Some(Leaf::Bluetooth) => bluetooth::draw(paint, scene),
        Some(Leaf::Reading) => reading(paint, scene),
        Some(Leaf::Display) => display(paint, scene),
        Some(Leaf::Locale) => locale(paint, scene),
        Some(Leaf::Languages) => languages(paint, scene),
        Some(Leaf::Clock) => clock::draw(paint, scene),
        Some(Leaf::Regions) => clock::regions(paint, scene),
        Some(Leaf::Cities(region)) => clock::cities(paint, scene, region),
        Some(Leaf::System) => system(paint, scene),
        Some(Leaf::Update) => update::draw(paint, scene),
        Some(Leaf::About) => about(paint, scene),
    }
}

fn categories(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let servers = scene.state.server_names().join(", ");
    let servers = place_of(Setting::Servers, scene)
        .map(|at| ("cloud", words.servers, &*servers, Action::Choose(at, 0)));
    let mut top = head(paint, scene, words.settings);
    let bluetooth = scene.now.status.bluetooth.as_ref();
    let bluetooth = bluetooth.map(|it| status::bluetooth(it, words));
    let bluetooth = bluetooth.as_deref().map(|told| {
        let action = Action::Leaf(Leaf::Bluetooth);
        ("bluetooth", words.bluetooth, told, action)
    });
    for (icon, title, detail, action) in [
        Some((
            "wifi-high",
            words.wifi,
            &*status::connection(scene.now, words),
            Action::Leaf(Leaf::Wifi),
        )),
        bluetooth,
        servers,
        Some(("book-open", words.reading, "", Action::Leaf(Leaf::Reading))),
        Some((
            "device-tablet",
            words.display,
            "",
            Action::Leaf(Leaf::Display),
        )),
        Some(("globe", words.locale, "", Action::Leaf(Leaf::Locale))),
        Some((
            "gear-six",
            words.system,
            THIS_VERSION,
            Action::Leaf(Leaf::System),
        )),
    ]
    .into_iter()
    .flatten()
    {
        top = category(paint, top, icon, (title, detail), action);
    }
    let mut left = paint.px(SIDE);
    top += paint.px(56);
    for (icon, label, action) in [
        ("moon", words.sleep, Action::Sleep),
        ("arrow-clockwise", words.restart, Action::Ask(Ask::Restart)),
        ("power", words.turn_off, Action::Ask(Ask::TurnOff)),
    ] {
        let pill = Pill {
            icon: Some(icon),
            label: Some(label),
            ..Pill::default()
        };
        left = paint.pill((left, top), pill, action).right() + paint.px(BETWEEN);
    }
    tabs(paint, scene);
}

/// One that has a page of its own. Tells where it ends.
fn category(
    paint: &mut Painter<'_, Action>,
    top: i32,
    icon: &str,
    (title, detail): (&str, &str),
    action: Action,
) -> i32 {
    let (side, height, button) = (paint.px(SIDE), paint.px(LINE), paint.px(BUTTON));
    let line = Rect::new(side, top, paint.canvas.bounds().width - 2 * side, height);
    paint.rule(Rect::new(side, top, line.width, 0));
    let size = paint.px(ICON);
    paint.icon(
        icon,
        size,
        BLACK,
        Rect::new(side + paint.px(4), top, size, height),
    );
    let (left, right) = (paint.px(NAME), line.right() - button);
    let width = right - paint.px(36) - left;
    let (body, caption) = (
        paint.look(Size::Body, BLACK).line,
        paint.look(Size::Caption, FADED).line,
    );
    let between = paint.px(4);
    let used = if detail.is_empty() {
        body
    } else {
        body + between + caption
    };
    let name = Rect::new(left, top + (height - used) / 2, width, body);
    paint.line(title, Size::Body, BLACK, name, Align::Left);
    let place = Rect::new(left, name.bottom() + between, width, caption);
    paint.line(detail, Size::Caption, FADED, place, Align::Left);
    let place = (right, top + (height - button) / 2);
    paint.pill(place, icon_only("caret-right"), action);
    paint.answer(line, action);
    paint.rule(Rect::new(side, line.bottom(), line.width, 0));
    line.bottom()
}

/// Where one is in a book, and what tells it.
fn reading(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, options) = (scene.words, scene.options);
    let mut top = leaf(paint, scene, words.reading, words.settings);
    let is_printed = scene.state.preferences().text.is_printed;
    for (title, is_on, switch) in [
        (words.cover_first, options.cover, Switch::Cover),
        (words.chapter_line, options.chapters, Switch::Chapters),
        (words.book_line, options.line, Switch::Line),
        (words.printed, is_printed, Switch::Printed),
    ] {
        let answer = (Answer::Switch(is_on), Action::Switch(switch));
        top = entry(paint, top, (title, ""), answer);
    }
    let keeps = scene.state.keeps_history();
    for (title, answer, setting) in [
        (words.keep_history, Answer::Switch(keeps), Setting::History),
        (
            words.erase_history,
            Answer::Button(words.erase),
            Setting::EraseHistory,
        ),
    ] {
        if let Some(at) = place_of(setting, scene) {
            top = entry(paint, top, (title, ""), (answer, Action::Choose(at, 0)));
        }
    }
    tabs(paint, scene);
}

/// Where a setting is among those that are common to the applications, if this one has it.
fn place_of(setting: Setting, scene: &Scene<'_>) -> Option<usize> {
    let mut settings = scene.state.settings().into_iter();
    settings.position(|it| it == setting)
}

fn display(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let (words, options) = (scene.words, scene.options);
    let mut top = leaf(paint, scene, words.display, words.settings);
    let side = paint.px(SIDE);
    let width = paint.canvas.bounds().width - 2 * side;
    let line = paint.look(Size::Body, BLACK).line;
    for (title, gauge) in [
        (words.brightness, Gauge::Brightness),
        (words.warmth, Gauge::Warmth),
    ] {
        let Some(measure) = scene.now.measure(gauge) else {
            continue;
        };
        paint.rule(Rect::new(side, top, width, 0));
        let name = Rect::new(side, top + paint.px(32), width, line);
        paint.line(title, Size::Body, BLACK, name, Align::Left);
        let row = name.bottom() + paint.px(16);
        status::gauge(paint, measure, (side, row, width), words);
        top = row + paint.px(BUTTON + 32);
    }
    let told = (words.patience, &*words.sleep_after(options.patience));
    let beside = options.patience_beside();
    let steps = Answer::Steps(Action::Patience(false), beside.map(|it| it.is_some()));
    entry(paint, top, told, (steps, Action::Patience(true)));
    tabs(paint, scene);
}

fn locale(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let mut top = leaf(paint, scene, words.locale, words.settings);
    let language = words.language();
    let zone = scene.time.time_zone().iana_name();
    let zone = zone.map_or(words.zone_of_device, |it| zones::name(it, language));
    let now = format!("{}, {}", scene.now.date, scene.now.time);
    for (title, detail, leaf) in [
        (words.of_interface, language.name(), Leaf::Languages),
        (words.time_zone, zone, Leaf::Regions),
        (words.date_and_time, &now, Leaf::Clock),
    ] {
        let open = (Answer::Open, Action::Leaf(leaf));
        top = entry(paint, top, (title, detail), open);
    }
    tabs(paint, scene);
}

fn system(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let mut top = leaf(paint, scene, words.system, words.settings);
    if let Some(standing) = scene.update {
        let told = (words.update, &*update::told(standing, words));
        top = entry(paint, top, told, (Answer::Open, Action::Leaf(Leaf::Update)));
    }
    if let Some(is_on) = scene.opens_at_start {
        let switch = (Answer::Switch(is_on), Action::Switch(Switch::Start));
        top = entry(paint, top, (words.start, ""), switch);
    }
    let leave = (Answer::Button(words.go_back), Action::Quit);
    top = entry(paint, top, (words.original, ""), leave);
    // What can be updated is a package, which can be removed.
    if scene.update.is_some() {
        let remove = Answer::Button(words.uninstall);
        let remove = (remove, Action::Ask(Ask::Removal));
        top = entry(paint, top, (words.uninstall_paper, ""), remove);
    }
    let open = (Answer::Open, Action::Leaf(Leaf::About));
    entry(paint, top, (words.about, ""), open);
    tabs(paint, scene);
}

fn about(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    let mut top = leaf(paint, scene, words.about, words.system);
    for (title, detail) in [
        ("BathynomOS Paper", THIS_VERSION),
        (words.free_space, &words.size_of(scene.state.free_space())),
        (words.licence, env!("CARGO_PKG_LICENSE")),
        (words.source_code, SOURCE),
    ] {
        let answer = (Answer::Nothing, Action::Nothing);
        top = entry(paint, top, (title, detail), answer);
    }
    tabs(paint, scene);
}

/// The way back to the page above, and the title of this page of the settings. Tells
/// where it ends.
pub fn leaf(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, title: &str, above: &str) -> i32 {
    status::line(paint, scene.now, scene.words);
    let top = back(paint, above) + paint.px(36);
    titled(paint, top, title)
}

fn languages(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) {
    let words = scene.words;
    let top = leaf(paint, scene, words.of_interface, words.locale);
    let all = Language::ALL.map(|it| (it.name(), Action::Language(it)));
    let current = Language::ALL.iter().position(|it| *it == words.language());
    choices(paint, scene, top, &all, current);
}
