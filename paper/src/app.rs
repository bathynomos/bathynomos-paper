//! What the application does with what happens: a finger, the pictures that come,
//! what the servers answer.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use std::{io, mem, slice, thread};

use anyhow::Context;
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_design::text_entry::{self, Arrangement, Input, Reply};
use bathynomos_ink::canvas::{Canvas, Rect};
use bathynomos_ink::text::Writer;
use bathynomos_ink::touch::{Finger, Gesture, Phase, Places, Touch, Way};
use bathynomos_kit::downloads::Progress as Going;
use bathynomos_kit::servers::Account as _;
use bathynomos_kit::shelf::Line;
use bathynomos_reader_core::copies::{Copy, Store};
use bathynomos_reader_core::drive::Drives;
use bathynomos_reader_core::files;
use bathynomos_reader_core::gallery::Limits;
use bathynomos_reader_core::library::Library;
use bathynomos_reader_core::novel::MANROPE;
use bathynomos_reader_core::novel::reading::{Control, Novel, Over};
use bathynomos_reader_core::novel::text::{Text, Theme};
use bathynomos_reader_core::picture::Tones;
use bathynomos_reader_core::reading::{Control as ComicControl, Display, Paged, Reading};
use bathynomos_reader_core::server::{Guest, Tunnel};
use bathynomos_reader_core::session::Session;
use bathynomos_reader_core::shelf::{Book, Key};
use bathynomos_reader_core::state::{
    Asking, DRIVES, Grid, News, Notice, Page, Preferences, Question as Asked, Row, SeriesPage,
    Setting, Sign, State, Subject, Top,
};
use bathynomos_reader_core::worker::Kept;
use jiff::{SignedDuration, Timestamp, Zoned};
use tracing::{error, warn};

use crate::action::{
    Action, Ask, Audio as Listen, Devices, Gauge, Leaf, Networks, Pick, Queued, Radio, Side, Sort,
    Switch, Tab,
};
use crate::audio::guest::{self, Audiobookshelf};
use crate::audio::{self, Audio, Chosen as Heard};
use crate::back::{Back, Place};
use crate::books;
use crate::choosing::Choosing;
use crate::clock::{self, Told};
use crate::device::{Button, Device, Event, Found, Light, Link, Nearby, Network, Refresh};
use crate::finishing::{Finishing, PUT_OFF, Work};
use crate::last::{Last, Named};
use crate::library::{self, Browse};
use crate::options::Chosen;
use crate::pace::{Left, Pace};
use crate::paint::{DRAWN_FOR, Painter, share_at, share_of};
use crate::pictures::{Came, Pictures};
use crate::screen::cable::{self, Cable};
use crate::screen::downloads::Item;
use crate::screen::resume::{self, Drawn};
use crate::screen::sleep::Playing;
use crate::screen::{self, LIBRARY, List, Queue, Scene, Strip, keyboard, sleep};
use crate::status::{self, Now};
use crate::tailscale::{self, Need, Stage, Tailscale};
use crate::typing::{Question, Typing};
use crate::update::{Package, Standing, Updates};
use crate::vigil::{self, Vigil};
use crate::words::Words;

/// How much larger a page is seen, when it is: its quarters go over each other, for what
/// is cut at the edge of one to be whole in the next.
const ZOOM: f64 = 1.9;

/// How far a finger goes before it is no tap any more.
const FAR: i32 = 40;

/// How long a finger stays to ask what can be done, and not for the usual.
const HOLD: Duration = Duration::from_millis(500);

/// The covers come one after the other: the ink moves once for several.
const GATHER: Duration = Duration::from_millis(300);
/// So does what the servers tell.
const GATHER_NEWS: Duration = Duration::from_millis(50);
/// How far a copy is is told less often than it changes.
const GATHER_COPIED: Duration = Duration::from_secs(10);
/// How long what the reader opens is awaited before they are told.
const PATIENCE: Duration = Duration::from_secs(1);
/// The same for the next page of a comic, which is most often there by then: its number
/// comes in its place, to go on from page to page.
const PATIENCE_FOR_PAGE: Duration = Duration::from_millis(300);
/// The same once a number is shown: what is ready comes within this, without its own.
const PATIENCE_FOR_NUMBER: Duration = Duration::from_millis(100);
/// The same for the picture that is shown asleep, which nobody waits for: the ink moves
/// once, long before the device stops.
const PATIENCE_ASLEEP: Duration = Duration::from_secs(10);
/// How long the cover of a book is seen before its page.
const COVER_TIME: Duration = Duration::from_secs(2);
/// How long a Wi-Fi that was turned on has to join a network, before the reader is told
/// that it did not. It may still do so later.
const JOINING_TIME: Duration = Duration::from_secs(45);
const MINUTE: Duration = Duration::from_secs(60);
/// The time of the device is not changed for less.
const NEAR: SignedDuration = SignedDuration::from_secs(2);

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
    tones: Tones::Greys,
};

pub enum Happening {
    Device(Event),
    /// That of the network, if it answered.
    Time(Option<Told>),
    News(News),
    Came(Came),
    /// Something is known of what can be listened to, or has changed in what is played.
    Audio,
    /// More of what is listened to was copied from a server.
    Copied,
    /// What is awaited to go through Tailscale.
    Tailscale(Stage),
    /// How far a newer version is.
    Update(Standing),
}

/// Why the application ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Left,
    /// A newer version is there, and is to start in its place.
    Updated,
    /// A computer wants the drive of the books.
    Wanted,
    /// The reader wants the device to restart, or to be off.
    Restarted,
    TurnedOff,
    /// The reader wants Paper removed from the device, which then restarts.
    Removed,
}

/// The lists that are open, one over the other, each where the reader left it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Listed {
    Home,
    Library(Browse),
    Grid(Subject),
    Downloads(Sort, Option<String>),
    Series(Key),
    Picking,
    Reading,
    Contents,
    Servers,
    Leaf(Leaf),
    /// What was looked for among them, if something was.
    Records(audio::Kind, Browse, Option<String>),
    Record(audio::Kind, String),
    Chapters,
    Other,
}

#[derive(Default)]
struct Lists(Vec<(Listed, List)>);

impl Listed {
    fn of(state: &State, browse: &Browse, sort: Sort, leaf: Option<Leaf>) -> Self {
        match state.page() {
            Page::Home => Self::Home,
            Page::Grid => match state.grid().map(|it| &it.subject) {
                Some(Subject::Everything) => Self::Library(browse.without_card()),
                Some(subject) => Self::Grid(subject.clone()),
                None => Self::Other,
            },
            Page::Downloads => {
                let open = state.downloads().shelf().open_set();
                Self::Downloads(sort, open.map(str::to_owned))
            }
            Page::Series => state
                .series()
                .map_or(Self::Other, |it| Self::Series(it.series.key.clone())),
            Page::Reading => match state.novel().and_then(Novel::over) {
                Some(Over::Contents(_)) => Self::Contents,
                _ => Self::Reading,
            },
            Page::Servers => Self::Servers,
            Page::Settings => leaf.map_or(Self::Other, Self::Leaf),
            Page::Search | Page::Asking => Self::Other,
        }
    }
}

/// The book whose pages are open.
fn read(state: &State) -> Option<&Key> {
    if state.page() != Page::Reading {
        return None;
    }
    let novel = state.novel().map(|novel| &novel.book.key);
    novel.or_else(|| state.reading().map(|reading| &reading.book.key))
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
    /// What else answers when the finger stays, and when it does.
    Long(Action, Instant),
    /// It has answered: nothing more comes of this touch.
    Answered,
}

/// Whether the device sleeps, and what its screen then shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rest {
    Awake,
    /// The book that is read.
    Shown,
    /// What the system of the device wants.
    Lent,
    /// That the battery is empty, until the system turns the device off.
    Empty,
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
    last: Last,
    chosen: Chosen,
    back: Back,
    library: Arc<Library>,
    session: Session,
    drives: Arc<Drives>,
    tailscale: Option<Arc<Tailscale>>,
    are_all_servers: bool,
    keys: Keyring,
    updates: Option<Updates>,
    kept: PathBuf,
}

/// Where the reader puts what they read, and what they listen to.
pub struct Directories {
    pub books: Vec<PathBuf>,
    pub audiobooks: PathBuf,
    pub music: PathBuf,
}

pub struct App<D> {
    device: D,
    /// What the device was told of the sound.
    was_playing: bool,
    words: &'static Words,
    writer: Writer,
    library: Arc<Library>,
    session: Session,
    tailscale: Option<Arc<Tailscale>>,
    stage: Option<Stage>,
    /// Tailscale does not know this device any more.
    is_unknown: bool,
    /// None of the servers was lost with a damaged file: one of those may still need
    /// what Tailscale keeps.
    are_all_servers: bool,
    updates: Option<Updates>,
    end: End,
    back: Back,
    /// Where the reader was before a computer had the drive, until Paper is there again.
    due: Option<Place>,
    pictures: Pictures,
    last: Last,
    now: Now,
    audio: Audio,
    lists: Lists,
    strip: Strip,
    browse: Browse,
    queue: Queue,
    pace: Pace<Key>,
    pace_of_audio: Pace<String>,
    choosing: Option<Choosing>,
    /// Whether only what is on the device is shown, until the network comes or goes.
    is_only_here: Option<bool>,
    letter: Option<char>,
    are_displays_open: bool,
    chosen: Chosen,
    leaf: Option<Leaf>,
    typing: Option<Typing>,
    asked: Option<Ask>,
    /// What is done once the Wi-Fi is there.
    errand: Option<Action>,
    /// When the Wi-Fi was turned on for it.
    turned_on: Instant,
    /// The reader opened something while the Wi-Fi was off, which a server may not answer.
    has_chosen_offline: bool,
    /// What is shown of it over the page.
    radio: Option<Radio>,
    /// The network that a question is about.
    network: Option<Found>,
    /// What a question is about, reached by Bluetooth.
    nearby: Option<Nearby>,
    /// The book that was read last, to know when another is opened.
    opened: Option<Key>,
    resume: Option<Resume>,
    /// What the reader is told of the battery, and the last level that was told.
    notice: Option<u8>,
    warned: Option<u8>,
    finger: Finger,
    /// What it was put on, when that does not wait for it to leave.
    held: Option<Held>,
    /// Whether the reader touched the screen since it last changed.
    is_touched: bool,
    /// What is on the screen, and what answers there.
    seen: Canvas,
    /// The last page that was whole, or its number, without what is over it.
    page: Canvas,
    places: Places<Action>,
    /// Which one it is.
    listed: Listed,
    /// The book whose page it is, if any.
    entered: Option<Key>,
    finishing: Finishing,
    /// Until when the next page is awaited before the reader is told.
    awaited: Option<Instant>,
    is_told_to_wait: bool,
    /// The one of a comic that is awaited.
    awaited_page: Option<usize>,
    /// The one that is on the screen, of a size or another.
    seen_page: Option<usize>,
    /// Its number, or that of another, is in its place.
    is_number_shown: bool,
    pages: usize,
    /// When it is to be drawn again.
    next: Option<Instant>,
    /// Whether all of it is to be shown anew.
    is_lost: bool,
    rest: Rest,
    /// When the next one starts.
    minute: Instant,
    vigil: Vigil,
    time: Zoned,
    /// When the network is to be asked for the time.
    time_due: clock::Due,
    is_time_asked: bool,
    /// The network set the time, and where the reader is was never told.
    is_zone_due: bool,
    happen: Sender<Happening>,
}

