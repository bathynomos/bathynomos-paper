//! What the application does with what happens: a finger, the pictures that come,
//! what the servers answer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use std::{io, mem};

use anyhow::Context;
use bathynomos_design::text_entry::{self, Arrangement, Input};
use bathynomos_ink::canvas::{Canvas, Rect};
use bathynomos_ink::text::Writer;
use bathynomos_ink::touch::{Finger, Gesture, Phase, Places, Touch, Way};
use bathynomos_reader_core::copies::Store;
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::files;
use bathynomos_reader_core::gallery::Limits;
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::novel::MANROPE;
use bathynomos_reader_core::novel::reading::{Control, Novel, Over};
use bathynomos_reader_core::novel::text::{Text, Theme};
use bathynomos_reader_core::reading::{Display, Paged};
use bathynomos_reader_core::session::Session;
use bathynomos_reader_core::shelf::Key;
use bathynomos_reader_core::state::{DRIVES, News, Page, Preferences, Sign, State, Subject, Top};
use bathynomos_reader_core::worker::Kept;
use jiff::Zoned;
use tracing::error;

use crate::action::{Action, Gauge, Leaf, Side, Switch, Tab};
use crate::books::Books;
use crate::device::{Device, Event, Light, Network, Refresh};
use crate::library::Browse;
use crate::options::Chosen;
use crate::paint::{DRAWN_FOR, Painter, share_at, share_of};
use crate::pictures::{Came, Pictures};
use crate::screen::resume::{self, Drawn};
use crate::screen::{self, LIBRARY, List, Scene, Strip, keyboard, sleep};
use crate::status::{self, Now};
use crate::words::Words;

/// How far a finger goes before it is no tap any more.
const FAR: i32 = 40;

/// How long a finger stays to ask what can be done, and not for the usual.
const HOLD: Duration = Duration::from_millis(500);

/// The covers come one after the other: the ink moves once for several.
const GATHER: Duration = Duration::from_millis(300);
/// So does what the servers tell.
const GATHER_NEWS: Duration = Duration::from_millis(50);
/// How long a page is awaited before the reader is told.
const PATIENCE: Duration = Duration::from_secs(1);
/// The same for the picture that is shown asleep, which nobody waits for: the ink moves
/// once, long before the device stops.
const PATIENCE_ASLEEP: Duration = Duration::from_secs(10);
/// How long the cover of a book is seen before its page.
const COVER_TIME: Duration = Duration::from_secs(2);
const MINUTE: Duration = Duration::from_secs(60);

/// How many pages leave something of them in the ink before it is cleaned: a picture
/// leaves more than a text.
const PAGES_BEFORE_CLEAN: usize = 8;
const TEXTS_BEFORE_CLEAN: usize = 32;

/// Told once each, on the way down.
const LOW_BATTERY: [u8; 2] = [15, 5];

/// There is little memory, and the ink shows few pictures at once.
const LIMITS: Limits = Limits {
    covers: 4 << 20,
    pages: 24 << 20,
    fitted: 24 << 20,
    decoded: 48 << 20,
    largest: 96 << 20,
};

pub enum Happening {
    Device(Event),
    News(News),
    Came(Came),
}

/// The lists that are open, one over the other, each where the reader left it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Listed {
    Home,
    Library(Browse),
    Grid(Subject),
    Downloads(Option<String>),
    Series(Key),
    Reading,
    Contents,
    Servers,
    Other,
}

#[derive(Default)]
struct Lists(Vec<(Listed, List)>);

impl Listed {
    fn of(state: &State, browse: &Browse) -> Self {
        match state.page() {
            Page::Home => Self::Home,
            Page::Grid => match state.grid().map(|it| &it.subject) {
                Some(Subject::Category(DRIVES, None)) => Self::Library(Browse {
                    card: None,
                    ..browse.clone()
                }),
                Some(subject) => Self::Grid(subject.clone()),
                None => Self::Other,
            },
            Page::Downloads => {
                Self::Downloads(state.downloads().shelf().open_set().map(str::to_owned))
            }
            Page::Series => state
                .series()
                .map_or(Self::Other, |it| Self::Series(it.series.key.clone())),
            Page::Reading => match state.novel().and_then(Novel::over) {
                Some(Over::Contents(_)) => Self::Contents,
                _ => Self::Reading,
            },
            Page::Servers => Self::Servers,
            Page::Search | Page::Asking | Page::Settings => Self::Other,
        }
    }
}

