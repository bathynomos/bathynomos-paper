//! What each screen shows.

mod audio;
mod bluetooth;
pub mod cable;
mod choices;
mod clock;
mod comic;
mod dialog;
pub mod downloads;
mod home;
pub mod keyboard;
mod library;
mod novel;
mod parts;
mod pick;
mod radio;
pub mod resume;
mod search;
mod series;
mod server;
mod servers;
mod settings;
pub mod sleep;
mod update;
mod ways;
mod wifi;

pub use parts::{sheet, top};

use bathynomos_ink::canvas::{BLACK, Canvas, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::server::Side;
use bathynomos_reader_core::shelves::Shelves;
use bathynomos_reader_core::state::{Asking, Dialog, Page, Question, State, Subject, Top};
use jiff::Zoned;

use crate::action::{Action, Ask, Leaf, Radio};
use crate::audio::{Audio, Coming};
use crate::choosing::Choosing;
use crate::device::{Found, Nearby};
use crate::library::Browse;
use crate::options::Options;
use crate::pace::Left;
use crate::paint::{BUTTON, Painter, Size};
use crate::pictures::Pictures;
use crate::status::{self, Now};
use crate::tailscale::{self, Stage};
use crate::typing::Typing;
use crate::update::Standing;
use crate::words::Words;

pub use audio::{chapter, source, trouble};
pub use comic::{Strip, can_enlarge, is_enlarged};
pub use downloads::Queue;
pub use novel::FRAME;

/// All the books, in the menu.
pub const LIBRARY: Top = Top::Everything;

/// All that a screen shows.
pub struct Scene<'a> {
    pub state: &'a State,
    pub pictures: &'a mut Pictures,
    pub now: &'a Now,
    pub words: &'static Words,
    /// Which part is seen of the list on this page.
    pub list: &'a mut List,
    pub strip: &'a mut Strip,
    pub browse: &'a Browse,
    pub queue: &'a mut Queue,
    /// How long the downloads still take.
    pub left: Left,
    pub left_of_audio: Left,
    pub audio: &'a Audio,
    /// The books that the reader picks, over the page of their series.
    pub choosing: Option<&'a Choosing>,
    pub options: &'a Options,
    /// Where the reader is.
    pub time: &'a Zoned,
    /// The albums that are to be copied, or are, while the downloads are seen.
    pub albums: &'a [Coming],
    /// The page that is open under the settings.
    pub leaf: Option<Leaf>,
    /// What the reader types for the device.
    pub typing: Option<&'a Typing>,
    /// What the reader is asked by the device.
    pub asked: Option<Ask>,
    /// What is shown of it over the page.
    pub radio: Option<Radio>,
    /// The network that a question is about.
    pub network: Option<&'a Found>,
    /// What a question is about, reached by Bluetooth.
    pub nearby: Option<&'a Nearby>,
    /// What is awaited to go through Tailscale, when it is.
    pub stage: Option<&'a Stage>,
    /// Tailscale does not know this device any more.
    pub is_unknown: bool,
    /// How far a newer version is, where one can be put.
    pub update: Option<&'a Standing>,
    /// The version that the reader can go back to.
    pub before: Option<&'a str>,
    /// Whether Paper opens as the device starts, where it can.
    pub opens_at_start: Option<bool>,
    pub shelves: &'a Shelves,
    /// The time zone is asked.
    pub is_zone_asked: bool,
    /// The one that the library is to go to.
    pub letter: &'a mut Option<char>,
    /// Whether the ways to show the pages of a comic are over them.
    pub are_displays_open: bool,
    /// The last page that was whole, or its number, without what is over it.
    pub page: &'a mut Canvas,
    /// Whether the reader is told that the next one is awaited.
    pub is_told_to_wait: bool,
    /// Whether a book is awaited, and not only one of its pages.
    pub is_entering: bool,
}

impl Scene<'_> {
    /// Whether a server is to answer what the reader typed.
    fn is_waiting(&self) -> bool {
        self.state.asking().is_some_and(Asking::is_waiting)
    }

    /// How far Tailscale is from the server that the reader is asked about.
    fn stage_of_away(&self) -> Option<&Stage> {
        let asking = self.state.asking()?;
        let is_through = match asking.question {
            Question::Address | Question::OtherAddress(Side::Away) => {
                tailscale::is_within(&asking.entry.text())
            }
            Question::Password => {
                let away = asking.found().and_then(|found| found.at(Side::Away));
                away.is_some_and(tailscale::is_within)
            }
            _ => false,
        };
        self.stage.filter(|_| is_through)
    }

    /// The page is drawn, and what is over it comes next. The last one stays until
    /// this one is whole.
    fn settle(&mut self, paint: &mut Painter<'_, Action>, is_whole: bool) {
        if is_whole {
            self.page.clone_from(&paint.canvas);
            return;
        }
        if self.is_told_to_wait
            && !self.is_entering
            && let Some(reading) = self.state.reading()
        {
            comic::number(paint, reading);
            // As the ink shows it.
            paint.canvas.harden();
            self.page.clone_from(&paint.canvas);
            return;
        }
        paint.canvas.clone_from(self.page);
        if self.is_told_to_wait && !self.is_entering {
            loading(paint, self.words);
        }
    }
}