/// What the reader chose, as it is in the directory of what is kept.
pub fn chosen(kept: &Path) -> anyhow::Result<Chosen> {
    let chosen = Chosen::open(kept.join("options.json"));
    chosen.context("cannot read what the reader chose")
}

/// What was kept in this directory by the last run. Programs that are fetched are put in
/// that of the `programs`, if there is one. Newer versions are for the `package`.
pub fn open(
    kept: &Path,
    programs: Option<&Path>,
    package: Option<Package>,
    locale: &str,
    happen: &Sender<Happening>,
) -> anyhow::Result<Opened> {
    let chosen = chosen(kept)?;
    let tailscale = programs.map(|programs| {
        let tell = happen.clone();
        // Once the application has ended, nobody waits for it any more.
        let tell = move |stage| {
            tell.send(Happening::Tailscale(stage)).ok();
        };
        let tailscale = Tailscale::new(programs.join("tailscale"), chosen.options.name(), tell);
        tailscale.end_what_is_left();
        Arc::new(tailscale)
    });
    let tunnel = tailscale.clone().map(|it| it as Arc<dyn Tunnel>);
    let keys = guest::keys(kept);
    let guest = Some(Arc::new(Audiobookshelf::new(keys.clone())) as Arc<dyn Guest>);
    let store = Store::new(kept.join("downloads"));
    let covers = files::covers(kept.join("covers"));
    let of_drives = files::covers_of_drives(kept.join("covers-of-drives"));
    let last = Last::open(kept.join("last-cover"));
    let back = Back::new(kept.join("back.json"));
    let directory = kept.to_owned();
    let kept = Kept::new(kept.to_owned());
    let places = kept
        .places()
        .context("cannot read where the books were left")?;
    let insides = kept.insides().context("cannot read what the books told")?;
    let drives = Drives::new(DRIVES, places).keeping(of_drives);
    let drives = Arc::new(drives.reading_inside(insides));
    let library = Library::open(&kept, store, covers, tunnel, guest, Arc::clone(&drives));
    let library = library.context("cannot read what was kept")?;
    let mut text = Text::default();
    (text.theme, text.is_printed) = (Theme::Light, true);
    let preferences = Preferences {
        // The screen is as narrow as a page.
        pairs: false,
        arrangement: Arrangement::of_locale(locale),
        text,
    };
    let are_all_servers = kept.servers().are_all();
    let session = Session::open(kept, Arc::clone(&library), preferences);
    let mut session = session.context("cannot read what was kept")?;
    session.state.ask_for_whole_words();
    Ok(Opened {
        chosen,
        last,
        back,
        library,
        session,
        drives,
        tailscale,
        are_all_servers,
        keys,
        updates: package.map(|package| Updates::new(package, happen.clone())),
        kept: directory,
    })
}

impl<D: Device> App<D> {
    /// Shows what is in these directories, and the books of the servers. The `words` are
    /// those of the device.
    pub fn start(
        device: D,
        words: &'static Words,
        opened: Opened,
        directories: Directories,
        happen: &Sender<Happening>,
    ) -> anyhow::Result<Self> {
        let writer = Writer::new([MANROPE.into()]);
        let writer = writer.context("the typeface of the interface cannot be read")?;
        let Opened {
            chosen,
            last,
            back,
            library,
            mut session,
            drives,
            tailscale,
            are_all_servers,
            keys,
            updates,
            kept,
        } = opened;
        let news = happen.clone();
        let learn = Arc::new(move |it| news.send(Happening::News(it)).is_ok());
        session.act(State::join_shelves);
        let gallery = session.start(directories.books, LIMITS, learn)?;
        let found = happen.clone();
        books::read_inside(drives, move || {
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
            state.rest();
        });
        session.zone = clock::zone(chosen.options.zone.as_deref());
        let words = chosen.options.words(words);
        let place_of = |directory, covers| audio::Place {
            directory,
            covers: files::covers(kept.join(covers)).map(|it| it.of("device")),
        };
        let covers_of_servers = files::covers(kept.join("covers-of-audio"));
        let shelves = Arc::clone(library.shelves());
        let servers = audio::Servers::new(shelves, keys, &kept, covers_of_servers, happen)?;
        let audio = Audio::open(
            (
                place_of(directories.audiobooks, "covers-of-audiobooks"),
                place_of(directories.music, "covers-of-music"),
            ),
            servers,
            &kept,
            device.output(),
            happen,
        )?;
        let mut app = Self {
            now: Now::of(&device),
            words,
            audio,
            writer,
            library,
            session,
            tailscale,
            stage: None,
            is_unknown: false,
            are_all_servers,
            updates,
            end: End::Left,
            due: back.take(),
            back,
            pictures: Pictures::new(gallery, tell),
            last,
            lists: Lists::default(),
            strip: Strip::default(),
            browse: Browse::default(),
            queue: Queue::default(),
            pace: Pace::default(),
            pace_of_audio: Pace::default(),
            choosing: None,
            is_only_here: None,
            letter: None,
            are_displays_open: false,
            chosen,
            leaf: None,
            typing: None,
            asked: None,
            errand: None,
            turned_on: Instant::now(),
            has_chosen_offline: false,
            network: None,
            radio: None,
            nearby: None,
            opened: None,
            resume: None,
            notice: None,
            warned: None,
            finger: Finger::new(FAR * i32::from(size.0) / DRAWN_FOR),
            held: None,
            is_touched: false,
            seen: Canvas::new(size.0, size.1),
            page: Canvas::new(size.0, size.1),
            places: Places::default(),
            listed: Listed::Home,
            entered: None,
            finishing: Finishing::default(),
            awaited: None,
            is_told_to_wait: false,
            awaited_page: None,
            seen_page: None,
            is_number_shown: false,
            pages: 0,
            next: Some(Instant::now()),
            is_lost: true,
            was_playing: false,
            rest: Rest::Awake,
            minute: Instant::now(),
            vigil: Vigil::new(Instant::now()),
            time: Zoned::now(),
            time_due: clock::Due::now(),
            is_time_asked: false,
            is_zone_due: false,
            happen: happen.clone(),
            device,
        };
        app.look_at_status();
        app.follow_tailscale();
        app.follow_servers();
        app.go_back_there();
        Ok(app)
    }

    /// Until the reader leaves, or the system wants the screen back. What is shown last
    /// stays until the device is let go of.
    pub fn run(mut self, happenings: &Receiver<Happening>) -> io::Result<(End, D)> {
        let ended = self.go_on(happenings);
        self.audio.keep_place();
        let ended = ended.and_then(|()| match self.end {
            End::Wanted => {
                self.keep_where();
                self.show_cable()
            }
            End::Restarted => self.show_ending(self.words.restarting),
            End::Removed => self.show_ending(self.words.removing),
            End::TurnedOff => self.show_ending(self.words.turned_off),
            End::Left | End::Updated => Ok(()),
        });
        let Self {
            mut device,
            session,
            tailscale,
            audio,
            end,
            ..
        } = self;
        // The servers are told where the reader is before it ends.
        drop(session);
        audio.end();
        device.tell_playing(false);
        if let Some(tailscale) = tailscale {
            tailscale.follow(Need::Over);
        }
        ended.map(|()| (end, device))
    }