impl Lists {
    /// That of this page. Those that were over it are closed.
    fn open(&mut self, listed: Listed) -> &mut List {
        let at = match self.0.iter().position(|(it, _)| *it == listed) {
            Some(at) => at,
            None => {
                self.0.push((listed, List::default()));
                self.0.len() - 1
            }
        };
        self.0.truncate(at + 1);
        &mut self.0[at].1
    }
}

/// What the finger is on until it leaves the screen.
#[derive(Debug, Clone, Copy)]
enum Held {
    Keyboard,
    /// A slider, and its place.
    Slider(Rect, Action),
}

/// Whether the device sleeps, and what its screen then shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rest {
    Awake,
    /// The book that is read.
    Shown,
    /// What the system of the device wants.
    Lent,
}

/// The cover of the book that is opened, before its page is seen.
#[derive(Debug, Clone, Copy)]
enum Resume {
    Awaited,
    /// Its page has been ready since then.
    Due(Instant),
    /// It was awaited for too long: only what is there already is shown.
    Late,
    Shown(Instant),
}

/// What was kept by the last run.
pub struct Opened {
    chosen: Chosen,
    session: Session,
    drives: Arc<Drives>,
}

pub struct App<D> {
    device: D,
    words: &'static Words,
    writer: Writer,
    session: Session,
    books: Books,
    pictures: Pictures,
    now: Now,
    lists: Lists,
    strip: Strip,
    browse: Browse,
    letter: Option<char>,
    chosen: Chosen,
    leaf: Option<Leaf>,
    /// The book that was read last, to know when another is opened.
    opened: Option<Key>,
    resume: Option<Resume>,
    /// What the reader is told of the battery, and the last level that was told.
    notice: Option<u8>,
    warned: Option<u8>,
    finger: Finger,
    /// When it was put on the screen.
    pressed: Instant,
    held: Option<Held>,
    /// Whether the reader touched the screen since it last changed.
    is_touched: bool,
    /// What is on the screen, and what answers there.
    seen: Canvas,
    /// The last page that was whole, without what is over it.
    page: Canvas,
    places: Places<Action>,
    /// Which one it is, and since when the next is awaited.
    listed: Listed,
    awaited: Option<Instant>,
    is_told_to_wait: bool,
    pages: usize,
    /// When it is to be drawn again.
    next: Option<Instant>,
    /// Whether all of it is to be shown anew.
    is_lost: bool,
    rest: Rest,
    minute: Instant,
}

/// What was kept in this directory by the last run.
pub fn open(kept: &Path, locale: &str) -> anyhow::Result<Opened> {
    let store = Store::new(kept.join("downloads"));
    let covers = files::covers(kept.join("covers"));
    let of_drives = files::covers_of_drives(kept.join("covers-of-drives"));
    let chosen = Chosen::open(kept.join("options.json"));
    let chosen = chosen.context("cannot read what the reader chose")?;
    let kept = Kept::new(kept.to_owned());
    let places = kept
        .places()
        .context("cannot read where the books were left")?;
    let insides = kept.insides().context("cannot read what the books told")?;
    let drives = Drives::new(DRIVES, places).keeping(of_drives);
    let drives = Arc::new(drives.reading_inside(insides));
    let library = Library::open(&kept, store, covers, Arc::clone(&drives));
    let library = library.context("cannot read what was kept")?;
    let mut text = Text::default();
    text.theme = Theme::Light;
    let preferences = Preferences {
        // The screen is as narrow as a page.
        pairs: false,
        arrangement: Arrangement::of_locale(locale),
        text,
    };
    let session = Session::open(kept, library, preferences);
    let mut session = session.context("cannot read what was kept")?;
    session.state.ask_for_whole_words();
    Ok(Opened {
        chosen,
        session,
        drives,
    })
}

/// The time that the reader reads on a clock, and the date.
fn clock(words: &Words) -> (String, String) {
    let now = Zoned::now();
    (now.strftime("%H:%M").to_string(), words.date(now.date()))
}