/// The part that is seen, from 0, of a list that does not fit on the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct List {
    pub at: usize,
    /// How many there are, once it was drawn.
    pub parts: usize,
}

impl List {
    /// It was not seen yet, and starts at this part.
    fn open_at(&mut self, part: usize) {
        if self.parts == 0 {
            self.at = part;
        }
    }

    /// Tells how many are to be seen, of which so many fit, and stays within them.
    fn cut(&mut self, count: usize, seen: usize) {
        self.parts = count.div_ceil(seen.max(1)).max(1);
        self.at = self.at.min(self.parts - 1);
    }

    pub fn go(&mut self, forward: bool) {
        self.at = if forward {
            (self.at + 1).min(self.parts.saturating_sub(1))
        } else {
            self.at.saturating_sub(1)
        };
    }
}

/// Draws the page that is open and all that is over it. False while the page of a
/// book is awaited.
pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) -> bool {
    let is_whole = match scene.state.page() {
        _ if let Some(typing) = scene.typing => {
            keyboard::draw_for_device(paint, scene, typing);
            scene.settle(paint, true);
            true
        }
        _ if scene.queue.is_open && scene.audio.over.is_none() => {
            downloads::draw(paint, scene);
            scene.settle(paint, true);
            true
        }
        // What is under it stays as it was.
        _ if scene.audio.is_seen() => {
            audio::draw(paint, scene);
            true
        }
        _ if scene.state.is_opening() && !scene.state.is_book_held() => {
            scene.settle(paint, false);
            false
        }
        Page::Reading if scene.state.novel().is_some() => novel::draw(paint, scene),
        Page::Reading => comic::draw(paint, scene),
        page => {
            match page {
                Page::Home | Page::Reading => home::draw(paint, scene),
                Page::Grid | Page::Search => match scene.state.grid().map(|it| (it, &it.subject)) {
                    Some((grid, Subject::Search(text))) => {
                        search::draw(paint, scene, grid, text);
                    }
                    Some((grid, _)) => library::draw(paint, scene, grid),
                    None => {}
                },
                Page::Downloads => downloads::draw(paint, scene),
                Page::Series => {
                    let details = scene.state.series().and_then(|it| it.details.as_ref());
                    match details.zip(scene.choosing) {
                        Some((details, choosing)) => pick::draw(paint, scene, details, choosing),
                        None => series::draw(paint, scene),
                    }
                }
                Page::Asking => match scene.stage_of_away().filter(|_| scene.is_waiting()) {
                    Some(Stage::Fetching(share)) => server::fetching(paint, scene, *share),
                    Some(Stage::Asking(page)) => server::link(paint, scene, page),
                    _ => keyboard::draw(paint, scene),
                },
                Page::Settings => settings::draw(paint, scene),
                Page::Servers => match scene.state.dialog() {
                    Some((Dialog::Server(it), _)) => server::draw(paint, scene, it),
                    _ => servers::draw(paint, scene),
                },
            }
            scene.settle(paint, true);
            true
        }
    };
    if !is_whole && scene.is_entering {
        let screen = paint.canvas.bounds();
        paint.answer(screen, Action::Nothing);
        if scene.is_told_to_wait {
            opening(paint, scene.words);
        }
    }
    if scene.now.is_open {
        status::panel(
            paint,
            scene.now,
            scene.audio.listening.as_ref(),
            scene.words,
        );
    }
    if scene.audio.is_timer_open {
        audio::timer(paint, scene.words, scene.audio.listening.as_ref());
    }
    if let Some(radio) = scene.radio {
        radio::draw(paint, scene, radio);
    }
    dialog::draw(paint, scene);
    is_whole
}

/// Alone on the screen, until the device is off.
pub fn ending(paint: &mut Painter<'_, Action>, told: &str) {
    parts::alone(paint, told);
}

/// Said over a page while the next one is awaited.
fn loading(paint: &mut Painter<'_, Action>, words: &Words) {
    let width = paint.width(words.loading, Size::Body) + 2 * paint.px(40);
    let screen = paint.canvas.bounds();
    let rect = Rect::new(
        (screen.width - width) / 2,
        (screen.height - paint.px(BUTTON)) / 2,
        width,
        paint.px(BUTTON),
    );
    paint.frame(rect, false);
    let line = Rect::new(rect.x + paint.px(40), rect.y, width, rect.height);
    paint.middle_line(words.loading, Size::Body, BLACK, line);
}

/// A book is about to be read, unless the reader gives it up.
fn opening(paint: &mut Painter<'_, Action>, words: &Words) {
    let screen = paint.canvas.bounds();
    let (width, height) = (paint.px(640), paint.px(300));
    let card = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    paint.card(card);
    let line = paint.look(Size::Body, BLACK).line;
    let row = Rect::new(card.x, card.y + paint.px(56), width, line);
    paint.line(words.loading, Size::Body, BLACK, row, Align::Middle);
    let cancel = parts::label(words.cancel, false);
    let left = (screen.width - paint.pill_width(cancel)) / 2;
    let top = card.bottom() - paint.px(48 + BUTTON);
    paint.pill((left, top), cancel, Action::Back);
}