    fn go_on(&mut self, happenings: &Receiver<Happening>) -> io::Result<()> {
        loop {
            let wait = self.wait();
            let first = match happenings.recv_timeout(wait) {
                Ok(happening) => Some(happening),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return Ok(()),
            };
            for happening in first.into_iter().chain(happenings.try_iter()) {
                if !self.hear(happening) || self.end != End::Left {
                    return Ok(());
                }
                self.follow_tailscale();
                self.follow_servers();
            }
            self.keep_time();
            let is_playing = self.audio.is_playing();
            if mem::replace(&mut self.was_playing, is_playing) != is_playing {
                self.device.tell_playing(is_playing);
                self.draw_in(Duration::ZERO);
            }
            if self.session.state.has_left() || self.end != End::Left {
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
        if self.rest == Rest::Lent {
            let next = self.finishing.next();
            let next = [next, self.audio.next(false), Some(self.minute)];
            let next = next.into_iter().flatten().min().unwrap_or(now);
            return next.saturating_duration_since(now);
        }
        let patience = self.awaited.filter(|_| !self.is_told_to_wait);
        let typing = self.typing_deadline_ms().map(|deadline| {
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
            patience,
            typing,
            self.long_press().map(|(_, due)| due),
            self.end_of_joining(),
            Some(self.minute),
            self.bedtime(),
            self.next_try(),
            self.finishing.next(),
            self.audio.next(self.tells_what_is_heard()),
        ];
        let next = next.into_iter().flatten().min().unwrap_or(now);
        next.saturating_duration_since(now)
    }

    fn patience(&self) -> Duration {
        match self.rest {
            Rest::Shown => PATIENCE_ASLEEP,
            Rest::Awake if self.is_comic_open() => PATIENCE_FOR_PAGE,
            Rest::Awake | Rest::Lent | Rest::Empty => PATIENCE,
        }
    }

    /// One of its pages was seen already.
    fn is_comic_open(&self) -> bool {
        self.comic_page().is_some() && !self.is_entering()
    }

    fn comic_page(&self) -> Option<usize> {
        self.session.state.reading().map(Reading::page)
    }

    fn draw_in(&mut self, delay: Duration) {
        let at = Instant::now() + delay;
        self.next = Some(self.next.map_or(at, |next| next.min(at)));
    }

    /// False when the application is to end.
    fn hear(&mut self, happening: Happening) -> bool {
        match happening {
            Happening::Device(Event::Quit) => {
                self.end = End::Left;
                return false;
            }
            Happening::Device(Event::Touch(touch, at)) => self.touch(touch, at),
            Happening::Device(Event::Pinch { around, is_apart }) => {
                if self.rest == Rest::Awake {
                    self.held = Some(Held::Answered);
                    self.answer(if is_apart {
                        Action::Enlarge(around.0, around.1)
                    } else {
                        Action::WholePage
                    });
                }
            }
            Happening::Device(Event::Turn { is_forward }) => self.turn(is_forward),
            Happening::Device(Event::Listen(button)) => {
                self.press(button);
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Status) => {
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Held) if self.rest == Rest::Awake => {
                self.now.is_open = false;
                self.leave_question();
                self.asked = Some(Ask::Power);
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Held) => {}
            Happening::Device(Event::Refused(refusal)) => {
                // Asleep, the switch alone tells it once the device wakes.
                if self.rest == Rest::Awake && !self.is_busy() {
                    self.asked = Some(Ask::NoStart(refusal));
                }
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Asleep { is_lent }) => {
                self.rest = if is_lent { Rest::Lent } else { Rest::Shown };
                self.session.set_down();
                (self.held, self.now.is_open) = (None, false);
                (self.audio.is_timer_open, self.is_lost) = (false, true);
                self.leave_question();
                if self.has_controls() {
                    self.change(|state| state.with_pages(|pages| pages.toggle_controls()));
                }
                (self.awaited, self.is_told_to_wait) = (None, false);
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Stopping) => self.finishing.end_soon(Instant::now()),
            Happening::Device(Event::Awake) => {
                self.finishing.wake();
                self.wake();
                self.vigil = Vigil::new(Instant::now());
                (self.awaited, self.is_told_to_wait) = (None, false);
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Computer) => {
                self.end = End::Wanted;
                return false;
            }
            Happening::Device(Event::Emptied) if self.rest != Rest::Lent => {
                (self.rest, self.is_lost) = (Rest::Empty, true);
                self.pause();
                self.session.set_down();
                (self.held, self.now.is_open) = (None, false);
                self.leave_question();
                self.draw_in(Duration::ZERO);
            }
            Happening::Device(Event::Emptied) => {}
            Happening::Time(time) => self.learn_time(time),
            Happening::News(news) => self.learn(news),
            Happening::Tailscale(stage) => {
                match stage {
                    Stage::Unknown => self.is_unknown = true,
                    Stage::Linked => self.is_unknown = false,
                    _ => {}
                }
                self.stage = Some(stage);
                self.draw_in(Duration::ZERO);
            }
            Happening::Update(standing) => {
                if let Some(updates) = &mut self.updates {
                    let was_fetching = matches!(updates.standing(), Standing::Fetching(..));
                    updates.learn(standing);
                    // The reader who went elsewhere is not disturbed.
                    let is_ready = matches!(updates.standing(), Standing::Ready(_));
                    if is_ready && was_fetching && self.is_at_update() {
                        self.end = End::Updated;
                    }
                    self.draw_in(Duration::ZERO);
                }
            }
            Happening::Audio => {
                self.audio.look();
                self.draw_in(GATHER_NEWS);
            }
            Happening::Copied => {
                let has_changed = self.audio.servers.look_at_copies();
                if has_changed {
                    self.leave_what_is_gone();
                    self.draw_in(GATHER_NEWS);
                } else if self.shows_copies() {
                    self.draw_in(GATHER_COPIED);
                }
            }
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
        let copied = self.is_copied();
        let is_only_copied = matches!(news, News::Copying(..));
        let is_time_told = self.time_left().all.is_some();
        if matches!(news, News::Drives { .. }) {
            self.pictures.forget(DRIVES);
        }
        self.session.learn(news);
        self.change(|_| {});
        self.look_at_opening();
        self.pace.follow(&self.session.state, Instant::now());
        self.leave_what_is_gone();
        self.go_back_there();
        // The reader waits for that time.
        let is_same = copied == self.is_copied() && is_time_told == self.time_left().all.is_some();
        self.draw_in(if is_only_copied && is_same {
            GATHER_COPIED
        } else {
            GATHER_NEWS
        });
    }

    fn time_left(&self) -> Left {
        self.pace.left(&self.session.state, Instant::now())
    }

    fn keep_where(&self) {
        let state = &self.session.state;
        let read = resume::book(state).and_then(|book| self.named(&book.key));
        let place = match (read, state.home.menu.page()) {
            (Some(book), _) => Place::Book(book),
            (None, Top::Settings) => Place::Settings,
            (None, top) if *top == LIBRARY => Place::Library,
            (None, _) => return,
        };
        self.back.keep(&place);
    }

    /// Opens what the reader left to a computer, as soon as it is known.
    fn go_back_there(&mut self) {
        match &self.due {
            None => {}
            Some(Place::Library) => self.go_to(Tab::Library),
            Some(Place::Settings) => self.go_to(Tab::Settings),
            Some(Place::Book(book)) => {
                let Some(column) = self.column_of(book) else {
                    return;
                };
                self.act(|state| state.choose(0, column));
            }
        }
        self.due = None;
    }

    /// Where this book is among those that are under way.
    fn column_of(&self, book: &Named) -> Option<usize> {
        let Some(Row::Started(books)) = self.session.state.home.rows.all().first() else {
            return None;
        };
        let is_it = |it: &Book| self.named(&it.key).as_ref() == Some(book);
        books.iter().position(is_it)
    }

    fn named(&self, book: &Key) -> Option<Named> {
        let name = self.library.shelves().lasting_name(book)?;
        let is_of_server = book.shelf != DRIVES;
        Some(Named { name, is_of_server })
    }

    /// The books that are copied now.
    fn is_copied(&self) -> Vec<Key> {
        let state = &self.session.state;
        let queue = state.queue().into_iter().map(|it| &it.book.key);
        let is_part = |book: &&Key| matches!(state.copy(book), Some(Copy::Part(..)));
        queue.filter(is_part).cloned().collect()
    }

    /// The list that is open.
    fn listed(&self) -> Listed {
        let sort = self.queue.sort;
        match self.audio.over {
            Some(audio::Over::Player) => return Listed::Other,
            Some(audio::Over::Chapters) => return Listed::Chapters,
            None if self.queue.is_open => return Listed::Downloads(sort, None),
            None if let Some((_, record)) = self.audio.page() => {
                return Listed::Record(record.kind, record.id.clone());
            }
            None if self.audio.is_open => {
                let browse = self.audio.browse().without_card();
                let searched = self.audio.searched().map(str::to_owned);
                return Listed::Records(self.audio.kind, browse, searched);
            }
            None => {}
        }
        if self.choosing.is_some() {
            return Listed::Picking;
        }
        Listed::of(&self.session.state, &self.browse, sort, self.leaf)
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
                    // There is only a number to go down from.
                    let is_unseen = self.is_number_shown;
                    self.session.act(|state| {
                        state.with_pictures(|reading| {
                            if is_unseen {
                                strip.pass(reading, down);
                            } else {
                                strip.leap(reading, down, screen);
                            }
                        });
                    });
                }
                Sign::Nudge(_) | Sign::Start => {}
            }
        }
        let state = &self.session.state;
        self.choosing.take_if(|choosing| !choosing.is_open(state));
        self.look_at_book();
        self.forget_who_left();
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
        if let Some(key) = key {
            self.last.follow(self.named(key));
        }
        self.opened = key.cloned();
    }

    /// Nothing is left to see of a server once the reader has signed out of it.
    fn forget_who_left(&mut self) {
        let Some(book) = self.last.book().filter(|it| it.is_of_server) else {
            return;
        };
        let mut servers = self.session.state.servers().iter();
        let is_of = |owner: &str| {
            let rest = book.name.strip_prefix(owner);
            rest.is_some_and(|rest| rest.starts_with(' '))
        };
        if self.are_all_servers && !servers.any(|(_, it)| is_of(&it.account.owner())) {
            self.last.follow(None);
        }
    }

    fn show_page(&mut self) {
        self.resume = None;
        self.draw_in(Duration::ZERO);
    }

    /// Whether the reader is asked for the way to a server.
    fn is_asked_a_server(&self) -> bool {
        let asking = self.session.state.asking();
        asking.is_some_and(|it| match it.question {
            Asked::Address | Asked::Name | Asked::Password | Asked::OtherAddress(_) => true,
            Asked::Search | Asked::ServerName => false,
        })
    }

    fn follow_tailscale(&mut self) {
        let is_asked = self.is_asked_a_server();
        if !is_asked {
            self.stage = None;
        }
        let Some(tailscale) = &self.tailscale else {
            return;
        };
        let mut servers = self.session.state.servers().iter();
        let has_one = servers.any(|(_, it)| tailscale::leads_to(&it.account));
        tailscale.follow(if is_asked {
            Need::Asked
        } else if has_one || self.session.state.is_linking() || !self.are_all_servers {
            Need::Kept
        } else {
            Need::Nothing
        });
    }

    /// What is listened to comes from the same servers as the books.
    fn follow_servers(&mut self) {
        let servers = self.session.state.servers().iter();
        let accounts = servers.map(|(_, it)| &it.account);
        self.audio.follow(accounts, self.are_all_servers);
    }

    /// Whether how far the songs are is on the screen.
    fn shows_copies(&self) -> bool {
        let is_page = self.queue.is_open || self.session.state.page() == Page::Downloads;
        self.audio.over.is_none() && (is_page || self.audio.page().is_some())
    }

    /// Turns on what is off.
    fn switch(&mut self, switch: Switch) {
        if switch == Switch::NetworkTime {
            self.time_due = clock::Due::now();
        }
        let kept = match switch {
            Switch::Start => {
                if self.device.opens_at_start() == Some(true) {
                    self.device.set_opens_at_start(false);
                } else {
                    self.asked = Some(Ask::Start);
                }
                return self.draw_in(Duration::ZERO);
            }
            Switch::NetworkTime => self
                .chosen
                .change(|it| it.is_on_network_time = !it.is_on_network_time),
            Switch::Cover => self.chosen.change(|it| it.cover = !it.cover),
            Switch::Chapters => self.chosen.change(|it| it.chapters = !it.chapters),
            Switch::Line => self.chosen.change(|it| it.line = !it.line),
            Switch::Printed => {
                let turn = |text: &mut Text| text.is_printed = !text.is_printed;
                return self.act(|state| state.change_text(turn));
            }
        };
        self.has_chosen(kept);
        self.follow_network_time();
    }

    fn has_chosen(&mut self, kept: io::Result<()>) {
        if let Err(error) = kept {
            error!(%error, "what the reader chose is not kept");
        }
        self.draw_in(Duration::ZERO);
    }

    // Time.

    fn keep_time(&mut self) {
        let now = Instant::now();
        if now >= self.minute {
            self.device.look();
            self.tell_time();
            self.follow_network_time();
            if let Some(tailscale) = &self.tailscale {
                tailscale.rest_when_idle(tailscale::OPEN_FOR);
            }
            self.draw_in(Duration::ZERO);
        }
        self.wait_for_reader(now);
        if self.end_of_joining().is_some_and(|end| now >= end) {
            self.asked = Some(Ask::NoWifi);
            self.draw_in(Duration::ZERO);
        }
        if let Some((action, _)) = self.long_press().filter(|(_, due)| now >= *due) {
            self.held = Some(Held::Answered);
            self.answer(action);
        }
        let is_told = self.tells_what_is_heard();
        if self.audio.next(is_told).is_some_and(|next| now >= next) {
            self.audio.keep_time(now);
            if is_told {
                self.draw_in(Duration::ZERO);
            }
        }
        if self.finishing.is_due(now) {
            let under_way = self.library.underway();
            let under_way = [under_way, self.audio.servers.downloads().underway()];
            let mut under_way = under_way.into_iter().flatten();
            let is_copying = under_way.any(|it| matches!(it.progress, Going::Copying(_)));
            let is_listening = self.audio.is_playing();
            let work = if is_listening {
                Some(Work::Listening)
            } else {
                is_copying.then_some(Work::Copying)
            };
            let (battery, is_charging) = (self.now.status.battery, self.now.status.is_charging);
            if self.finishing.goes_on(now, work, battery, is_charging) {
                self.device.put_off_stop(PUT_OFF);
            } else if is_listening {
                // It would only go on once the device wakes.
                self.pause();
            }
        }
        if self.next_try().is_some_and(|again| now >= again) {
            self.pictures.retry();
        }
        match self.resume {
            Some(Resume::Due(since)) if now >= since + PATIENCE => {
                self.resume = Some(Resume::Late);
                self.draw_in(Duration::ZERO);
            }
            Some(Resume::Shown(since)) if now >= since + COVER_TIME => self.show_page(),
            _ => {}
        }
        let deadline = self.typing_deadline_ms();
        if deadline.is_some_and(|deadline| deadline <= self.session.now_ms()) {
            self.type_in(Input::Tick);
        }
        if let Some(until) = self.awaited
            && !self.is_told_to_wait
            && now >= until
        {
            self.is_told_to_wait = true;
            self.draw_in(Duration::ZERO);
        }
    }

    fn tell_time(&mut self) {
        let now = self.now.tell_time(self.words, &self.session.zone);
        let second = u64::try_from(now.second()).unwrap_or(0);
        self.minute = Instant::now() + MINUTE.saturating_sub(Duration::from_secs(second));
        self.time = now;
    }

    fn set_time(&mut self, time: Timestamp) {
        self.device.set_time(time);
        self.tell_time();
        self.draw_in(Duration::ZERO);
    }

    /// Asks the network once each time it is there, and again until it answers, less
    /// and less often.
    fn follow_network_time(&mut self) {
        let is_there = self.now.status.network == Network::Connected;
        if !self.time_due.is_now()
            || self.is_time_asked
            || !is_there
            || !self.chosen.options.is_on_network_time
        {
            return;
        }
        self.time_due.asked();
        self.is_time_asked = true;
        let tell = self.happen.clone();
        let asked = thread::Builder::new()
            .name("time".to_owned())
            .spawn(move || {
                let time = clock::ask_network();
                if let Err(error) = &time {
                    warn!(%error, "the network does not tell the time");
                }
                // The application may have ended.
                tell.send(Happening::Time(time.ok())).ok();
            });
        if let Err(error) = asked {
            self.is_time_asked = false;
            warn!(%error, "the network is not asked for the time");
        }
    }

    fn learn_time(&mut self, told: Option<Told>) {
        self.is_time_asked = false;
        match told.map(|it| it.behind()) {
            None => {
                self.time_due.not_told();
                self.follow_network_time();
            }
            Some(behind) if self.chosen.options.is_on_network_time => {
                let options = &self.chosen.options;
                self.is_zone_due = options.zone.is_none() && !options.is_zone_asked;
                if behind.abs() >= NEAR {
                    match Timestamp::now().checked_add(behind) {
                        Ok(time) => self.set_time(time),
                        Err(error) => warn!(%error, "the network tells no time"),
                    }
                }
                self.draw_in(Duration::ZERO);
            }
            Some(_) => {}
        }
    }

    /// When a server that did not answer is asked again for the pictures.
    fn next_try(&self) -> Option<Instant> {
        let is_of_use = self.rest == Rest::Awake && self.now.status.network == Network::Connected;
        self.pictures.again().filter(|_| is_of_use)
    }

    fn bedtime(&self) -> Option<Instant> {
        let is_awake = self.rest == Rest::Awake;
        self.vigil
            .end(self.chosen.options.patience)
            .filter(|_| is_awake)
    }

    fn wait_for_reader(&mut self, now: Instant) {
        if self.rest == Rest::Awake {
            match self.vigil.order(self.chosen.options.patience, now) {
                Some(vigil::Order::StayAwake) => self.device.stay_awake(),
                Some(vigil::Order::Sleep) => self.device.sleep(),
                None => {}
            }
        }
    }

    /// The device goes on after all.
    fn leave_empty(&mut self) {
        self.wake();
        self.draw_in(Duration::ZERO);
    }

    fn wake(&mut self) {
        (self.rest, self.is_lost) = (Rest::Awake, true);
        self.session.pick_up();
    }

    fn look_at_status(&mut self) {
        let network = self.now.status.network;
        let bluetooth = self.now.status.bluetooth.as_ref();
        let was_connected = bluetooth.is_some_and(|it| it.connected().is_some());
        let seen = mem::take(&mut self.now.status.wifi.found);
        self.now.status = self.device.status();
        self.follow_sound(was_connected);
        if self.rest == Rest::Empty && self.now.status.is_charging {
            self.leave_empty();
        }
        if self.shows_networks() {
            self.now.status.wifi.keep_order(seen);
        }
        self.nearby = self.nearby.take().and_then(|asked| {
            let found = self.now.status.bluetooth.iter().flat_map(|it| &it.found);
            // Its card has other answers once the link is another: none takes the place of
            // one that the finger goes to.
            let mut found = found.filter(|it| it.link == asked.link);
            found.find(|it| it.address == asked.address).cloned()
        });
        let is_connected = |network| network == Network::Connected;
        if let Some(tailscale) = &self.tailscale
            && !is_connected(self.now.status.network)
        {
            tailscale.rest();
        }
        self.audio.is_away = !is_connected(self.now.status.network);
        if is_connected(self.now.status.network) && !is_connected(network) {
            self.audio.reconnect();
            self.pictures.retry();
            self.library.reconnect();
            self.time_due = clock::Due::now();
            self.act(State::reconnect);
        }
        if is_connected(self.now.status.network) != is_connected(network) {
            self.is_only_here = None;
            self.tell_what_is_here();
        }
        let is_asked = matches!(self.asked, Some(Ask::Wifi | Ask::Joining | Ask::NoWifi));
        if is_connected(self.now.status.network) && is_asked {
            self.asked = None;
            if let Some(errand) = self.errand.take() {
                self.answer(errand);
            }
            self.draw_in(Duration::ZERO);
        }
        self.follow_network_time();
        self.tell_time();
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

    fn stay_awake(&mut self) {
        self.vigil = Vigil::new(Instant::now());
        self.device.stay_awake();
    }

    // The finger.

    /// It may come late, while the ink moves.
    fn touch(&mut self, touch: Touch, at: Instant) {
        // What it touches is not shown yet.
        if self.rest == Rest::Empty && touch.phase == Phase::Up {
            return self.leave_empty();
        }
        if self.rest != Rest::Awake {
            return;
        }
        self.stay_awake();
        (self.is_touched, self.due) = (true, None);
        let action = self.places.at(touch.x, touch.y);
        if touch.phase == Phase::Down {
            let is_series = self.session.state.page() == Page::Series;
            self.held = action.and_then(|(place, action)| match action {
                Action::Keyboard => Some(Held::Keyboard),
                Action::Gauge(_) | Action::Seek | Action::Audio(Listen::Seek) => {
                    Some(Held::Slider(place, *action))
                }
                Action::Choose(1, book) if is_series => {
                    let due = at + HOLD;
                    Some(Held::Long(Action::Options(*book), due))
                }
                Action::Radio(radio) => Some(Held::Long(Action::Known(*radio), at + HOLD)),
                Action::Aside(_) | Action::Controls if self.can_enlarge() => {
                    let due = at + HOLD;
                    Some(Held::Long(Action::Enlarge(touch.x, touch.y), due))
                }
                _ => None,
            });
        }
        match self.held {
            Some(Held::Keyboard) => return self.press_key(touch),
            Some(Held::Slider(place, action)) => return self.slide(place, action, touch),
            Some(Held::Answered) => {
                self.held.take_if(|_| touch.phase == Phase::Up);
                return;
            }
            Some(Held::Long(..)) | None => {}
        }
        let from = self.finger.from();
        let gesture = self.finger.follow(touch);
        let long = self.long_press();
        if !self.finger.is_still() {
            self.held.take_if(|held| matches!(held, Held::Long(..)));
        }
        if let Some((x, y)) = from.filter(|_| touch.phase == Phase::Up && self.is_enlarged()) {
            let is_panel = |way, y| way == Way::Down && y < self.top();
            match gesture {
                Some(Gesture::Tap(..)) => {}
                Some(Gesture::Swipe(way, (_, y))) if is_panel(way, y) => {}
                _ => {
                    let (x, y) = (f64::from(x - touch.x), f64::from(y - touch.y));
                    return self.act(|state| state.with_pictures(|reading| reading.drag(x, y)));
                }
            }
        }
        match gesture {
            Some(Gesture::Tap(x, y)) => {
                let under = self.places.at(x, y).map(|(_, action)| *action);
                let long = long.filter(|(_, due)| at >= *due).map(|(action, _)| action);
                if let Some(action) = long.or(under) {
                    self.answer(action);
                }
            }
            Some(Gesture::Swipe(way, (_, y))) => self.swipe(way, y),
            None => {}
        }
    }

    /// What a finger that stays asks for, and when.
    fn long_press(&self) -> Option<(Action, Instant)> {
        match self.held {
            Some(Held::Long(action, due)) => Some((action, due)),
            _ => None,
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

    fn typing_deadline_ms(&self) -> Option<u64> {
        match &self.typing {
            Some(typing) => typing.entry.next_deadline_ms(),
            None => self.session.state.typing_deadline_ms(),
        }
    }

    fn type_in(&mut self, input: Input) {
        let now = self.session.now_ms();
        if let Some(typing) = &mut self.typing {
            match typing.entry.handle(now, input) {
                Reply::Nothing | Reply::SideChanged | Reply::Boundary(_) => {}
                Reply::Arranged(arrangement) => self.change(|state| state.arrange(arrangement)),
                Reply::Cancelled => self.typing = None,
                Reply::Done(text) => self.typed(&text),
            }
        } else {
            let is_waiting = |state: &State| state.asking().is_some_and(Asking::is_waiting);
            let was_waiting = is_waiting(&self.session.state);
            self.session.type_in(input);
            if !was_waiting && is_waiting(&self.session.state) {
                self.stage.take_if(|stage| *stage == Stage::Failed);
            }
        }
        self.draw_in(Duration::ZERO);
    }

    /// What was asked for the device is known.
    fn typed(&mut self, text: &str) {
        match self.typing.take().map(|typing| typing.question) {
            Some(Question::Network) => self.ask(Question::Password {
                network: text.to_owned(),
                is_hidden: true,
            }),
            Some(Question::Password { network, .. }) => {
                self.join(&network, Some(text).filter(|it| !it.is_empty()));
            }
            Some(Question::Name(_)) => self.name(text),
            Some(Question::Search(_)) => self.audio.search(text),
            None => {}
        }
    }

    fn ask(&mut self, question: Question) {
        let arrangement = self.session.state.preferences().arrangement;
        self.typing = Some(Typing::new(question, arrangement));
        self.draw_in(Duration::ZERO);
    }

    /// Names the device on Tailscale.
    fn name(&mut self, typed: &str) {
        let name = tailscale::name_of(typed);
        let kept = self.chosen.change(|it| it.name = name);
        if let Err(error) = kept {
            error!(%error, "what the reader chose is not kept");
        }
        if let Some(tailscale) = &self.tailscale {
            tailscale.rename(self.chosen.options.name());
        }
    }

    fn join(&mut self, network: &str, password: Option<&str>) {
        self.device.join_network(network, password);
        self.look_at_status();
    }

    fn answer_for_networks(&mut self, action: Networks) {
        let network = self.network.take();
        match action {
            Networks::Search => self.device.search_networks(),
            Networks::Other => self.ask(Question::Network),
            Networks::Choose(at) => {
                let found = self.now.status.wifi.found.get(at).cloned();
                match found {
                    Some(found) if found.is_known => self.network = Some(found),
                    Some(found) if found.is_secured => self.ask(Question::Password {
                        network: found.name,
                        is_hidden: false,
                    }),
                    Some(found) => self.join(&found.name, None),
                    None => {}
                }
            }
            Networks::Reach(at) => {
                if let Some(found) = self.now.status.wifi.found.get(at) {
                    let name = found.name.clone();
                    self.join(&name, None);
                }
            }
            Networks::Join => {
                if let Some(network) = network {
                    self.join(&network.name, None);
                }
            }
            Networks::Forget => {
                if let Some(network) = network {
                    self.device.forget_network(&network.name);
                    let mut found = self.now.status.wifi.found.iter_mut();
                    if let Some(found) = found.find(|it| it.name == network.name) {
                        found.is_known = false;
                    }
                }
            }
        }
        self.look_at_status();
        self.draw_in(Duration::ZERO);
    }

    fn answer_for_devices(&mut self, action: Devices) {
        let Some(bluetooth) = &self.now.status.bluetooth else {
            return;
        };
        let nearby = self.nearby.take();
        match (action, nearby) {
            (Devices::Turn, _) => self.device.set_bluetooth(!bluetooth.is_on),
            (Devices::Search, _) => self.device.search_nearby(),
            (Devices::Choose(at), _) => {
                let found = bluetooth.found.get(at).cloned();
                match found {
                    Some(found) if found.has_card() => {
                        self.nearby = Some(found);
                    }
                    Some(found) if found.link != Link::UnderWay => {
                        self.device.connect(&found.address);
                    }
                    _ => {}
                }
            }
            (Devices::Reach(at), _) => match bluetooth.found.get(at) {
                Some(found) if found.link == Link::Connected => {
                    self.device.disconnect(&found.address);
                }
                Some(found) if found.link != Link::UnderWay => {
                    self.device.connect(&found.address);
                }
                _ => {}
            },
            (Devices::Connect, Some(nearby)) => self.device.connect(&nearby.address),
            (Devices::Disconnect, Some(nearby)) => self.device.disconnect(&nearby.address),
            (Devices::Forget, Some(nearby)) => self.device.forget_nearby(&nearby.address),
            (Devices::PlaySound, Some(nearby)) => {
                self.device.play_sound();
                // The reader may want to hear it again.
                self.nearby = Some(nearby);
            }
            (_, None) => {}
        }
        self.look_at_status();
        self.draw_in(Duration::ZERO);
    }

    fn slide(&mut self, place: Rect, action: Action, touch: Touch) {
        // A gauge follows the finger, and nothing is drawn on the way.
        let has_left = touch.phase == Phase::Up;
        match action {
            Action::Gauge(gauge) => {
                if let Some(measure) = self.now.measure(gauge) {
                    let share = share_of(place, touch.x);
                    self.set(gauge, (share * f64::from(measure.most)).ceil() as u8);
                }
                if has_left {
                    self.draw_in(Duration::ZERO);
                }
            }
            _ if has_left => {
                let share = share_at(place, self.device.size().0.into(), touch.x);
                if action != Action::Audio(Listen::Seek) {
                    return self.act(|state| seek(state, share));
                }
                if let Some(listening) = &mut self.audio.listening {
                    listening.go_in_chapter(share);
                }
                self.draw_in(Duration::ZERO);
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

    /// Sets a gauge that the device has.
    fn set(&mut self, gauge: Gauge, step: u8) {
        let mut light = self.now.light;
        match gauge {
            Gauge::Brightness => light.brightness = Some(step),
            Gauge::Warmth => light.warmth = Some(step),
            Gauge::Volume => {
                let bluetooth = self.now.status.bluetooth.as_mut();
                let volume = bluetooth.and_then(|it| it.volume.as_mut());
                // It has no silence.
                let step = step.max(1);
                if let Some(volume) = volume.filter(|it| **it != step) {
                    *volume = step;
                    self.device.set_volume(step);
                }
            }
        }
        self.set_light(light);
    }

    /// Goes to the next step, up or down.
    fn step(&mut self, gauge: Gauge, is_up: bool) {
        if let Some(measure) = self.now.measure(gauge) {
            let step = if is_up {
                (measure.step + 1).min(measure.most)
            } else {
                measure.step.saturating_sub(1)
            };
            self.set(gauge, step);
            self.draw_in(Duration::ZERO);
        }
    }

    fn has_card(&self) -> bool {
        let cards = [self.browse.card, self.audio.browse().card];
        cards.iter().any(Option::is_some) || self.queue.card.is_some()
    }

    fn is_covered(&self) -> bool {
        self.is_busy() || self.asks_zone()
    }

    /// Whether the reader does something else than looking at the page.
    fn is_busy(&self) -> bool {
        let state = &self.session.state;
        let is_over = self.now.is_open || self.has_card() || self.resume.is_some();
        let is_asked = self.asked.is_some() || self.typing.is_some() || self.radio.is_some();
        let is_asked = is_asked || self.network.is_some() || self.nearby.is_some();
        let is_asked = is_asked || self.audio.is_timer_open;
        is_over || is_asked || state.dialog().is_some() || self.is_entering()
    }

    /// Whether it is time to ask where the reader is: not over a book, nor while they do
    /// something else.
    fn asks_zone(&self) -> bool {
        let is_page = !matches!(self.session.state.page(), Page::Reading | Page::Asking);
        let is_page = is_page && !self.audio.is_seen();
        self.is_zone_due && is_page && !self.is_at_leaf() && !self.is_busy()
    }

    /// They are not asked again.
    fn answer_zone(&mut self, zone: Option<&str>) {
        self.is_zone_due = false;
        let kept = self.chosen.change(|it| {
            it.is_zone_asked = true;
            it.zone = zone.map(str::to_owned).or(it.zone.take());
        });
        self.has_chosen(kept);
    }

    /// Whether a book is awaited, and not only one of its pages.
    fn is_entering(&self) -> bool {
        let state = &self.session.state;
        let is_opening = state.is_opening() && !state.is_book_held();
        is_opening || read(state).is_some_and(|book| self.entered.as_ref() != Some(book))
    }

    /// A finger that goes to the left, or up, brings what follows. From the top of the
    /// screen, it brings the panel; over a book, which only goes down in a strip, from
    /// anywhere.
    fn swipe(&mut self, way: Way, from: i32) {
        if self.radio.is_some() {
            return;
        }
        if (self.now.is_open || self.has_controls()) && way == Way::Up {
            return self.toggle_panel();
        }
        if self.resume.is_some() {
            return self.show_page();
        }
        if self.is_covered() {
            return;
        }
        if way == Way::Down && from < self.top() && !self.has_controls() {
            return self.toggle_panel();
        }
        let reading = self.session.state.reading();
        let is_strip = reading.is_some_and(|it| it.display() == Display::Strip);
        match (self.listed(), way) {
            (Listed::Reading, Way::Down) if self.is_bare() && !is_strip => self.toggle_panel(),
            (Listed::Reading, Way::Left) => self.aside(Side::Right),
            (Listed::Reading, Way::Right) => self.aside(Side::Left),
            (Listed::Reading, Way::Up | Way::Down) if self.is_bare() && is_strip => {
                self.act(|state| state.with_pictures(|reading| reading.go(way == Way::Up)));
            }
            (Listed::Reading, _) => {}
            _ => self.go_through_list(matches!(way, Way::Left | Way::Up)),
        }
    }

    /// What a button beside the screen does: in a book as in a list, it goes on or back.
    fn turn(&mut self, is_forward: bool) {
        if self.rest != Rest::Awake {
            return;
        }
        self.stay_awake();
        (self.is_touched, self.due) = (true, None);
        if self.resume.is_some() {
            return self.show_page();
        }
        if self.is_covered() {
            return;
        }
        if self.listed() != Listed::Reading {
            return self.go_through_list(is_forward);
        }
        let reading = self.session.state.reading();
        let is_right_to_left = reading.is_some_and(Reading::is_right_to_left);
        self.aside(if is_forward == is_right_to_left {
            Side::Left
        } else {
            Side::Right
        });
    }

    /// Where a finger that goes down brings the panel from.
    fn top(&self) -> i32 {
        screen::top(self.device.size().1.into())
    }

    /// Whether a page of a comic is seen, and could be larger.
    fn can_enlarge(&self) -> bool {
        let reading = self.session.state.reading();
        self.is_bare()
            && reading.is_some_and(|it| screen::can_enlarge(it) && !screen::is_enlarged(it))
    }

    /// Whether the finger goes over an enlarged page.
    fn is_enlarged(&self) -> bool {
        let reading = self.session.state.reading();
        self.is_bare() && reading.is_some_and(screen::is_enlarged)
    }

    /// The controls that are at the top of the screen: over the page of a book, those of
    /// the book come with them.
    fn toggle_panel(&mut self) {
        if self.is_bare() || self.has_controls() {
            return self.toggle_controls();
        }
        self.now.is_open = !self.now.is_open;
        self.device.look();
        self.tell_time();
        self.draw_in(Duration::ZERO);
    }

    fn toggle_controls(&mut self) {
        self.are_displays_open = false;
        self.device.look();
        self.tell_time();
        self.act(|state| state.with_pages(|pages| pages.toggle_controls()));
    }

    /// Whether the controls of a book are over its page.
    fn has_controls(&self) -> bool {
        let state = &self.session.state;
        if self.audio.is_seen() {
            return false;
        }
        match (state.novel(), state.reading()) {
            (Some(novel), _) => matches!(novel.over(), Some(Over::Controls(_))),
            (_, Some(reading)) => reading.control().is_some(),
            _ => false,
        }
    }

    /// Whatever the reader was at is closed first: these are under no page.
    fn go_to(&mut self, tab: Tab) {
        self.now.is_open = false;
        self.audio.close();
        self.change(State::dismiss);
        while self.session.state.above() > 0 {
            if self.session.state.page() == Page::Asking {
                self.session.type_in(Input::Cancel);
            } else {
                self.change(close);
            }
        }
        (self.browse.author, self.browse.card) = (None, None);
        (self.queue.is_open, self.queue.card, self.choosing) = (false, None, None);
        (self.leaf, self.typing) = (None, None);
        (self.network, self.nearby) = (None, None);
        self.leave_question();
        let top = match tab {
            Tab::Home | Tab::Audio => Top::Home,
            Tab::Library => LIBRARY,
            Tab::Settings => Top::Settings,
        };
        self.act(|state| {
            if let Some(top) = state.place_of(&top) {
                state.choose_top(top);
            }
        });
        self.audio.is_open = tab == Tab::Audio;
        if self.audio.is_open && !self.audio.is_away {
            self.audio.servers.ask();
        }
        // A page that was open already goes back to its start.
        let listed = self.listed();
        *self.lists.open(listed) = List::default();
    }

    /// Has the library and what is listened to show what they are to.
    fn tell_what_is_here(&mut self) {
        let is_only_here = self.is_only_here();
        self.browse.is_only_here = is_only_here && library::has_servers(&self.session.state);
        self.audio.browse_mut().is_only_here = is_only_here && self.audio.servers.are_any();
    }

    /// Whether the library only shows what is on the device: what the reader chose, but
    /// where there is no network to have the others.
    fn is_only_here(&self) -> bool {
        let is_away = self.now.status.network != Network::Connected;
        let is_chosen = self.chosen.options.is_only_here;
        let is_only_here = self.is_only_here.unwrap_or(is_chosen || is_away);
        is_only_here && !self.session.state.servers().is_empty()
    }

    fn turn_only_here(&mut self) {
        let is_only_here = !self.is_only_here();
        if self.now.status.network == Network::Connected {
            let kept = self.chosen.change(|it| it.is_only_here = is_only_here);
            self.has_chosen(kept);
        } else {
            self.is_only_here = Some(is_only_here);
        }
        self.draw_in(Duration::ZERO);
    }

    /// What the reader chose of the books that are seen.
    const fn browsed(&mut self) -> &mut Browse {
        if self.audio.is_open {
            self.audio.browse_mut()
        } else {
            &mut self.browse
        }
    }

    /// Looks at the books in another way.
    fn browse(&mut self, change: impl FnOnce(&mut Browse)) {
        let browse = self.browsed();
        browse.card = None;
        change(browse);
        self.draw_in(Duration::ZERO);
    }

    /// The books may tell another name than their directory, or be gone.
    fn leave_what_is_gone(&mut self) {
        let state = &self.session.state;
        let is_seen = self.queue.is_open || state.page() == Page::Downloads;
        let is_there = |card: &Item| {
            is_seen
                && match card {
                    Item::Book(card) => state.queue().iter().any(|it| it.book.key == *card),
                    Item::Album(card) => self.audio.servers.awaits(card),
                }
        };
        if self.queue.card.as_ref().is_some_and(|card| !is_there(card)) {
            self.queue.card = None;
        }
        let grid = self.session.state.grid();
        let is_library = |it: &&Grid| it.subject == Subject::Everything && !it.waiting;
        let Some(grid) = grid.filter(is_library) else {
            return;
        };
        let held = self.browse.held(&self.session.state, &grid.series);
        if self.browse.of_author(&held).is_none() {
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

    /// Whether the reader looks at how far the newer version is.
    fn is_at_update(&self) -> bool {
        let is_page = self.leaf == Some(Leaf::Update) && self.is_at_leaf();
        let is_seen = is_page && !self.audio.is_seen();
        is_seen && self.rest == Rest::Awake && !self.is_busy()
    }

    fn go_through_list(&mut self, forward: bool) {
        let listed = self.listed();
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
        is_page && !self.audio.is_seen() && !self.is_covered()
    }

    /// Goes to what this side of the page stands for.
    fn aside(&mut self, side: Side) {
        if self.is_bare() {
            self.act(|state| state.with_pages(|pages| pages.go_aside(side == Side::Right)));
        }
    }

    /// Whether the reader sees those that the device hears.
    fn shows_networks(&self) -> bool {
        self.leaf == Some(Leaf::Wifi) || self.radio == Some(Radio::Wifi)
    }

    fn is_wifi_off(&self) -> bool {
        !self.now.status.network.is_on()
    }

    /// What the reader wants and that needs the network has them asked for the Wi-Fi
    /// first when it is off.
    fn answer(&mut self, action: Action) {
        // It was seen.
        self.notice = None;
        self.has_chosen_offline = self.is_wifi_off() && matches!(action, Action::Choose(..));
        if !self.is_wifi_off() {
            return self.obey(action);
        }
        let looks_for_version = matches!(action, Action::Update | Action::Leaf(Leaf::Update));
        let is_looked_for = |updates: &Updates| match updates.standing() {
            Standing::Ready(_) => false,
            Standing::Failed(_) => action == Action::Update,
            _ => true,
        };
        if looks_for_version && self.updates.as_ref().is_some_and(is_looked_for) {
            if let Action::Leaf(leaf) = action {
                self.leaf = Some(leaf);
            }
            return self.ask_for_wifi(Some(action));
        }
        let awaited = self.session.state.awaited_copies();
        let was_linking = self.is_asked_a_server();
        self.obey(action);
        let is_needed = match action {
            Action::Queue(Queued::PauseAll(false) | Queued::Pause(_, false)) => true,
            Action::Switch(Switch::NetworkTime) => self.chosen.options.is_on_network_time,
            Action::OnlyHere => !self.is_only_here(),
            _ => {
                self.session.state.awaited_copies() > awaited
                    || (self.is_asked_a_server() && !was_linking)
            }
        };
        if is_needed {
            self.ask_for_wifi(None);
        }
        self.look_at_opening();
    }

    fn ask_for_wifi(&mut self, errand: Option<Action>) {
        (self.asked, self.errand) = (Some(Ask::Wifi), errand);
        self.has_chosen_offline = false;
        self.draw_in(Duration::ZERO);
    }

    /// A book or a series of a server does not come while the Wi-Fi is off. What is
    /// missing is asked for again by itself once there is a network.
    fn look_at_opening(&mut self) {
        if !self.is_wifi_off() || self.rest != Rest::Awake {
            return;
        }
        let state = &self.session.state;
        if state.is_opening_from_afar() && !state.is_book_held() {
            // The device may wait for long before it tells that nothing answers.
            self.change(State::hold_book);
            return self.ask_for_wifi(None);
        }
        let is_unreachable = |page: &SeriesPage| page.trouble == Some(Notice::Unreachable);
        if self.has_chosen_offline
            && state.page() == Page::Series
            && state.series().is_some_and(is_unreachable)
        {
            self.ask_for_wifi(None);
        }
    }

    /// What the reader was asked is not to be done, nor what they wanted with it.
    fn leave_question(&mut self) {
        (self.asked, self.errand, self.radio) = (None, None, None);
        self.audio.is_awaited = false;
        self.has_chosen_offline = false;
        if self.session.state.is_book_held() {
            self.change(State::choose_back);
        }
    }

    /// The reader agrees with what they were asked.
    fn agree(&mut self) {
        match self.asked.take() {
            Some(Ask::Restart) => self.end = End::Restarted,
            Some(Ask::TurnOff) => self.end = End::TurnedOff,
            Some(Ask::Start) => self.device.set_opens_at_start(true),
            Some(Ask::Removal) => self.end = End::Removed,
            Some(Ask::Copies) => self.audio.remove_copy(),
            Some(Ask::Wifi) => {
                (self.asked, self.turned_on) = (Some(Ask::Joining), Instant::now());
                if self.is_only_here == Some(false) {
                    // It counts from now on, as if there had been a network.
                    let kept = self.chosen.change(|it| it.is_only_here = false);
                    self.has_chosen(kept);
                }
                self.device.set_wifi(true);
                self.look_at_status();
            }
            Some(Ask::NoWifi) => {
                self.go_to(Tab::Settings);
                self.obey(Action::Leaf(Leaf::Wifi));
            }
            Some(Ask::Power | Ask::Joining | Ask::NoStart(_)) | None => {}
        }
        self.draw_in(Duration::ZERO);
    }

    fn end_of_joining(&self) -> Option<Instant> {
        let is_joining = self.asked == Some(Ask::Joining);
        is_joining.then(|| self.turned_on + JOINING_TIME)
    }

    fn obey(&mut self, action: Action) {
        match action {
            Action::Nothing
            | Action::Keyboard
            | Action::Gauge(_)
            | Action::Seek
            | Action::Audio(Listen::Seek) => {}
            Action::Audio(action) => self.listen(action),
            Action::Page => self.show_page(),
            // The cover is awaited, and the page answers already.
            Action::Aside(_) | Action::Controls if self.resume.is_some() => self.show_page(),
            Action::More(gauge) => self.step(gauge, true),
            Action::Less(gauge) => self.step(gauge, false),
            Action::Panel => self.toggle_panel(),
            Action::Controls => self.toggle_controls(),
            Action::Tab(tab) => self.go_to(tab),
            Action::Sleep => {
                // Asked for twice, it would wake the device.
                self.places = Places::default();
                self.device.sleep();
            }
            Action::Wifi => {
                let is_off = self.is_wifi_off();
                self.device.set_wifi(is_off);
                if is_off && self.shows_networks() {
                    self.device.search_networks();
                }
                self.look_at_status();
                self.draw_in(Duration::ZERO);
            }
            Action::Radio(Radio::Wifi) => self.obey(Action::Wifi),
            Action::Radio(Radio::Bluetooth) => self.obey(Action::Devices(Devices::Turn)),
            Action::Known(radio) => {
                self.radio = Some(radio);
                if radio == Radio::Wifi && !self.is_wifi_off() {
                    self.device.search_networks();
                }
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
            Action::Downloads => {
                let albums = self.audio.servers.albums();
                self.queue.sort = Sort::first(&self.session.state, &albums);
                self.queue.is_open = true;
                self.draw_in(Duration::ZERO);
            }
            Action::Queue(action) => self.answer_for_queue(action),
            Action::Pick(action) => self.pick(action),
            Action::Options(book) => self.act(|state| state.choose_long(book)),
            Action::Mark(book, is_read) => self.act(|state| state.mark(book, is_read)),
            Action::Kind(kind) => self.browse(|browse| browse.kind = kind),
            Action::Shown(shown) => self.browse(|browse| browse.shown = shown),
            Action::Order(order) => self.browse(|browse| browse.order = order),
            Action::Look(look) => {
                let kept = self.chosen.change(|it| it.look = look);
                self.has_chosen(kept);
            }
            Action::OnlyHere => self.turn_only_here(),
            Action::Author(at) => {
                let state = &self.session.state;
                let all = state.grid().map(|it| self.browse.held(state, &it.series));
                let authors = all.map(|all| self.browse.authors(&all));
                let author = authors.and_then(|all| all.into_iter().nth(at));
                self.browse(|browse| browse.author = author.map(|it| it.name));
            }
            Action::Card(card) => {
                let browse = self.browsed();
                browse.card = browse.card.xor(Some(card));
                self.draw_in(Duration::ZERO);
            }
            Action::Letter(letter) => {
                self.letter = Some(letter);
                self.browse(|_| {});
            }
            Action::Back if self.queue.is_open && self.audio.over.is_none() => {
                (self.queue.is_open, self.queue.card) = (false, None);
                self.draw_in(Duration::ZERO);
            }
            Action::Back if self.audio.is_seen() => {
                self.audio.go_back();
                self.draw_in(Duration::ZERO);
            }
            Action::Back if self.choosing.is_some() => {
                self.choosing = None;
                self.draw_in(Duration::ZERO);
            }
            Action::Back if self.is_at_author() => self.browse(|browse| browse.author = None),
            Action::Back if self.is_at_leaf() => {
                self.leaf = self.leaf.and_then(Leaf::above);
                self.draw_in(Duration::ZERO);
            }
            Action::Back => self.act(State::choose_back),
            Action::Leaf(leaf) if self.radio.is_some() => {
                self.go_to(Tab::Settings);
                self.obey(Action::Leaf(leaf));
            }
            Action::Leaf(leaf) => {
                self.leaf = Some(leaf);
                if leaf == Leaf::Wifi && !self.is_wifi_off() {
                    self.device.search_networks();
                    self.look_at_status();
                }
                if leaf == Leaf::Update
                    && !self.is_wifi_off()
                    && let Some(updates) = &mut self.updates
                {
                    updates.show(self.words.code());
                }
                self.draw_in(Duration::ZERO);
            }
            Action::Update => {
                if let Some(updates) = &mut self.updates {
                    match updates.standing() {
                        Standing::Ready(_) => self.end = End::Updated,
                        _ => updates.go_on(self.words.code()),
                    }
                    self.draw_in(Duration::ZERO);
                }
            }
            Action::NoUpdate => {
                if let Some(updates) = &mut self.updates {
                    updates.give_up();
                    self.draw_in(Duration::ZERO);
                }
            }
            Action::GoBack => {
                if let Some(updates) = &mut self.updates {
                    match updates.go_back() {
                        Ok(()) => self.end = End::Updated,
                        Err(error) => warn!(%error, "the version before does not come back"),
                    }
                }
            }
            Action::Switch(switch) => self.switch(switch),
            Action::Name => {
                let name = self.chosen.options.name().to_owned();
                self.ask(Question::Name(name));
            }
            Action::Networks(action) => self.answer_for_networks(action),
            Action::Devices(action) => self.answer_for_devices(action),
            Action::Clock(part, is_up) => {
                self.tell_time();
                if let Some(time) = clock::turn(&self.time, part, is_up) {
                    self.set_time(time);
                }
            }
            Action::Language(language) => {
                self.words = language.words();
                self.leaf = Some(Leaf::Locale);
                self.tell_time();
                let kept = self.chosen.change(|it| it.language = Some(language));
                self.has_chosen(kept);
            }
            Action::Zone(zone) => {
                self.session.zone = clock::zone(Some(zone));
                if self.is_at_leaf() {
                    self.leaf = Some(Leaf::Locale);
                }
                self.tell_time();
                self.answer_zone(Some(zone));
            }
            Action::Zones => {
                self.answer_zone(None);
                self.go_to(Tab::Settings);
                self.leaf = Some(Leaf::Regions);
                self.draw_in(Duration::ZERO);
            }
            Action::Patience(is_longer) => {
                let beside = self.chosen.options.patience_beside()[usize::from(is_longer)];
                let Some(patience) = beside else {
                    return;
                };
                let kept = self.chosen.change(|it| it.patience = patience);
                self.has_chosen(kept);
            }
            Action::Chapter(entry) => self.act(|state| {
                open_over(state, Control::Contents);
                state.with_novel(|novel| novel.choose(0, entry));
            }),
            Action::Quit => self.act(State::choose_quit),
            Action::Ask(ask) => {
                self.asked = Some(ask);
                self.draw_in(Duration::ZERO);
            }
            Action::Agree => self.agree(),
            Action::Aside(side) => self.aside(side),
            Action::Contents => self.act(|state| open_over(state, Control::Contents)),
            Action::Text => self.act(|state| open_over(state, Control::Text)),
            Action::Set(change) => self.act(|state| {
                state.with_novel(|novel| {
                    let mut text = *novel.text();
                    change.change(&mut text);
                    novel.set_text(text);
                });
            }),
            // Beside it: they did not answer.
            Action::Dismiss if self.asks_zone() => {
                self.is_zone_due = false;
                self.draw_in(Duration::ZERO);
            }
            Action::NoZone => self.answer_zone(None),
            Action::Dismiss if self.asked.is_some() || self.radio.is_some() => {
                self.leave_question();
                self.draw_in(Duration::ZERO);
            }
            Action::Dismiss if self.network.is_some() || self.nearby.is_some() => {
                (self.network, self.nearby) = (None, None);
                self.draw_in(Duration::ZERO);
            }
            Action::Dismiss if self.audio.is_timer_open => {
                self.audio.is_timer_open = false;
                self.draw_in(Duration::ZERO);
            }
            Action::Dismiss if self.queue.card.is_some() => {
                self.queue.card = None;
                self.draw_in(Duration::ZERO);
            }
            Action::Dismiss => self.act(State::dismiss),
            Action::Enlarge(x, y) => {
                if self.can_enlarge() {
                    let around = (f64::from(x), f64::from(y));
                    self.act(|state| state.with_pictures(|it| it.zoom_at(ZOOM, around)));
                }
            }
            Action::Zoom => self.act(|state| {
                state.with_pages(|pages| pages.toggle_controls());
                state.with_pictures(|reading| {
                    let is_enlarged = screen::is_enlarged(reading);
                    reading.set_zoom(if is_enlarged { 1.0 } else { ZOOM });
                });
            }),
            Action::Displays => {
                self.are_displays_open = !self.are_displays_open;
                self.draw_in(Duration::ZERO);
            }
            Action::Display(display) => {
                self.act(|state| state.with_pictures(|reading| reading.show_as(display)));
            }
            Action::FromRight(is_right) => {
                self.act(|state| state.with_pictures(|reading| reading.read_from_right(is_right)));
            }
            Action::Shift => {
                self.act(|state| state.with_pictures(|reading| reading.act(ComicControl::Shift)));
            }
            Action::WholePage => {
                self.act(|state| state.with_pictures(|reading| reading.set_zoom(1.0)));
            }
            Action::UndoJump => self.act(|state| state.with_pages(|pages| pages.undo_jump())),
            Action::LastPage => self.act(|state| state.with_pages(|pages| pages.come_back())),
            Action::CancelTyping => self.type_in(Input::Cancel),
            Action::ListNext => self.go_through_list(true),
            Action::ListPrevious => self.go_through_list(false),
        }
    }

    fn listen(&mut self, action: Listen) {
        match action {
            Listen::Kind(kind) => self.audio.kind = kind,
            Listen::Page(at) => self.audio.open_page(at),
            Listen::Mark(is_heard) => self.audio.mark(is_heard),
            Listen::From(chapter) => {
                if let Some((at, record)) = self.audio.page() {
                    self.follow_page();
                    let chosen = match record.kind {
                        audio::Kind::Audiobook => self.audio.choose(at, Some(chapter)),
                        audio::Kind::Music => self.audio.choose_song(Some(chapter)),
                    };
                    self.play_chosen(chosen, action);
                }
            }
            Listen::Book(at) => {
                self.follow_page();
                let chosen = self.audio.choose(at, None);
                self.play_chosen(chosen, action);
            }
            Listen::Album => {
                self.follow_page();
                let chosen = self.audio.choose_song(None);
                self.play_chosen(chosen, action);
            }
            Listen::Shuffle => {
                self.follow_page();
                let chosen = self.audio.shuffle();
                self.play_chosen(chosen, action);
            }
            Listen::Copy => {
                self.audio.copy();
                if self.is_wifi_off() {
                    self.ask_for_wifi(None);
                }
            }
            Listen::NoCopy => {
                let page = self.audio.page();
                let copied = page.and_then(|(_, it)| self.audio.copied(&it));
                // It may have become whole just before.
                if copied == Some(Going::Done) {
                    self.asked = Some(Ask::Copies);
                } else {
                    self.audio.remove_copy();
                }
            }
            Listen::Search => self.ask(Question::Search(self.audio.kind)),
            Listen::Link => {
                self.go_to(Tab::Settings);
                self.act(|state| {
                    let mut settings = state.settings().into_iter();
                    if let Some(at) = settings.position(|it| it == Setting::Servers) {
                        state.choose(at, 0);
                    }
                });
            }
            Listen::Open => {
                self.now.is_open = false;
                if self.has_controls() {
                    self.change(|state| state.with_pages(|pages| pages.toggle_controls()));
                }
                self.audio.over = Some(audio::Over::Player);
            }
            Listen::Turn if self.audio.is_playing() => self.pause(),
            Listen::Turn => self.play(),
            Listen::Chapters => self.audio.over = Some(audio::Over::Chapters),
            Listen::Timer => self.audio.is_timer_open = true,
            Listen::Previous
            | Listen::Next
            | Listen::Seek
            | Listen::Volume
            | Listen::Chapter(_)
            | Listen::Until(_) => {
                let Some(listening) = &mut self.audio.listening else {
                    return;
                };
                match action {
                    Listen::Previous => listening.go_to_previous(),
                    Listen::Next => listening.go_to_next(),
                    Listen::Volume => listening.is_volume_open = !listening.is_volume_open,
                    Listen::Chapter(at) => {
                        listening.go_to_chapter(at);
                        self.audio.over = Some(audio::Over::Player);
                    }
                    Listen::Until(until) => {
                        listening.stop_at(until);
                        self.audio.is_timer_open = false;
                    }
                    _ => {}
                }
            }
        }
        self.audio.look();
        self.draw_in(Duration::ZERO);
    }

    /// Plays what the player was opened on. What only a server has waits for the network.
    fn play_chosen(&mut self, chosen: Heard, by: Listen) {
        match chosen {
            Heard::Open => self.play(),
            Heard::Away if self.is_wifi_off() => self.ask_for_wifi(Some(Action::Audio(by))),
            Heard::Away => self.asked = Some(Ask::NoWifi),
            Heard::Gone => {}
        }
    }

    /// The page of a record is to be at what is heard of it when it is seen again.
    fn follow_page(&mut self) {
        if self.audio.page().is_some() {
            let listed = self.listed();
            *self.lists.open(listed) = List::default();
        }
    }

    /// Plays what is listened to, once something is there to hear it with: the reader is
    /// shown what can be connected.
    fn play(&mut self) {
        let bluetooth = self.now.status.bluetooth.as_ref();
        if bluetooth.is_some_and(|it| it.connected().is_some()) {
            self.audio.play();
        } else {
            self.obey(Action::Known(Radio::Bluetooth));
            self.audio.is_awaited = true;
        }
    }

    /// What a button of headphones does. Some have one that always says to play, and
    /// others follow what they are told of the sound.
    fn press(&mut self, button: Button) {
        let is_playing = self.audio.is_playing();
        let Some(listening) = &mut self.audio.listening else {
            return;
        };
        match button {
            Button::Play if self.rest == Rest::Empty => {}
            Button::Play if !is_playing => self.play(),
            Button::Play | Button::Pause => self.pause(),
            Button::Next => listening.go_on(),
            Button::Previous => listening.go_back(),
        }
        self.audio.look();
    }

    fn pause(&mut self) {
        if let Some(listening) = &mut self.audio.listening {
            listening.pause();
        }
        self.audio.keep_place();
    }

    /// Whether the time of what is listened to is on the screen, and passes.
    fn tells_what_is_heard(&self) -> bool {
        let is_shown =
            self.now.is_open || self.has_controls() || self.audio.over == Some(audio::Over::Player);
        let is_awake = self.rest == Rest::Awake;
        is_awake && is_shown && self.audio.is_playing()
    }

    /// What is played stops with what it is heard with, and starts with it when it was
    /// awaited.
    fn follow_sound(&mut self, was_connected: bool) {
        let bluetooth = self.now.status.bluetooth.as_ref();
        let is_connected = bluetooth.is_some_and(|it| it.connected().is_some());
        if was_connected && !is_connected && self.audio.is_playing() {
            self.pause();
        }
        if is_connected && mem::take(&mut self.audio.is_awaited) {
            self.radio = None;
            self.play();
        }
    }

    fn pick(&mut self, action: Pick) {
        let state = &self.session.state;
        let details = state.series().and_then(|page| page.details.as_ref());
        let Some(details) = details else {
            return;
        };
        match (action, &mut self.choosing) {
            (Pick::Open, choosing) => *choosing = Choosing::open(state),
            (Pick::Book(at), Some(choosing)) => {
                if let Some(book) = details.books.get(at) {
                    choosing.turn(book.key.clone());
                }
            }
            (Pick::Several(several), Some(choosing)) => {
                choosing.books = several.of(state, details);
            }
            (Pick::Done, Some(choosing)) => {
                let books = choosing.in_order(details);
                self.choosing = None;
                self.change(|state| state.copy_books(books));
            }
            (_, None) => {}
        }
        self.draw_in(Duration::ZERO);
    }

    fn answer_for_queue(&mut self, action: Queued) {
        let at = match action {
            Queued::Show(sort) => {
                self.queue.sort = sort;
                return self.draw_in(Duration::ZERO);
            }
            Queued::Card(at) => {
                self.queue.card = self.queue.seen(at);
                return self.draw_in(Duration::ZERO);
            }
            Queued::PauseAll(is_paused) => {
                let songs = self.audio.servers.copies().queue();
                let songs = songs.into_iter().collect();
                self.audio.servers.downloads().pause(songs, is_paused);
                return self.act(|state| {
                    let queue = state.queue().into_iter();
                    let all: Vec<Key> = queue.map(|it| it.book.key.clone()).collect();
                    state.pause(&all, is_paused);
                });
            }
            Queued::Up(at)
            | Queued::First(at)
            | Queued::Pause(at, _)
            | Queued::GiveUp(at)
            | Queued::Series(at)
            | Queued::Open(at)
            | Queued::Remove(at) => at,
        };
        self.queue.card = None;
        match self.queue.seen(at) {
            Some(Item::Book(book)) => self.answer_for_book(action, &book),
            Some(Item::Album(songs)) => self.answer_for_album(action, &songs),
            None => {}
        }
        self.draw_in(Duration::ZERO);
    }

    fn answer_for_album(&mut self, action: Queued, songs: &[String]) {
        let servers = &self.audio.servers;
        let all = || songs.iter().cloned().collect();
        match action {
            Queued::Up(_) => servers.move_up(songs),
            Queued::First(_) => servers.put_first(songs),
            Queued::Pause(_, is_paused) => servers.downloads().pause(all(), is_paused),
            Queued::GiveUp(_) | Queued::Remove(_) => servers.downloads().remove(all()),
            Queued::Series(_) | Queued::Open(_) => {
                self.go_to(Tab::Audio);
                if let Some(song) = songs.first() {
                    self.audio.open_page_of(song);
                }
            }
            Queued::Show(_) | Queued::Card(_) | Queued::PauseAll(_) => {}
        }
    }

    fn answer_for_book(&mut self, action: Queued, book: &Key) {
        let change: fn(&mut State, &Key) = match action {
            Queued::Up(_) => State::move_up,
            Queued::First(_) => State::put_first,
            Queued::Pause(_, true) => |state, book| state.pause(slice::from_ref(book), true),
            Queued::Pause(_, false) => |state, book| state.pause(slice::from_ref(book), false),
            Queued::GiveUp(_) => State::give_up,
            Queued::Series(_) => State::open_series_of_download,
            Queued::Open(_) => |state, book| choose_download(state, book, 0),
            Queued::Remove(_) => |state, book| choose_download(state, book, 1),
            Queued::Show(_) | Queued::Card(_) | Queued::PauseAll(_) => return,
        };
        let is_opening = matches!(action, Queued::Series(_) | Queued::Open(_));
        if is_opening && self.queue.is_open {
            // Their series are opened from the page of the library.
            self.go_to(Tab::Library);
            self.act(|state| {
                if let Some(top) = state.place_of(&Top::Downloads) {
                    state.choose_top(top);
                }
            });
        }
        self.act(|state| change(state, book));
    }

    // The screen.

    fn draw(&mut self) -> io::Result<()> {
        match self.rest {
            Rest::Shown => return self.draw_asleep(),
            Rest::Empty if !mem::take(&mut self.is_lost) => return Ok(()),
            Rest::Empty => return self.show_ending(self.words.empty_battery),
            Rest::Awake | Rest::Lent => {}
        }
        if self.is_told_to_wait && self.is_comic_open() && self.awaited_page != self.comic_page() {
            self.is_told_to_wait = false;
            self.awaited = Some(Instant::now() + PATIENCE_FOR_NUMBER);
        }
        // A page stays while it is made larger or smaller.
        let is_there = self.is_comic_open() && self.seen_page == self.comic_page();
        let is_told_to_wait = self.is_told_to_wait && !is_there;
        // As it is seen, until it is drawn again.
        self.audio.settle();
        self.tell_what_is_here();
        let look = self.chosen.options.look;
        (self.browse.look, self.audio.browse_mut().look) = (look, look);
        let listed = self.listed();
        let (patience, comic_page) = (self.patience(), self.comic_page());
        let is_bare = self.is_bare();
        let is_entering = self.is_entering();
        let is_zone_asked = self.asks_zone();
        let left = self.time_left();
        let is_queue_seen = self.queue.is_open || self.session.state.page() == Page::Downloads;
        let albums = if is_queue_seen {
            self.audio.servers.albums()
        } else {
            Vec::new()
        };
        let now = Instant::now();
        self.pace_of_audio.follow(&albums, now);
        let left_of_audio = self.pace_of_audio.left(&albums, now);
        let mut scene = Scene {
            state: &self.session.state,
            pictures: &mut self.pictures,
            now: &self.now,
            words: self.words,
            list: self.lists.open(listed.clone()),
            strip: &mut self.strip,
            browse: &self.browse,
            queue: &mut self.queue,
            left,
            left_of_audio,
            albums: &albums,
            audio: &self.audio,
            choosing: self.choosing.as_ref(),
            options: &self.chosen.options,
            time: &self.time,
            leaf: self.leaf,
            typing: self.typing.as_ref(),
            asked: self.asked,
            network: self.network.as_ref(),
            radio: self.radio,
            nearby: self.nearby.as_ref(),
            stage: self.stage.as_ref(),
            is_unknown: self.is_unknown,
            update: self.updates.as_ref().map(Updates::standing),
            before: self.updates.as_ref().and_then(Updates::before),
            opens_at_start: self.device.opens_at_start(),
            shelves: self.library.shelves(),
            is_zone_asked,
            letter: &mut self.letter,
            are_displays_open: self.are_displays_open,
            page: &mut self.page,
            is_told_to_wait,
            is_entering,
        };
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        let is_whole = screen::draw(&mut paint, &mut scene);
        // The page comes first: the reader waits for it.
        if is_whole
            && let Some(book) = resume::book(&self.session.state)
            && self.last.cover().is_none()
        {
            let screen = paint.canvas.bounds();
            if let Some(cover) = sleep::best_cover(book, screen, &mut self.pictures) {
                self.last.learn(cover);
            }
        }
        self.pictures.tidy();
        self.audio.tidy();
        if is_whole {
            (self.awaited, self.is_told_to_wait) = (None, false);
        } else {
            self.awaited.get_or_insert(Instant::now() + patience);
            self.awaited_page = comic_page;
        }
        // Elsewhere the level is at the top of the screen.
        if let Some(level) = self.notice.filter(|_| is_bare) {
            status::low_battery(&mut paint, level, self.words);
        }
        let (mut canvas, places) = paint.finish();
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
            self.entered = read(&self.session.state).cloned();
            self.seen_page = comic_page;
        }
        let is_number = !is_whole && is_told_to_wait && self.is_comic_open() && self.is_bare();
        self.is_number_shown = !is_whole && (is_number || self.is_number_shown);
        if is_number {
            self.seen_page = None;
            canvas.harden();
        }
        let area = if self.is_lost {
            Some(canvas.bounds())
        } else {
            canvas.changed(&self.seen)
        };
        if let Some(area) = area {
            let refresh = if is_number {
                Refresh::Fast
            } else {
                self.refresh(area, was_read)
            };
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
        if is_whole {
            self.last.keep();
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
        // The picture tells when the timer ends.
        self.audio.keep_time(Instant::now());
        let listening = self.audio.listening.as_ref();
        let playing = listening.filter(|it| it.is_playing()).map(|it| Playing {
            cover: self.audio.cover(&it.now().0, self.device.size().0.into()),
            end: Audio::end_of_timer(it, self.time.time_zone()),
        });
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        let state = &self.session.state;
        // Those of the page are kept, to show it at once when the device wakes.
        let is_whole = sleep::draw(
            &mut paint,
            state,
            &mut self.pictures,
            (playing.as_ref(), &self.last),
            self.words,
        );
        if !is_whole && !self.is_told_to_wait {
            let until = Instant::now() + self.patience();
            self.awaited.get_or_insert(until);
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

    /// At once: what comes next takes a moment.
    fn show_cable(&mut self) -> io::Result<()> {
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        cable::draw(&mut paint, &self.now, self.words, Cable::Given);
        let (canvas, _) = paint.finish();
        self.device.show(&canvas, canvas.bounds(), Refresh::Clean)
    }

    /// What the ink keeps while the device stops.
    fn show_ending(&mut self, told: &str) -> io::Result<()> {
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        screen::ending(&mut paint, told);
        let (canvas, _) = paint.finish();
        self.device.show(&canvas, canvas.bounds(), Refresh::Clean)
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

/// Does what the state does with the line of this book among the downloads: opens it,
/// or takes it away. A second touch may come before what the first one opened is seen.
fn choose_download(state: &mut State, book: &Key, row: usize) {
    if state.dialog().is_some() || state.page() != Page::Downloads {
        return;
    }
    let downloads = state.downloads();
    let mut lines = downloads.shelf().lines().iter();
    let is_of_book = |line: &Line| downloads.of(line).iter().any(|it| it.book.key == *book);
    if let Some(place) = lines.position(is_of_book) {
        state.choose(row, place);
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