impl<D: Device> App<D> {
    /// Shows the books of these directories, and those of the server.
    pub fn start(
        device: D,
        words: &'static Words,
        opened: Opened,
        directories: Vec<PathBuf>,
        happen: &Sender<Happening>,
    ) -> anyhow::Result<Self> {
        let writer = Writer::new([MANROPE.into()]);
        let writer = writer.context("the typeface of the interface cannot be read")?;
        let Opened {
            chosen,
            mut session,
            drives,
        } = opened;
        let news = happen.clone();
        let learn = Arc::new(move |it| news.send(Happening::News(it)).is_ok());
        let gallery = session.start(directories.clone(), LIMITS, learn)?;
        let found = happen.clone();
        let books = Books::follow(drives, directories, move || {
            let news = News::Drives { is_plugged: true };
            found.send(Happening::News(news)).ok();
        })?;
        let pictures = happen.clone();
        // Once the application has ended, nobody waits for them any more.
        let tell = Arc::new(move |came| {
            pictures.send(Happening::Came(came)).ok();
        });
        let size = device.size();
        session.act(|state| {
            state.resize((f64::from(size.0), f64::from(size.1)), 1.0);
            state.frame_novels(screen::FRAME);
            state.keep_drives_in_menu();
            state.rest();
        });
        let (time, date) = clock(words);
        let mut app = Self {
            now: Now {
                status: device.status(),
                light: device.light(),
                most_light: device.most_light(),
                time,
                date,
                is_open: false,
            },
            words,
            writer,
            session,
            books,
            pictures: Pictures::new(gallery, tell),
            lists: Lists::default(),
            strip: Strip::default(),
            browse: Browse::default(),
            letter: None,
            chosen,
            leaf: None,
            opened: None,
            resume: None,
            notice: None,
            warned: None,
            finger: Finger::new(FAR * i32::from(size.0) / DRAWN_FOR),
            pressed: Instant::now(),
            held: None,
            is_touched: false,
            seen: Canvas::new(size.0, size.1),
            page: Canvas::new(size.0, size.1),
            places: Places::default(),
            listed: Listed::Home,
            awaited: None,
            is_told_to_wait: false,
            pages: 0,
            next: Some(Instant::now()),
            is_lost: true,
            rest: Rest::Awake,
            minute: Instant::now(),
            device,
        };
        app.look_at_status();
        Ok(app)
    }

    /// Until the reader leaves, or the system wants the screen back.
    pub fn run(mut self, happenings: &Receiver<Happening>) -> io::Result<()> {
        loop {
            let wait = self.wait();
            let first = match happenings.recv_timeout(wait) {
                Ok(happening) => Some(happening),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            for happening in first.into_iter().chain(happenings.try_iter()) {
                if !self.hear(happening) {
                    return Ok(());
                }
            }
            self.keep_time();
            if self.session.state.has_left() {
                return Ok(());
            }
            if self.rest != Rest::Lent && self.next.is_some_and(|next| next <= Instant::now()) {
                self.next = None;
                self.draw()?;
            }
        }
    }

    fn wait(&self) -> Duration {
        let now = Instant::now();
        let minute = self.minute + MINUTE;
        if self.rest == Rest::Lent {
            return minute.saturating_duration_since(now);
        }
        let patience = self.awaited.filter(|_| !self.is_told_to_wait);
        let typing = self.session.state.typing_deadline_ms().map(|deadline| {
            let left = deadline.saturating_sub(self.session.now_ms());
            now + Duration::from_millis(left)
        });
        let cover = match self.resume {
            Some(Resume::Due(since)) => Some(since + PATIENCE),
            Some(Resume::Shown(since)) => Some(since + COVER_TIME),
            Some(Resume::Awaited | Resume::Late) | None => None,
        };
        let next = [
            self.next,
            cover,
            patience.map(|since| since + self.patience()),
            typing,
            Some(minute),
        ];
        let next = next.into_iter().flatten().min().unwrap_or(now);
        next.saturating_duration_since(now)
    }

    fn patience(&self) -> Duration {
        match self.rest {
            Rest::Shown => PATIENCE_ASLEEP,
            Rest::Awake | Rest::Lent => PATIENCE,
        }
    }

    fn draw_in(&mut self, delay: Duration) {
        let at = Instant::now() + delay;
        self.next = Some(self.next.map_or(at, |next| next.min(at)));
    }

    /// False when the application is to end.
    fn hear(&mut self, happening: Happening) -> bool {
        match happening {
            Happening::Device(Event::Quit) => return false,
            Happening::Device(Event::Touch(touch)) => self.touch(touch),
            Happening::Device(Event::Status) => {
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Asleep { is_lent }) => {
                self.rest = if is_lent { Rest::Lent } else { Rest::Shown };
                (self.held, self.now.is_open) = (None, false);
                (self.is_lost, self.awaited, self.is_told_to_wait) = (true, None, false);
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Awake) => {
                (self.rest, self.is_lost) = (Rest::Awake, true);
                (self.awaited, self.is_told_to_wait) = (None, false);
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Copying) if self.rest != Rest::Awake => {}
            Happening::Device(Event::Copying) => self.device.stay_awake(),
            Happening::Device(Event::Books) => self.books.look_again(),
            Happening::News(news) => self.learn(news),
            Happening::Came(came) => {
                if self.pictures.take(came) {
                    let is_read = self.session.state.page() == Page::Reading;
                    self.draw_in(if is_read { Duration::ZERO } else { GATHER });
                }
            }
        }
        true
    }

    fn learn(&mut self, news: News) {
        if matches!(news, News::Drives { .. }) {
            self.pictures.forget(DRIVES);
        }
        self.session.learn(news);
        self.change(|_| {});
        self.leave_what_is_gone();
        self.draw_in(GATHER_NEWS);
    }

    /// Does what the reader asks, and shows it at once.
    fn act(&mut self, act: impl FnOnce(&mut State)) {
        self.change(act);
        self.draw_in(Duration::ZERO);
    }

    /// Changes the state, and moves as it says.
    fn change(&mut self, change: impl FnOnce(&mut State)) {
        self.session.act(|state| {
            change(state);
            state.rest();
        });
        let screen = i32::from(self.device.size().1);
        for sign in self.session.state.take_signs() {
            match sign {
                Sign::Place(page) => self.strip.go_to(page),
                Sign::Leap(down) => {
                    let strip = &mut self.strip;
                    self.session.act(|state| {
                        state.with_pictures(|reading| strip.leap(reading, down, screen));
                    });
                }
                Sign::Nudge(_) | Sign::Start => {}
            }
        }
        self.look_at_book();
    }

    /// A book that is under way is opened on its cover.
    fn look_at_book(&mut self) {
        let book = resume::book(&self.session.state);
        let key = book.map(|book| &book.key);
        if key == self.opened.as_ref() {
            return;
        }
        let is_resumed = book.is_some_and(|book| book.progress.is_started());
        self.resume = (is_resumed && self.chosen.options.cover).then_some(Resume::Awaited);
        self.opened = key.cloned();
    }

    fn show_page(&mut self) {
        self.resume = None;
        self.draw_in(Duration::ZERO);
    }

    /// Turns on what is off.
    fn switch(&mut self, switch: Switch) {
        let kept = match switch {
            Switch::Cover => self.chosen.change(|it| it.cover = !it.cover),
            Switch::Chapters => self.chosen.change(|it| it.chapters = !it.chapters),
            Switch::Line => self.chosen.change(|it| it.line = !it.line),
            Switch::Printed => {
                let turn = |text: &mut Text| text.is_printed = !text.is_printed;
                return self.act(|state| state.change_text(turn));
            }
        };
        if let Err(error) = kept {
            error!(%error, "what the reader chose is not kept");
        }
        self.draw_in(Duration::ZERO);
    }

    // Time.

    fn keep_time(&mut self) {
        let now = Instant::now();
        if now >= self.minute + MINUTE {
            self.minute = now;
            self.device.look();
            (self.now.time, self.now.date) = clock(self.words);
            self.draw_in(Duration::ZERO);
        }
        match self.resume {
            Some(Resume::Due(since)) if now >= since + PATIENCE => {
                self.resume = Some(Resume::Late);
                self.draw_in(Duration::ZERO);
            }
            Some(Resume::Shown(since)) if now >= since + COVER_TIME => self.show_page(),
            _ => {}
        }
        let deadline = self.session.state.typing_deadline_ms();
        if deadline.is_some_and(|deadline| deadline <= self.session.now_ms()) {
            self.type_in(Input::Tick);
        }
        if let Some(since) = self.awaited
            && !self.is_told_to_wait
            && now >= since + self.patience()
        {
            self.is_told_to_wait = true;
            self.draw_in(Duration::ZERO);
        }
    }

    fn look_at_status(&mut self) {
        let network = self.now.status.network;
        self.now.status = self.device.status();
        let is_connected = |network| network == Network::Connected;
        if is_connected(self.now.status.network) && !is_connected(network) {
            self.pictures.retry();
            self.act(State::reconnect);
        }
        (self.now.time, self.now.date) = clock(self.words);
        if self.held.is_none() {
            self.now.light = self.device.light();
        }
        let Some(level) = self
            .now
            .status
            .battery
            .filter(|_| !self.now.status.is_charging)
        else {
            (self.notice, self.warned) = (None, None);
            return;
        };
        let reached = LOW_BATTERY.into_iter().filter(|low| level <= *low).min();
        if reached.is_some() && reached != self.warned {
            self.notice = Some(level);
        }
        self.warned = reached;
    }

    // The finger.

    fn touch(&mut self, touch: Touch) {
        if self.rest != Rest::Awake {
            return;
        }
        self.device.stay_awake();
        self.is_touched = true;
        let action = self.places.at(touch.x, touch.y);
        if touch.phase == Phase::Down {
            self.pressed = Instant::now();
            self.held = action.and_then(|(place, action)| match action {
                Action::Keyboard => Some(Held::Keyboard),
                Action::Light(_) | Action::Seek => Some(Held::Slider(place, *action)),
                _ => None,
            });
        }
        match self.held {
            Some(Held::Keyboard) => return self.press_key(touch),
            Some(Held::Slider(place, action)) => return self.slide(place, action, touch),
            None => {}
        }
        match self.finger.follow(touch) {
            Some(Gesture::Tap(x, y)) => {
                if let Some((_, action)) = self.places.at(x, y) {
                    let action = match *action {
                        Action::Choose(1, book)
                            if self.session.state.page() == Page::Series
                                && self.pressed.elapsed() >= HOLD =>
                        {
                            Action::Options(book)
                        }
                        action => action,
                    };
                    self.answer(action);
                }
            }
            Some(Gesture::Swipe(way, (_, y))) => self.swipe(way, y),
            None => {}
        }
    }

    fn press_key(&mut self, touch: Touch) {
        let keys = keyboard::place(self.device.size());
        let share = |at: i32, from: i32, size: i32| f64::from(at - from) / f64::from(size.max(1));
        self.type_in(Input::Touch {
            finger: 0,
            phase: match touch.phase {
                Phase::Down => text_entry::Phase::Down,
                Phase::Move => text_entry::Phase::Moved,
                Phase::Up => text_entry::Phase::Up,
            },
            x: share(touch.x, keys.x, keys.width),
            y: share(touch.y, keys.y, keys.height),
        });
    }

    fn type_in(&mut self, input: Input) {
        self.session.type_in(input);
        self.draw_in(Duration::ZERO);
    }

    fn slide(&mut self, place: Rect, action: Action, touch: Touch) {
        // The light follows the finger, and nothing is drawn on the way.
        let has_left = touch.phase == Phase::Up;
        match action {
            Action::Light(gauge) => {
                let share = share_of(place, touch.x);
                let step = (share * f64::from(self.now.most_light)).round() as u8;
                self.set_light(self.now.light.with(gauge, step));
                if has_left {
                    self.draw_in(Duration::ZERO);
                }
            }
            _ if has_left => {
                let share = share_at(place, self.device.size().0.into(), touch.x);
                self.act(|state| seek(state, share));
            }
            _ => {}
        }
    }

    fn set_light(&mut self, light: Light) {
        if light != self.now.light {
            self.now.light = light;
            self.device.set_light(light);
        }
    }

    /// Goes to the next step of the light, up or down.
    fn step_light(&mut self, gauge: Gauge, is_up: bool) {
        let light = self.now.light;
        if let Some(step) = light.step(gauge) {
            let step = if is_up {
                (step + 1).min(self.now.most_light)
            } else {
                step.saturating_sub(1)
            };
            self.set_light(light.with(gauge, step));
            self.draw_in(Duration::ZERO);
        }
    }

    fn is_covered(&self) -> bool {
        let state = &self.session.state;
        let is_over = self.now.is_open || self.browse.card.is_some() || self.resume.is_some();
        is_over || state.dialog().is_some() || state.is_opening()
    }

    /// A finger that goes to the left, or up, brings what follows. From the top of the
    /// screen, it brings the panel.
    fn swipe(&mut self, way: Way, from: i32) {
        if self.now.is_open && way == Way::Up {
            return self.toggle_panel();
        }
        if self.resume.is_some() {
            return self.show_page();
        }
        if self.is_covered() {
            return;
        }
        let edge = status::UNDER * i32::from(self.device.size().0) / DRAWN_FOR;
        if way == Way::Down && from < edge {
            return self.toggle_panel();
        }
        match (Listed::of(&self.session.state, &self.browse), way) {
            (Listed::Reading, Way::Left) => self.aside(Side::Right),
            (Listed::Reading, Way::Right) => self.aside(Side::Left),
            (Listed::Reading, Way::Up | Way::Down) if self.is_bare() => self.act(|state| {
                state.with_pictures(|reading| {
                    if reading.display() == Display::Strip {
                        reading.go(way == Way::Up);
                    }
                });
            }),
            (Listed::Reading, _) => {}
            _ => self.go_through_list(matches!(way, Way::Left | Way::Up)),
        }
    }

    fn toggle_panel(&mut self) {
        self.now.is_open = !self.now.is_open;
        self.device.look();
        (self.now.time, self.now.date) = clock(self.words);
        self.draw_in(Duration::ZERO);
    }

    /// Whatever the reader was at is closed first: these are under no page.
    fn go_to(&mut self, tab: Tab) {
        self.now.is_open = false;
        self.change(State::dismiss);
        while self.session.state.above() > 0 {
            if self.session.state.page() == Page::Asking {
                self.session.type_in(Input::Cancel);
            } else {
                self.change(close);
            }
        }
        (self.browse.author, self.browse.card) = (None, None);
        self.leaf = None;
        let top = match tab {
            Tab::Home => Top::Home,
            Tab::Library => LIBRARY,
            Tab::Search => Top::Search,
            Tab::Settings => Top::Settings,
        };
        self.act(|state| {
            if let Some(top) = state.place_of(&top) {
                state.choose_top(top);
            }
        });
        // A page that was open already goes back to its start.
        let listed = Listed::of(&self.session.state, &self.browse);
        *self.lists.open(listed) = List::default();
    }

    /// Looks at the library in another way.
    fn browse(&mut self, change: impl FnOnce(&mut Browse)) {
        self.browse.card = None;
        change(&mut self.browse);
        self.draw_in(Duration::ZERO);
    }

    /// The books may tell another name than their directory, or be gone.
    fn leave_what_is_gone(&mut self) {
        let drives = Subject::Category(DRIVES, None);
        let grid = self.session.state.grid();
        let Some(grid) = grid.filter(|it| it.subject == drives && !it.waiting) else {
            return;
        };
        if self.browse.of_author(&grid.series).is_none() {
            self.browse.author = None;
        }
        if grid.series.is_empty() {
            self.browse.card = None;
        }
    }

    /// Whether the series of an author are seen, and nothing over them.
    fn is_at_author(&self) -> bool {
        self.browse.author.is_some() && self.session.state.page() == Page::Grid
    }

    fn is_at_leaf(&self) -> bool {
        self.leaf.is_some() && self.session.state.page() == Page::Settings
    }

    fn go_through_list(&mut self, forward: bool) {
        let listed = Listed::of(&self.session.state, &self.browse);
        self.lists.open(listed).go(forward);
        self.draw_in(Duration::ZERO);
    }

    /// Whether a book is read, with nothing over its page.
    fn is_bare(&self) -> bool {
        let state = &self.session.state;
        let is_page = match (state.novel(), state.reading()) {
            (Some(novel), _) => novel.over().is_none(),
            (_, Some(reading)) => reading.control().is_none() && !reading.has_ended(),
            _ => false,
        };
        is_page && !self.is_covered()
    }

    /// Goes to what this side of the page stands for.
    fn aside(&mut self, side: Side) {
        if self.is_bare() {
            self.act(|state| state.with_pages(|pages| pages.go_aside(side == Side::Right)));
        }
    }

    fn answer(&mut self, action: Action) {
        // It was seen.
        self.notice = None;
        match action {
            Action::Nothing | Action::Keyboard | Action::Light(_) | Action::Seek => {}
            Action::Page => self.show_page(),
            // The cover is awaited, and the page answers already.
            Action::Aside(_) | Action::Controls if self.resume.is_some() => self.show_page(),
            Action::Lighter(gauge) => self.step_light(gauge, true),
            Action::Dimmer(gauge) => self.step_light(gauge, false),
            Action::Panel => self.toggle_panel(),
            Action::Tab(tab) => self.go_to(tab),
            Action::Sleep => {
                // Asked for twice, it would wake the device.
                self.places = Places::default();
                self.device.sleep();
            }
            Action::Wifi => {
                let network = self.now.status.network;
                let is_off = matches!(network, Network::Airplane | Network::Off);
                self.device.set_wifi(is_off);
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Action::Airplane => {
                let is_on = self.now.status.network == Network::Airplane;
                self.device.set_airplane(!is_on);
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Action::Notice => self.draw_in(Duration::ZERO),
            Action::Choose(row, column) => self.act(|state| state.choose(row, column)),
            Action::Top(top) => self.act(|state| state.choose_top(top)),
            Action::Options(book) => self.act(|state| state.choose_long(book)),
            Action::Kind(kind) => self.browse(|browse| browse.kind = kind),
            Action::Shown(shown) => self.browse(|browse| browse.shown = shown),
            Action::Order(order) => self.browse(|browse| browse.order = order),
            Action::Author(at) => {
                let all = self.session.state.grid().map(|grid| &grid.series);
                let authors = all.map(|all| self.browse.authors(all));
                let author = authors.and_then(|all| all.into_iter().nth(at));
                self.browse(|browse| browse.author = author.map(|it| it.name));
            }
            Action::Card(card) => {
                self.browse.card = self.browse.card.xor(Some(card));
                self.draw_in(Duration::ZERO);
            }
            Action::Letter(letter) => {
                self.letter = Some(letter);
                self.browse(|_| {});
            }
            Action::Back if self.is_at_author() => self.browse(|browse| browse.author = None),
            Action::Back if self.is_at_leaf() => {
                self.leaf = None;
                self.draw_in(Duration::ZERO);
            }
            Action::Back => self.act(State::choose_back),
            Action::Leaf(leaf) => {
                self.leaf = Some(leaf);
                self.draw_in(Duration::ZERO);
            }
            Action::Switch(switch) => self.switch(switch),
            Action::Chapter(entry) => self.act(|state| {
                open_over(state, Control::Contents);
                state.with_novel(|novel| novel.choose(0, entry));
            }),
            Action::Quit => self.act(State::choose_quit),
            Action::Aside(side) => self.aside(side),
            Action::Controls => self.act(|state| state.with_pages(|pages| pages.toggle_controls())),
            Action::Contents => self.act(|state| open_over(state, Control::Contents)),
            Action::Text => self.act(|state| open_over(state, Control::Text)),
            Action::Set(change) => self.act(|state| {
                state.with_novel(|novel| {
                    let mut text = *novel.text();
                    change.change(&mut text);
                    novel.set_text(text);
                });
            }),
            Action::Dismiss => self.act(State::dismiss),
            Action::LastPage => self.act(|state| state.with_pages(|pages| pages.come_back())),
            Action::CancelTyping => self.type_in(Input::Cancel),
            Action::ListNext => self.go_through_list(true),
            Action::ListPrevious => self.go_through_list(false),
        }
    }

    // The screen.

    fn draw(&mut self) -> io::Result<()> {
        if self.rest == Rest::Shown {
            return self.draw_asleep();
        }
        let listed = Listed::of(&self.session.state, &self.browse);
        let is_bare = self.is_bare();
        let mut scene = Scene {
            state: &self.session.state,
            pictures: &mut self.pictures,
            now: &self.now,
            words: self.words,
            list: self.lists.open(listed.clone()),
            strip: &mut self.strip,
            browse: &self.browse,
            options: self.chosen.options,
            leaf: self.leaf,
            letter: &mut self.letter,
            page: &mut self.page,
            is_told_to_wait: self.is_told_to_wait,
        };
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        let is_whole = screen::draw(&mut paint, &mut scene);
        self.pictures.tidy();
        if is_whole {
            (self.awaited, self.is_told_to_wait) = (None, false);
        } else {
            self.awaited.get_or_insert_with(Instant::now);
        }
        // Elsewhere the level is at the top of the screen.
        if let Some(level) = self.notice.filter(|_| is_bare) {
            status::low_battery(&mut paint, level, self.words);
        }
        let (canvas, places) = paint.finish();
        // The page is made ready under its cover.
        if let Some(resume) = self.resume
            && self.draw_cover(resume, is_whole)?
        {
            return Ok(());
        }
        self.places = places;
        let was_read = self.listed == Listed::Reading;
        if is_whole {
            self.listed = listed;
        }
        let area = if self.is_lost {
            Some(canvas.bounds())
        } else {
            canvas.changed(&self.seen)
        };
        if let Some(area) = area {
            let refresh = self.refresh(area, was_read);
            // A part of the screen that turns black is seen more than all of it.
            let area = if refresh == Refresh::Clean {
                canvas.bounds()
            } else {
                area
            };
            self.device.show(&canvas, area, refresh)?;
            (self.seen, self.is_lost) = (canvas, false);
            if mem::take(&mut self.is_touched) {
                self.device.has_answered();
            }
        }
        Ok(())
    }

    /// False when the page is to be shown as it is.
    fn draw_cover(&mut self, resume: Resume, is_ready: bool) -> io::Result<bool> {
        if matches!(resume, Resume::Shown(_)) && !self.is_lost {
            return Ok(true);
        }
        let is_late = matches!(resume, Resume::Late | Resume::Shown(_));
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        let state = &self.session.state;
        let words = self.words;
        match resume::draw(&mut paint, state, &mut self.pictures, words, is_late) {
            Drawn::Whole => {}
            Drawn::Awaited => {
                if is_ready && matches!(resume, Resume::Awaited) {
                    self.resume = Some(Resume::Due(Instant::now()));
                }
                return Ok(is_ready);
            }
            Drawn::Missing => {
                self.resume = None;
                return Ok(false);
            }
        }
        let (canvas, places) = paint.finish();
        self.places = places;
        self.device.show(&canvas, canvas.bounds(), Refresh::Clean)?;
        if !matches!(resume, Resume::Shown(_)) {
            self.resume = Some(Resume::Shown(Instant::now()));
        }
        // It stays while the page is awaited, which then comes on clean ink.
        self.page.clone_from(&canvas);
        (self.seen, self.is_lost) = (canvas, false);
        self.pages = PAGES_BEFORE_CLEAN.max(TEXTS_BEFORE_CLEAN);
        Ok(true)
    }

    /// The last page stays until the picture is there, or is awaited for too long.
    fn draw_asleep(&mut self) -> io::Result<()> {
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        let state = &self.session.state;
        // Those of the page are kept, to show it at once when the device wakes.
        let is_whole = sleep::draw(&mut paint, state, &mut self.pictures, self.words);
        if !is_whole && !self.is_told_to_wait {
            self.awaited.get_or_insert_with(Instant::now);
            return Ok(());
        }
        self.awaited = None;
        let (canvas, places) = paint.finish();
        self.places = places;
        if self.is_lost || canvas.changed(&self.seen).is_some() {
            self.device.show(&canvas, canvas.bounds(), Refresh::Clean)?;
            (self.seen, self.is_lost) = (canvas, false);
        }
        Ok(())
    }

    /// How the ink is to move for what changed.
    fn refresh(&mut self, area: Rect, was_read: bool) -> Refresh {
        let screen = self.seen.bounds();
        if self.is_lost {
            self.pages = 0;
            return Refresh::Clean;
        }
        if 2 * area.height < screen.height || 2 * area.width < screen.width {
            return Refresh::Part;
        }
        self.pages += 1;
        // A book is opened and closed on clean paper.
        let most = if self.session.state.novel().is_some() {
            TEXTS_BEFORE_CLEAN
        } else {
            PAGES_BEFORE_CLEAN
        };
        if self.pages >= most || was_read != (self.listed == Listed::Reading) {
            self.pages = 0;
            return Refresh::Clean;
        }
        Refresh::Page
    }
}

/// Opens this from the controls of a novel, whatever is over its page.
fn open_over(state: &mut State, control: Control) {
    state.with_novel(|novel| {
        if !matches!(novel.over(), Some(Over::Controls(_))) {
            novel.toggle_controls();
        }
        if novel.over().is_none() {
            novel.toggle_controls();
        }
        let column = novel.buttons().iter().position(|it| *it == control);
        if let Some(column) = column {
            novel.choose(0, column);
        }
    });
}

/// Closes the page that is over the others, which is not that of a question.
fn close(state: &mut State) {
    if state.page() == Page::Reading {
        // A book is only left by its controls, or from its end.
        state.with_novel(|novel| {
            if novel.over().is_none() {
                novel.toggle_controls();
            }
        });
        state.with_pictures(|reading| {
            if reading.control().is_none() && !reading.has_ended() {
                reading.toggle_controls();
            }
        });
    }
    state.choose_back();
}

/// Goes to this share of the book, from the left of the slider.
fn seek(state: &mut State, share: f64) {
    let at = |count: usize, share: f64| (share * count.saturating_sub(1) as f64).round() as usize;
    state.with_pictures(|reading| {
        let share = if reading.goes_left() {
            1.0 - share
        } else {
            share
        };
        reading.seek_to(at(reading.spread_count(), share));
    });
    state.with_novel(|novel| {
        if let Some((_, count)) = novel.spreads() {
            novel.seek_to(at(count, share));
        }
    });
}
