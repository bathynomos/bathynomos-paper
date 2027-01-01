//! A finger goes through the application, on a screen that is only in memory.

use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Cursor, Read as _, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::panic::Location;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use anyhow::anyhow;
use bathynomos_ink::canvas::{Canvas, Rect, Shade, WHITE};
use bathynomos_ink::touch::{Phase, Touch};
use bathynomos_kit::servers::Account as _;
use bathynomos_paper::app::{self, App, Directories, End, Happening};
use bathynomos_paper::audio::guest::{self, Audiobookshelf};
use bathynomos_paper::clock::Told;
use bathynomos_paper::device::{
    self, Address, Bluetooth, Button, Device, Event, Found, Light, Link, Nearby, Network, Refresh,
    Status, Wifi,
};
use bathynomos_paper::player::{Output, Stop};
use bathynomos_paper::update::Package;
use bathynomos_paper::words::Language;
use bathynomos_reader_core::copies::{Copies, Copy, Store};
use bathynomos_reader_core::naming::{Kind, Name};
use bathynomos_reader_core::server::{self, Account, Guest};
use bathynomos_reader_core::shelf::{Book, Details, Key, Progress, Series, ShelfId};
use image::{ImageFormat, Luma, Pixel};
use jiff::Timestamp;
use zip::write::SimpleFileOptions;

const SCREEN: (u16, u16) = (1236, 1648);
const MIDDLE: (i32, i32) = (618, 1000);
/// The first that is linked.
const SERVER: ShelfId = 1;
/// The last tab, and the black of its icon once it is open.
const SETTINGS: (i32, i32) = (1063, 1540);
const ON_SETTINGS: (i32, i32) = (1008, 1518);
const PATIENCE: Duration = Duration::from_secs(20);

type Joined = (String, Option<String>);

fn network(name: &str, is_secured: bool) -> Found {
    Found {
        name: name.to_owned(),
        strength: 3,
        is_secured,
        is_known: false,
        is_supported: true,
    }
}

struct Screen {
    show: Sender<(Canvas, Refresh)>,
    joined: Sender<Joined>,
    network: Arc<Mutex<Network>>,
    bluetooth: Arc<Mutex<Bluetooth>>,
    has_answered: Arc<AtomicBool>,
    battery: Arc<AtomicU8>,
    /// How many times the device was told to go on.
    put_off: Arc<AtomicU8>,
    opens_at_start: Arc<AtomicBool>,
    heard: Arc<AtomicU8>,
}

/// Counts what is heard: a sound may end after the next one starts.
struct Ear(Arc<AtomicU8>);

/// Takes a sound at its own pace.
struct Sound {
    heard: Arc<AtomicU8>,
    rate: u32,
}

impl Output for Ear {
    fn open(&self, rate: u32) -> io::Result<(Box<dyn Write + Send>, Stop)> {
        self.0.fetch_add(1, Ordering::Relaxed);
        let heard = Arc::clone(&self.0);
        // It is never stuck.
        Ok((Box::new(Sound { heard, rate }), Box::new(|| {})))
    }
}

impl Write for Sound {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let samples = bytes.len() as u32 / 4;
        thread::sleep(Duration::from_secs(1) * samples / self.rate);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.heard.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Screen {
    fn bluetooth(&self) -> MutexGuard<'_, Bluetooth> {
        self.bluetooth
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn link(&self, address: &Address, is_known: bool, link: Link) {
        let mut bluetooth = self.bluetooth();
        let mut found = bluetooth.found.iter_mut();
        if let Some(found) = found.find(|it| it.address == *address) {
            (found.is_known, found.link) = (is_known, link);
            bluetooth.volume = (link == Link::Connected).then_some(4);
        }
    }
}

impl Device for Screen {
    fn size(&self) -> (u16, u16) {
        SCREEN
    }

    fn show(&mut self, canvas: &Canvas, _: Rect, refresh: Refresh) -> io::Result<()> {
        // The test may have seen enough.
        self.show.send((canvas.clone(), refresh)).ok();
        Ok(())
    }

    fn status(&self) -> Status {
        Status {
            battery: Some(self.battery.load(Ordering::Relaxed)),
            is_charging: false,
            network: *self.network.lock().unwrap_or_else(PoisonError::into_inner),
            network_name: None,
            wifi: Wifi {
                found: vec![network("Harbour", true), network("Lantern", false)],
                ..Wifi::default()
            },
            bluetooth: Some(self.bluetooth().clone()),
        }
    }

    fn light(&self) -> Light {
        Light {
            brightness: Some(0),
            warmth: Some(0),
        }
    }

    fn most_light(&self) -> u8 {
        24
    }

    fn look(&mut self) {}

    fn set_light(&mut self, _: Light) {}

    fn set_airplane(&mut self, _: bool) {}

    fn set_wifi(&mut self, is_on: bool) {
        *self.network.lock().unwrap_or_else(PoisonError::into_inner) =
            if is_on { Network::Away } else { Network::Off };
    }

    fn search_networks(&mut self) {}

    fn join_network(&mut self, name: &str, password: Option<&str>) {
        let joined = (name.to_owned(), password.map(str::to_owned));
        self.joined.send(joined).ok();
    }

    fn forget_network(&mut self, _: &str) {}

    fn set_bluetooth(&mut self, is_on: bool) {
        self.bluetooth().is_on = is_on;
    }

    fn search_nearby(&mut self) {
        self.bluetooth().found.push(Nearby {
            address: Address("A".to_owned()),
            name: "Headphones".to_owned(),
            kind: device::Kind::Headphones,
            is_known: false,
            link: Link::Apart,
        });
    }

    fn connect(&mut self, address: &Address) {
        self.link(address, true, Link::Connected);
    }

    fn disconnect(&mut self, address: &Address) {
        self.link(address, true, Link::Refused);
    }

    fn forget_nearby(&mut self, address: &Address) {
        self.link(address, false, Link::Apart);
    }

    fn most_volume(&self) -> u8 {
        8
    }

    fn set_volume(&mut self, step: u8) {
        self.bluetooth().volume = Some(step);
    }

    fn tell_playing(&mut self, _: bool) {}

    fn play_sound(&mut self) {}

    fn opens_at_start(&self) -> Option<bool> {
        Some(self.opens_at_start.load(Ordering::Relaxed))
    }

    fn set_opens_at_start(&mut self, is_wanted: bool) {
        self.opens_at_start.store(is_wanted, Ordering::Relaxed);
    }

    fn output(&self) -> Option<Arc<dyn Output>> {
        Some(Arc::new(Ear(Arc::clone(&self.heard))))
    }

    fn set_time(&mut self, _: Timestamp) {}

    fn sleep(&mut self) {}

    fn wake(&mut self) {}

    fn has_answered(&mut self) {
        self.has_answered.store(true, Ordering::Relaxed);
    }

    fn stay_awake(&mut self) {}

    fn put_off_stop(&mut self, _: Duration) {
        self.put_off.fetch_add(1, Ordering::Relaxed);
    }
}

struct Run {
    happen: Sender<Happening>,
    screens: Receiver<(Canvas, Refresh)>,
    joined: Receiver<Joined>,
    network: Arc<Mutex<Network>>,
    bluetooth: Arc<Mutex<Bluetooth>>,
    has_answered: Arc<AtomicBool>,
    app: JoinHandle<anyhow::Result<End>>,
    battery: Arc<AtomicU8>,
    put_off: Arc<AtomicU8>,
    opens_at_start: Arc<AtomicBool>,
    heard: Arc<AtomicU8>,
}

impl Run {
    fn start(kept: &Path, books: &Path) -> Self {
        Self::of_package(kept, books, None)
    }

    fn of_package(kept: &Path, books: &Path, package: Option<Package>) -> Self {
        let (happen, happenings) = mpsc::channel();
        let (show, screens) = mpsc::channel();
        let (join, joined) = mpsc::channel();
        let kept = kept.to_owned();
        let directories = Directories {
            audiobooks: books.with_file_name("audiobooks"),
            music: books.with_file_name("music"),
            books: vec![books.to_owned()],
        };
        let tell = happen.clone();
        let has_answered = Arc::new(AtomicBool::new(false));
        let network = Arc::new(Mutex::new(Network::Away));
        let bluetooth = Arc::<Mutex<Bluetooth>>::default();
        let battery = Arc::new(AtomicU8::new(80));
        let put_off = Arc::<AtomicU8>::default();
        let heard = Arc::<AtomicU8>::default();
        let opens_at_start = Arc::<AtomicBool>::default();
        let screen = Screen {
            show,
            joined: join,
            network: Arc::clone(&network),
            bluetooth: Arc::clone(&bluetooth),
            has_answered: Arc::clone(&has_answered),
            battery: Arc::clone(&battery),
            put_off: Arc::clone(&put_off),
            heard: Arc::clone(&heard),
            opens_at_start: Arc::clone(&opens_at_start),
        };
        let app = thread::spawn(move || {
            let opened = app::open(&kept, None, package, "en", &tell)?;
            let words = Language::English.words();
            let app = App::start(screen, words, opened, directories, &tell)?;
            Ok(app.run(&happenings)?.0)
        });
        Self {
            happen,
            screens,
            joined,
            network,
            bluetooth,
            has_answered,
            battery,
            put_off,
            heard,
            opens_at_start,
            app,
        }
    }

    /// The network of the device is so from now on.
    fn turn(&self, network: Network) -> anyhow::Result<()> {
        *self.network.lock().unwrap_or_else(PoisonError::into_inner) = network;
        self.happen.send(Happening::Device(Event::Status))?;
        Ok(())
    }

    fn link_headphones(&self, link: Link) -> anyhow::Result<()> {
        let bluetooth = self.bluetooth.lock();
        let mut bluetooth = bluetooth.unwrap_or_else(PoisonError::into_inner);
        bluetooth.is_on = true;
        bluetooth.found = vec![Nearby {
            address: Address("known".to_owned()),
            name: "Headphones".to_owned(),
            kind: device::Kind::Headphones,
            is_known: true,
            link,
        }];
        drop(bluetooth);
        self.happen.send(Happening::Device(Event::Status))?;
        Ok(())
    }

    fn tap(&self, at: (i32, i32)) -> anyhow::Result<()> {
        self.touch(Phase::Down, at)?;
        self.touch(Phase::Up, at)
    }

    fn touch(&self, phase: Phase, (x, y): (i32, i32)) -> anyhow::Result<()> {
        let touch = Event::Touch(Touch { phase, x, y }, Instant::now());
        self.happen.send(Happening::Device(touch))?;
        Ok(())
    }

    fn swipe(&self, (x, y): (i32, i32), to: i32) -> anyhow::Result<()> {
        for (phase, y) in [(Phase::Down, y), (Phase::Move, to), (Phase::Up, to)] {
            self.touch(phase, (x, y))?;
        }
        Ok(())
    }

    /// Until this is in this shade; tells how it came.
    #[track_caller]
    fn wait_for(&self, (x, y): (i32, i32), shade: Shade) -> anyhow::Result<Refresh> {
        let at = y as usize * usize::from(SCREEN.0) + x as usize;
        let line = Location::caller().line();
        let mut seen = None;
        loop {
            let (screen, refresh) = self.screens.recv_timeout(PATIENCE).with_context(|| {
                format!("line {line}: awaited {shade} at ({x}, {y}), last seen {seen:?}")
            })?;
            seen = Some(screen.pixels()[at]);
            if screen.pixels()[at].abs_diff(shade) < 4 {
                return Ok(refresh);
            }
        }
    }

    fn wait_until(&self, what: &str, is_so: impl Fn() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < PATIENCE, "awaited: {what}");
            thread::sleep(Duration::from_millis(10));
        }
    }

    fn quit(self) -> anyhow::Result<()> {
        self.happen.send(Happening::Device(Event::Quit))?;
        assert_eq!(self.end()?, End::Left);
        Ok(())
    }

    fn end(self) -> anyhow::Result<End> {
        let ended = self.app.join();
        ended.map_err(|_| anyhow!("the application panicked"))?
    }
}

/// The file of a page of one grey.
fn page(grey: Shade) -> anyhow::Result<Vec<u8>> {
    let page = image::GrayImage::from_pixel(300, 400, *Luma::from_slice(&[grey]));
    let mut file = Cursor::new(Vec::new());
    page.write_to(&mut file, ImageFormat::Png)?;
    Ok(file.into_inner())
}

/// A comic whose pages are each of one grey, which the screen has.
fn comic(path: &Path, greys: &[Shade]) -> anyhow::Result<()> {
    let mut archive = zip::ZipWriter::new(File::create(path)?);
    for (number, grey) in greys.iter().enumerate() {
        let options = SimpleFileOptions::default();
        archive.start_file(format!("{number}.png"), options)?;
        archive.write_all(&page(*grey)?)?;
    }
    archive.finish()?;
    Ok(())
}

#[test]
fn a_comic_is_read_and_opens_again_where_it_was_left() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(books.join("Harbour"))?;
    let greys = [51, 102, 153, 204];
    comic(&books.join("Harbour/Harbour T01.cbz"), &greys)?;

    let run = Run::start(&kept, &books);
    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    assert!(!run.has_answered.load(Ordering::Relaxed));
    run.tap(first_card)?;
    // The black button that reads, once the series is there.
    let read = (380, 570);
    run.wait_for(read, 0)?;
    run.tap(read)?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    let (left, right) = ((100, 1000), (1100, 1000));
    run.tap(right)?;
    assert_eq!(run.wait_for(MIDDLE, 102)?, Refresh::Page);
    run.tap(right)?;
    run.wait_for(MIDDLE, 153)?;
    assert!(run.has_answered.load(Ordering::Relaxed));
    run.tap(left)?;
    run.wait_for(MIDDLE, 102)?;
    for (is_forward, grey) in [(true, 153), (false, 102)] {
        run.happen
            .send(Happening::Device(Event::Turn { is_forward }))?;
        run.wait_for(MIDDLE, grey)?;
    }

    // Asleep, it shows the cover of the book, and no finger is for it. Less than a second
    // of reading is not kept.
    thread::sleep(Duration::from_secs(1));
    let is_lent = false;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    let activity = kept.join("activity");
    let month = || fs::read_dir(&activity).ok()?.next()?.ok();
    run.wait_until("what was read is written down", || month().is_some());
    run.tap(right)?;
    let is_forward = true;
    run.happen
        .send(Happening::Device(Event::Turn { is_forward }))?;
    run.happen.send(Happening::Device(Event::Awake))?;
    assert_eq!(run.wait_for(MIDDLE, 102)?, Refresh::Clean);

    // The screen may not be its own either.
    let is_lent = true;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    run.happen.send(Happening::Device(Event::Status))?;
    run.tap(right)?;
    let shown = run.screens.recv_timeout(Duration::from_millis(500));
    assert!(shown.is_err());
    run.happen.send(Happening::Device(Event::Awake))?;
    assert_eq!(run.wait_for(MIDDLE, 102)?, Refresh::Clean);
    // The time counts again once it is awake.
    thread::sleep(Duration::from_secs(1));
    run.quit()?;
    let month = fs::read_to_string(month().context("nothing was written down")?.path())?;
    let (_, seconds) = month.split_once("\"seconds\":").context("no time")?;
    let seconds: String = seconds
        .trim()
        .chars()
        .take_while(char::is_ascii_digit)
        .collect();
    assert!(seconds.parse::<u32>()? >= 2, "{month}");

    let run = Run::start(&kept, &books);
    // The cover of the book that was read last, at the top.
    let last = (220, 500);
    run.wait_for(last, 51)?;
    run.tap(last)?;
    run.wait_for(MIDDLE, 102)?;
    run.quit()?;
    Ok(())
}

#[test]
fn a_page_that_is_late_has_its_number_and_the_reader_goes_on() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let book = books.join("Harbour");
    fs::create_dir_all(&book)?;
    let greys = [51, 68, 85, 102, 119, 136, 153, 170];
    for (number, grey) in greys.iter().enumerate() {
        fs::write(book.join(format!("{number}.png")), page(*grey)?)?;
    }
    let run = Run::start(&kept, &books);
    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    let read = (380, 570);
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;

    // The file of this page gives nothing until something is written to it.
    let late = book.join("5.png");
    fs::remove_file(&late)?;
    let made = Command::new("mkfifo").arg(&late).status()?;
    assert!(made.success());
    let (left, right) = ((100, 1000), (1100, 1000));
    for grey in &greys[1..5] {
        run.tap(right)?;
        // A page that is there comes alone.
        assert_ne!(run.wait_for(MIDDLE, *grey)?, Refresh::Fast);
    }
    run.tap(right)?;
    assert_eq!(run.wait_for(MIDDLE, WHITE)?, Refresh::Fast);
    // The next number, and this one again.
    for way in [right, left] {
        run.tap(way)?;
        assert_eq!(run.wait_for(MIDDLE, WHITE)?, Refresh::Fast);
    }

    // One that is there comes at once, and this one is awaited again.
    run.tap(left)?;
    run.wait_for(MIDDLE, 119)?;
    run.tap(right)?;
    assert_eq!(run.wait_for(MIDDLE, WHITE)?, Refresh::Fast);

    let mut gate = File::options().write(true).open(&late)?;
    let whole = place.path().join("page");
    fs::write(&whole, page(136)?)?;
    fs::rename(&whole, &late)?;
    gate.write_all(&page(136)?)?;
    drop(gate);
    run.wait_for(MIDDLE, 136)?;
    run.quit()
}

#[test]
fn a_jump_in_a_comic_can_be_undone() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    comic(&books.join("Harbour.cbz"), &[51, 102, 153, 204])?;

    let run = Run::start(&kept, &books);
    let (first_card, read) = ((180, 500), (380, 570));
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;

    let (menu, end_of_line, undo) = ((618, 1300), (1170, 1440), (80, 1562));
    run.tap(MIDDLE)?;
    run.wait_for(menu, WHITE)?;
    run.tap(end_of_line)?;
    run.wait_for(MIDDLE, 204)?;
    run.tap(MIDDLE)?;
    run.wait_for(menu, 204)?;
    run.tap(undo)?;
    // The first page again, without the button.
    run.wait_for(undo, 51)?;
    run.quit()
}

#[test]
fn how_a_comic_is_shown_is_chosen_from_its_menu() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    comic(&books.join("Harbour.cbz"), &[51, 102, 153, 204])?;

    let run = Run::start(&kept, &books);
    let (first_card, read) = ((180, 500), (380, 570));
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;

    // Each at a side of its button, where there is no letter.
    let (view, one, two) = ((657, 1545), (112, 1088), (380, 1088));
    let (shift, right_to_left) = ((112, 862), (420, 1315));
    run.tap(MIDDLE)?;
    run.wait_for((618, 1300), WHITE)?;
    run.tap(view)?;
    run.wait_for(one, 0)?;
    run.tap(two)?;
    run.wait_for(two, 0)?;
    run.tap(shift)?;
    run.wait_for(shift, 0)?;
    run.tap(right_to_left)?;
    run.wait_for(right_to_left, 0)?;
    // A touch beside the card takes it away, the next one what is over the pages.
    let beside = (618, 600);
    run.tap(beside)?;
    run.wait_for((900, 824), 51)?;
    run.tap(beside)?;
    run.wait_for((300, 824), 102)?;
    run.quit()
}

#[test]
fn a_page_is_enlarged_by_a_finger_that_stays() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let book = books.join("Harbour");
    fs::create_dir_all(&book)?;
    // Each quarter of the pages has a grey of its own.
    let page = image::GrayImage::from_fn(600, 800, |x, y| {
        let quarter = u8::from(x >= 300) + 2 * u8::from(y >= 400);
        *Luma::from_slice(&[51 * (quarter + 1)])
    });
    for number in 0..2 {
        page.save(book.join(format!("{number}.png")))?;
    }
    let run = Run::start(&kept, &books);
    let (first_card, read, seen) = ((100, 400), (380, 570), (900, 1000));
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(seen, 204)?;

    // What is under the finger stays there.
    let finger = (100, 300);
    run.touch(Phase::Down, finger)?;
    run.wait_for(seen, 51)?;
    run.touch(Phase::Up, finger)?;
    let (left, right) = ((100, 1000), (1100, 1000));
    run.tap(right)?;
    run.wait_for(seen, 102)?;
    // The view follows the finger.
    run.swipe((900, 1300), 700)?;
    run.wait_for((900, 1200), 204)?;
    // The next page comes as large.
    for grey in [153, 204, 51] {
        run.tap(right)?;
        run.wait_for(seen, grey)?;
    }
    run.tap(left)?;
    run.wait_for(seen, 204)?;
    let whole_page = (80, 1562);
    run.tap(whole_page)?;
    run.wait_for(whole_page, 153)?;

    let around = (900, 1000);
    for (is_apart, grey) in [(true, 204), (false, 153)] {
        let pinch = Event::Pinch { around, is_apart };
        run.happen.send(Happening::Device(pinch))?;
        run.wait_for((400, 1100), grey)?;
    }
    run.quit()
}

#[test]
fn the_cover_of_the_last_book_is_shown_asleep_without_it() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let book = books.join("Harbour.cbz");
    comic(&book, &[51, 102])?;
    let run = Run::start(&kept, &books);
    let (first_card, read) = ((180, 500), (380, 570));
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;
    run.tap((1100, 1000))?;
    run.wait_for(MIDDLE, 102)?;
    // Nothing on the screen tells that it is kept.
    let start = Instant::now();
    while !kept.join("last-cover").exists() {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(20));
    }
    run.quit()?;
    fs::remove_file(book)?;

    let run = Run::start(&kept, &books);
    // The home screen is there, under its tab.
    run.wait_for((117, 1518), 0)?;
    let is_lent = false;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    run.quit()
}

#[test]
fn the_reader_goes_on_where_they_were_once_a_computer_gives_the_drive_back() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let library = (469, 1540);
    let run = Run::start(&kept, &books);
    run.wait_for(MIDDLE, 255)?;
    run.tap(library)?;
    run.wait_for((414, 1518), 0)?;
    run.happen.send(Happening::Device(Event::Computer))?;
    assert_eq!(run.end()?, End::Wanted);

    comic(&books.join("Harbour T01.cbz"), &[51, 102, 153])?;
    let run = Run::start(&kept, &books);
    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    let read = (380, 570);
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;
    run.tap((1100, 1000))?;
    run.wait_for(MIDDLE, 102)?;
    run.happen.send(Happening::Device(Event::Computer))?;
    assert_eq!(run.wait_for(MIDDLE, WHITE)?, Refresh::Clean);
    assert_eq!(run.end()?, End::Wanted);

    let run = Run::start(&kept, &books);
    run.wait_for(MIDDLE, 102)?;
    run.quit()?;
    // Once only.
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.quit()
}

#[test]
fn the_library_leads_from_an_author_to_a_series_and_its_volumes() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    for (file, grey) in [
        ("Harbour/Harbour T01.cbz", 51),
        ("Harbour/Harbour T02.cbz", 102),
        ("Lantern/Lantern T01.cbz", 153),
    ] {
        let file = books.join("Mangas/Ada Morel").join(file);
        fs::create_dir_all(file.parent().context("no directory")?)?;
        comic(&file, &[grey])?;
    }
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap((469, 1540))?;
    // The cover of the second series, in the frame of their author.
    run.wait_for((240, 450), 153)?;
    run.tap((180, 450))?;
    // Between the covers in the frame of the author.
    let harbour = (188, 450);
    run.wait_for(harbour, 51)?;
    run.tap(harbour)?;
    let second = (380, 800);
    run.wait_for(second, 102)?;
    // What a long press opens is there before the finger leaves, which does nothing more.
    run.touch(Phase::Down, second)?;
    run.wait_for(second, 255)?;
    run.touch(Phase::Up, second)?;
    // Elsewhere, it closes.
    run.tap((600, 100))?;
    run.wait_for(second, 102)?;
    run.tap(second)?;
    run.wait_for(MIDDLE, 102)?;
    run.quit()
}

#[test]
fn a_book_that_is_resumed_shows_its_cover_first_if_it_is_wanted() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    comic(&books.join("Harbour T01.cbz"), &[51, 102, 153, 204])?;
    let run = Run::start(&kept, &books);
    // The switch is the first of a page of the settings.
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((1110, 718))?;
    // The settings may be drawn once more before that page.
    let back = (57, 170);
    run.wait_for(back, 0)?;
    let switch = (1124, 415);
    run.tap(switch)?;
    run.wait_for(switch, 0)?;
    run.tap((150, 1540))?;
    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    let read = (380, 570);
    run.wait_for(read, 0)?;
    // Nothing of it is read yet.
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;
    let right = (1100, 1000);
    run.tap(right)?;
    run.wait_for(MIDDLE, 102)?;
    run.quit()?;

    let run = Run::start(&kept, &books);
    let resume = (560, 670);
    run.wait_for(resume, 0)?;
    run.tap(resume)?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    // The page comes by itself.
    assert_eq!(run.wait_for(MIDDLE, 102)?, Refresh::Clean);
    run.quit()
}

#[test]
fn a_list_stays_where_it_is_as_the_panel_closes() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    for name in 'A'..='Z' {
        let grey = if name == 'A' { 51 } else { 102 };
        let file = format!("Harbour by Ada {name} (Orchard, 2019).cbz");
        comic(&books.join(file), &[grey])?;
    }
    let run = Run::start(&kept, &books);
    // The cover of the first author of the library, and a button of the panel.
    let (first, button) = ((180, 500), (665, 170));
    // The home screen is there, under its tab.
    run.wait_for((117, 1518), 0)?;
    run.tap((469, 1540))?;
    run.wait_for(first, 51)?;
    for _ in 0..2 {
        run.swipe((70, 40), 700)?;
        run.wait_for(button, 0)?;
        run.swipe((70, 820), 300)?;
        run.wait_for(first, 51)?;
    }
    run.quit()
}

#[test]
fn the_panel_opens_over_a_page_and_leads_to_the_settings() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    comic(&books.join("Harbour T01.cbz"), &[51, 102])?;
    let run = Run::start(&kept, &books);
    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    let read = (380, 570);
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;

    // In the black of the first button.
    let wifi = (665, 170);
    run.swipe((70, 40), 700)?;
    run.wait_for(wifi, 0)?;
    run.swipe((70, 820), 300)?;
    run.wait_for(wifi, 51)?;

    // The same come with a finger that goes down from the middle, or a touch there or
    // at the top, and the light is one of them.
    for way in 0..3 {
        match way {
            0 => run.swipe(MIDDLE, 1400)?,
            1 => run.tap((1200, 60))?,
            _ => run.tap(MIDDLE)?,
        }
        run.wait_for(wifi, 0)?;
        if way < 2 {
            run.tap(MIDDLE)?;
            run.wait_for(wifi, 51)?;
        }
    }
    let (more, first_block) = ((1068, 290), (260, 290));
    run.tap(more)?;
    run.wait_for(first_block, 0)?;
    run.tap(MIDDLE)?;
    run.wait_for(wifi, 51)?;

    run.swipe((70, 40), 700)?;
    run.wait_for(wifi, 0)?;
    let settings = (1134, 170);
    run.tap(settings)?;
    // Neither the panel nor the page.
    run.wait_for(MIDDLE, 255)?;
    let home = (150, 1540);
    run.tap(home)?;
    // The cover of the book that was read, on the home screen.
    let last = (220, 500);
    run.wait_for(last, 51)?;

    // The controls of a book lead home from wherever it was opened.
    run.tap((469, 1540))?;
    run.wait_for((180, 500), 51)?;
    run.tap((180, 500))?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for((618, 1300), 51)?;
    run.tap(MIDDLE)?;
    run.wait_for(wifi, 0)?;
    run.tap((190, 170))?;
    run.wait_for((117, 1518), 0)?;
    run.quit()
}

#[test]
fn a_network_is_joined_with_what_is_typed() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((1086, 298))?;
    // The switch of the Wi-Fi, then the two networks.
    run.wait_for((1092, 438), 0)?;
    run.tap((400, 858))?;
    assert_eq!(
        run.joined.recv_timeout(PATIENCE)?,
        ("Lantern".to_owned(), None)
    );
    run.tap((400, 742))?;
    // The keyboard: too short, nothing is done.
    let (one, done) = ((70, 1034), (1114, 1562));
    run.wait_for((118, 1430), 0)?;
    for _ in 0..7 {
        run.tap(one)?;
    }
    run.tap(done)?;
    run.tap(one)?;
    run.tap(done)?;
    let typed = Some("11111111".to_owned());
    assert_eq!(
        run.joined.recv_timeout(PATIENCE)?,
        ("Harbour".to_owned(), typed)
    );
    run.quit()
}

#[test]
fn headphones_are_found_connected_and_left() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    let bluetooth = || {
        let bluetooth = run.bluetooth.lock();
        bluetooth.unwrap_or_else(PoisonError::into_inner)
    };
    let link = || bluetooth().found.first().map(|it| it.link);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((400, 438))?;
    let (switch, search, found) = ((1124, 438), (150, 604), (400, 742));
    run.wait_for((57, 170), 0)?;
    run.tap(switch)?;
    run.wait_for(switch, 0)?;
    let under_found = (560, 800);
    run.tap(search)?;
    run.wait_for(under_found, 187)?;
    assert_eq!(link(), Some(Link::Apart));
    run.tap(found)?;
    // Connected, it has a card: its edge, and its second button.
    let (edge, louder) = ((169, 824), (890, 659));
    let disconnect = (618, 879);
    run.wait_for((1009, 730), 85)?;
    assert_eq!(link(), Some(Link::Connected));
    run.tap(found)?;
    run.wait_for(edge, 0)?;
    run.tap(louder)?;
    // The fifth of its blocks.
    run.wait_for((640, 659), 0)?;
    assert_eq!(bluetooth().volume, Some(5));

    run.tap(disconnect)?;
    run.wait_for(edge, 255)?;
    // One that refuses can still be forgotten.
    assert_eq!(link(), Some(Link::Refused));
    // Its card has two buttons less, and no volume.
    let (edge, forget) = ((271, 824), (618, 872));
    run.tap(found)?;
    run.wait_for(edge, 0)?;
    run.tap(forget)?;
    run.wait_for(edge, 255)?;
    assert_eq!(link(), Some(Link::Apart));

    // Headphones that leave take their card with them.
    run.tap(found)?;
    run.wait_for((1009, 730), 85)?;
    run.tap(found)?;
    run.wait_for((169, 824), 0)?;
    if let Some(found) = bluetooth().found.first_mut() {
        found.link = Link::Apart;
    }
    run.happen.send(Happening::Device(Event::Status))?;
    run.wait_for((169, 824), 255)?;

    run.tap(switch)?;
    run.wait_for(switch, 255)?;
    // The same from the panel, in the black of its button.
    run.swipe((70, 40), 700)?;
    run.wait_for((665, 170), 0)?;
    run.tap((804, 170))?;
    run.wait_for((772, 170), 0)?;
    assert!(bluetooth().is_on);
    run.quit()
}

#[test]
fn a_finger_that_stays_on_a_radio_shows_what_it_knows() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    comic(&books.join("Harbour T01.cbz"), &[51])?;
    let run = Run::start(&kept, &books);
    let bluetooth = || {
        let bluetooth = run.bluetooth.lock();
        bluetooth.unwrap_or_else(PoisonError::into_inner)
    };
    let link = || bluetooth().found.first().map(|it| it.link);
    bluetooth().is_on = true;
    bluetooth().found.push(Nearby {
        address: Address("known".to_owned()),
        name: "Headphones".to_owned(),
        kind: device::Kind::Headphones,
        is_known: true,
        link: Link::Apart,
    });
    let (wifi, headphones) = ((694, 170), (804, 170));
    // The edge of the card, then what is in it.
    let edge = (618, 501);
    let (switch, first) = ((928, 602), (400, 730));
    let (settings, close) = ((618, 1102), (618, 1212));

    let first_card = (180, 500);
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    let read = (380, 570);
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for(MIDDLE, 51)?;
    run.happen.send(Happening::Device(Event::Status))?;
    run.tap(MIDDLE)?;
    run.wait_for((772, 170), 0)?;
    run.touch(Phase::Down, headphones)?;
    run.wait_for(edge, 0)?;
    run.touch(Phase::Up, headphones)?;

    run.tap(first)?;
    run.wait_until("it is connected", || link() == Some(Link::Connected));
    assert!(bluetooth().is_on);
    run.tap(first)?;
    run.wait_until("it is left", || link() == Some(Link::Refused));
    run.tap(switch)?;
    run.wait_until("it is off", || !bluetooth().is_on);
    run.tap(close)?;
    run.wait_for(edge, 51)?;

    // The settings close the book.
    run.touch(Phase::Down, wifi)?;
    run.wait_for(edge, 0)?;
    run.touch(Phase::Up, wifi)?;
    run.tap(settings)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.quit()
}

/// Silence, for so many seconds.
fn sound(path: &Path, seconds: u32) -> io::Result<()> {
    const RATE: u32 = 8_000;
    let size = seconds * RATE * 2;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + size).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend(size.to_le_bytes());
    bytes.resize(bytes.len() + size as usize, 0);
    fs::write(path, bytes)
}

#[test]
fn an_audiobook_goes_on_until_its_headphones_leave() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let audiobooks = place.path().join("audiobooks");
    fs::create_dir_all(&books)?;
    fs::create_dir_all(&audiobooks)?;
    sound(&audiobooks.join("Harbour.wav"), 600)?;
    let run = Run::start(&kept, &books);
    let link = |link| run.link_headphones(link);
    let is_heard = || run.heard.load(Ordering::Relaxed) > 0;
    let (audio, on_audio) = ((766, 1540), (711, 1518));
    let (book, edge) = ((180, 460), (618, 501));
    // The black of what has it heard, on its page.
    let listen = (376, 578);
    // The black of the button that plays.
    let play = (560, 1234);
    link(Link::Apart)?;
    run.wait_for((117, 1518), 0)?;
    run.tap(audio)?;
    run.wait_for(on_audio, 0)?;
    // The edge of its cover.
    run.wait_for((57, 460), 0)?;
    run.tap(book)?;
    run.wait_for(listen, 0)?;
    run.tap(listen)?;
    // Nothing is there to hear it with: what can be connected is shown.
    run.wait_for(edge, 0)?;
    assert!(!is_heard());
    run.tap((400, 730))?;
    run.wait_until("it is heard", is_heard);
    run.wait_for(play, 0)?;
    // Its time passes on the screen.
    for _ in 0..3 {
        run.screens.recv_timeout(PATIENCE)?;
    }

    // It goes on while the device sleeps, until the battery is nearly empty.
    let stop = |battery| -> anyhow::Result<()> {
        run.battery.store(battery, Ordering::Relaxed);
        run.happen.send(Happening::Device(Event::Status))?;
        run.happen.send(Happening::Device(Event::Stopping))?;
        Ok(())
    };
    let is_lent = false;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    // The picture is over the player.
    run.wait_for(play, 255)?;
    stop(20)?;
    run.wait_until("the device goes on", || {
        run.put_off.load(Ordering::Relaxed) == 1
    });
    assert!(is_heard());
    stop(5)?;
    run.wait_until("the sound ends", || !is_heard());
    assert_eq!(run.put_off.load(Ordering::Relaxed), 1);
    // It is kept just after the sound ended.
    run.wait_until("its place is kept", || kept.join("listened.json").exists());

    run.happen.send(Happening::Device(Event::Awake))?;
    run.wait_for(play, 0)?;
    run.tap(play)?;
    run.wait_until("it is heard again", is_heard);
    // The button of some headphones only ever says to play.
    for goes_on in [false, true] {
        run.happen
            .send(Happening::Device(Event::Listen(Button::Play)))?;
        run.wait_until("the button is obeyed", || is_heard() == goes_on);
    }
    link(Link::Apart)?;
    run.wait_until("it stops with its headphones", || !is_heard());
    run.quit()?;

    // Home then has it first, and goes on with it.
    let run = Run::start(&kept, &books);
    let is_heard = || run.heard.load(Ordering::Relaxed) > 0;
    let (resume, only_resume) = ((620, 452), (900, 452));
    run.link_headphones(Link::Apart)?;
    run.wait_for(resume, 0)?;
    run.tap(resume)?;
    // It asks for something to be heard with.
    run.wait_for(edge, 0)?;
    run.tap((400, 730))?;
    run.wait_for(edge, 255)?;
    run.wait_until("it goes on", is_heard);
    run.wait_for(play, 0)?;
    run.tap((120, 170))?;
    // While it is heard, the same button is shorter, and pauses.
    run.wait_for(resume, 0)?;
    run.wait_for(only_resume, 255)?;
    run.tap(resume)?;
    run.wait_for(only_resume, 0)?;
    run.wait_until("it pauses", || !is_heard());
    run.quit()
}

#[test]
fn the_songs_of_an_album_are_played_in_order_or_not() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let album = place.path().join("music").join("Ada Morel").join("Harbour");
    fs::create_dir_all(&books)?;
    fs::create_dir_all(&album)?;
    for song in ["1 Storm.wav", "2 Quay.wav", "3 Gulls.wav"] {
        sound(&album.join(song), 60)?;
    }
    let run = Run::start(&kept, &books);
    let is_heard = || run.heard.load(Ordering::Relaxed) > 0;
    run.link_headphones(Link::Connected)?;
    let (audio, music) = ((766, 1540), (480, 170));
    let (cover, listen) = ((57, 460), (376, 578));
    // The black of the button that plays, and what leads back from the player.
    let (play, back) = ((560, 1234), (130, 170));
    run.wait_for((117, 1518), 0)?;
    run.tap(audio)?;
    run.wait_for((711, 1518), 0)?;
    run.tap(music)?;
    run.wait_for(cover, 0)?;
    run.tap((180, 460))?;
    run.wait_for(listen, 0)?;
    run.tap(listen)?;
    run.wait_for(play, 0)?;
    run.wait_until("it is heard", is_heard);
    // Each song has its line, in black while it is heard.
    let second = (40, 798);
    run.tap((400, 1210))?;
    run.tap((828, 1234))?;
    run.tap(back)?;
    run.wait_for(second, 0)?;
    // Paused there, it goes on with the same song.
    let between_bars = (422, 580);
    run.tap(listen)?;
    run.wait_for(between_bars, 255)?;
    run.wait_until("it pauses", || !is_heard());
    run.tap(listen)?;
    run.wait_until("it goes on", is_heard);
    run.wait_for(play, 0)?;
    run.tap(back)?;
    run.wait_for(second, 0)?;
    run.tap((800, 580))?;
    run.wait_for(play, 0)?;
    run.wait_until("it is heard still", is_heard);
    run.quit()?;
    // Home does not go on with it as with a book.
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    assert!(!kept.join("listened.json").exists());
    run.quit()
}

#[test]
fn an_audiobook_is_marked_and_filtered() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let audiobooks = place.path().join("audiobooks");
    fs::create_dir_all(&books)?;
    fs::create_dir_all(&audiobooks)?;
    sound(&audiobooks.join("Harbour.wav"), 60)?;
    sound(&audiobooks.join("Lantern.wav"), 60)?;
    let run = Run::start(&kept, &books);
    // The left edges of the covers.
    let (first, second) = ((57, 460), (345, 460));
    run.wait_for((117, 1518), 0)?;
    run.tap((766, 1540))?;
    run.wait_for(second, 0)?;
    run.tap((180, 460))?;
    // The bar under the title is whole once it is marked.
    let (listen, bar) = ((376, 578), (1100, 387));
    run.wait_for(listen, 0)?;
    run.tap((800, 580))?;
    run.wait_for(bar, 0)?;
    run.tap((130, 170))?;
    run.wait_for(second, 0)?;

    let (filter, card) = ((715, 278), (57, 500));
    let (all, finished) = ((160, 474), (790, 474));
    run.tap((600, 278))?;
    run.wait_for(card, 0)?;
    // Nothing opens under it.
    run.swipe((70, 40), 700)?;
    run.tap(finished)?;
    // Black on its button for as long as it leaves some out.
    run.wait_for(filter, 0)?;
    run.tap((600, 278))?;
    run.wait_for(card, 0)?;
    run.tap(all)?;
    run.wait_for(second, 0)?;
    run.tap((180, 460))?;
    run.wait_for(bar, 0)?;
    run.tap((800, 580))?;
    run.wait_for(bar, 255)?;
    run.tap((130, 170))?;
    run.wait_for(first, 0)?;
    run.quit()
}

#[test]
fn the_reader_turns_the_history_off_and_erases_it() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    let activity = kept.join("activity");
    fs::create_dir_all(&activity)?;
    fs::create_dir_all(&books)?;
    let month = activity.join("2026-12.json");
    fs::write(&month, "{}")?;
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((400, 718))?;
    let (keeps, erase) = ((1124, 878), (1100, 994));
    run.wait_for(keeps, 0)?;
    run.tap(keeps)?;
    run.wait_for(keeps, 255)?;
    run.tap(erase)?;
    run.wait_for((101, 824), 0)?;
    // At the right of the one that changes nothing.
    run.tap((464, 872))?;
    run.wait_for((101, 824), 255)?;
    run.quit()?;
    assert!(!month.exists());

    // The choice is kept.
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((400, 718))?;
    run.wait_for(keeps, 255)?;
    run.quit()
}

#[test]
fn the_reader_chooses_a_language_and_restarts_the_device() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    // The language and the region, then the language, then the second one.
    let back = (57, 170);
    run.tap((400, 998))?;
    run.wait_for(back, 0)?;
    run.tap((400, 438))?;
    let under_second = (560, 588);
    run.wait_for(under_second, 187)?;
    run.tap((200, 530))?;
    run.wait_for(under_second, 255)?;
    run.tap(SETTINGS)?;
    run.wait_for(back, 255)?;

    // The device only restarts once the reader agrees.
    let (restart, agree) = ((420, 1314), (405, 872));
    run.tap(restart)?;
    run.wait_for(agree, 0)?;
    run.tap((200, 872))?;
    run.wait_for(agree, 255)?;
    // The same from the button of the device: the edge of the card comes first.
    run.happen.send(Happening::Device(Event::Held))?;
    run.wait_for((271, 824), 0)?;
    run.tap((618, 830))?;
    run.wait_for(agree, 0)?;
    run.tap(agree)?;
    assert_eq!(run.end()?, End::Restarted);
    let kept = fs::read_to_string(kept.join("options.json"))?;
    let kept: serde_json::Value = serde_json::from_str(&kept)?;
    assert_eq!(kept["language"], "French");
    Ok(())
}

#[test]
fn an_empty_battery_is_told_until_the_reader_goes_on() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    let home = (117, 1518);
    run.wait_for(home, 0)?;
    run.happen.send(Happening::Device(Event::Emptied))?;
    assert_eq!(run.wait_for(home, WHITE)?, Refresh::Clean);
    // What is under the finger is not shown, and does not open.
    run.tap(SETTINGS)?;
    assert_eq!(run.wait_for(home, 0)?, Refresh::Clean);
    run.quit()
}

#[test]
fn the_wifi_is_offered_when_it_is_needed() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.turn(Network::Off)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    // A server to link, whose address is typed under the question.
    run.tap((400, 578))?;
    let turn_on = (400, 872);
    run.wait_for(turn_on, 0)?;
    run.tap(turn_on)?;
    run.wait_for(turn_on, 255)?;
    assert_eq!(
        *run.network.lock().unwrap_or_else(PoisonError::into_inner),
        Network::Away
    );
    run.quit()
}

#[test]
fn the_time_zone_is_asked_once() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let told = || Happening::Time(Some(Told::new(Timestamp::now())));
    // In the black of the answer that leads to the cities.
    let (choose, not_now) = ((418, 872), (260, 872));
    let run = Run::start(&kept, &books);
    let home = (117, 1518);
    run.wait_for(home, 0)?;
    // Not under the panel, but once it is closed.
    let button = (665, 170);
    run.swipe((70, 40), 700)?;
    run.wait_for(button, 0)?;
    run.happen.send(told())?;
    run.swipe((70, 820), 300)?;
    run.wait_for(choose, 0)?;
    run.tap(not_now)?;
    run.wait_for(choose, 255)?;

    // Neither when the network tells the time again, nor at another start: the panel
    // does not come over a question.
    run.happen.send(told())?;
    run.swipe((70, 40), 700)?;
    run.wait_for(button, 0)?;
    run.quit()?;
    let run = Run::start(&kept, &books);
    run.wait_for(home, 0)?;
    run.happen.send(told())?;
    run.swipe((70, 40), 700)?;
    run.wait_for(button, 0)?;
    run.quit()
}

/// Where nothing answers.
const NOBODY: &str = "http://127.0.0.1:1";

fn account() -> serde_json::Value {
    serde_json::json!({
        "kind": "komga",
        "address": NOBODY,
        "side": "home",
        "name": "reader",
        "key": "none",
    })
}

/// A server that answers this at each path, for as long as the test runs, or only the part
/// that is asked for. Gives its port.
fn serve(answer: impl Fn(&str) -> Vec<u8> + Send + 'static) -> io::Result<u16> {
    serve_told(move |path, _| answer(path))
}

/// The same, for one that looks at what it is told.
fn serve_told(answer: impl Fn(&str, &[u8]) -> Vec<u8> + Send + 'static) -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || -> io::Result<()> {
        loop {
            let (mut stream, _) = listener.accept()?;
            let mut request = BufReader::new(&stream);
            let (mut asked, mut length, mut part) = (String::new(), 0, None);
            request.read_line(&mut asked)?;
            loop {
                let mut header = String::new();
                request.read_line(&mut header)?;
                let header = header.trim().to_ascii_lowercase();
                if header.is_empty() {
                    break;
                }
                if let Some(it) = header.strip_prefix("content-length:") {
                    length = it.trim().parse().unwrap_or_default();
                }
                if let Some(it) = header.strip_prefix("range: bytes=") {
                    let ends = it.split_once('-').unwrap_or((it, ""));
                    part = ends
                        .0
                        .parse()
                        .ok()
                        .map(|it: usize| (it, ends.1.parse().ok()));
                }
            }
            // One that is not read would cut the answer.
            let mut told = Vec::new();
            request.take(length).read_to_end(&mut told)?;
            let path = asked.split(' ').nth(1).unwrap_or_default();
            let answer = answer(path.split('?').next().unwrap_or_default(), &told);
            let size = answer.len();
            let (start, last) = part.unwrap_or((0, None));
            let end = last.map_or(size, |it: usize| size.min(it + 1));
            let sent = answer.get(start..end).unwrap_or_default();
            let status = if part.is_some() {
                format!(
                    "206 Partial Content\r\nContent-Range: bytes {start}-{}/{size}",
                    end - 1
                )
            } else {
                "200 OK".to_owned()
            };
            let kind = match answer.get(..4) {
                Some(b"\x89PNG") => "image/png",
                Some(b"RIFF") => "audio/wav",
                _ => "application/json",
            };
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                sent.len()
            )?;
            // The reader may not wait for all of it.
            stream.write_all(sent).ok();
        }
    });
    Ok(port)
}

/// What one without books answers.
fn nothing(path: &str) -> Vec<u8> {
    let answer = match path {
        "/api/v1/claim" => r#"{"isClaimed":true}"#,
        "/api/v1/libraries" => "[]",
        _ => r#"{"content":[],"last":true}"#,
    };
    answer.into()
}

/// What one with a series of five volumes answers: all its pictures are of this grey.
fn orchard(path: &str, picture: &[u8]) -> Vec<u8> {
    let book = |number: usize| {
        serde_json::json!({
            "id": format!("orchard-{number}"),
            "seriesId": "orchard",
            "seriesTitle": "Orchard",
            "media": { "status": "READY", "mediaProfile": "DIVINA", "pagesCount": 2 },
            "metadata": { "title": format!("Orchard T{number}"), "number": number.to_string() },
            "readProgress": null,
        })
    };
    let series = serde_json::json!({
        "id": "orchard",
        "libraryId": "comics",
        "booksCount": 5,
        "booksReadCount": 0,
        "metadata": { "title": "Orchard", "summary": "", "readingDirection": "", "genres": [] },
        "booksMetadata": {
            "authors": [{ "name": "Ada Morel", "role": "writer" }],
            "summary": "",
        },
    });
    let page = serde_json::json!({ "width": 300, "height": 400 });
    let answer = match path {
        "/api/v1/series/orchard" => series,
        "/api/v1/series/list" => serde_json::json!({ "content": [series], "last": true }),
        "/api/v1/books/list" => {
            let books: Vec<_> = (1..=5).map(book).collect();
            serde_json::json!({ "content": books, "last": true })
        }
        path if path.ends_with("/pages") => serde_json::json!([page, page]),
        path if path.contains("/pages/") || path.ends_with("/thumbnail") => {
            return picture.to_vec();
        }
        _ => return nothing(path),
    };
    answer.to_string().into()
}

/// What a Jellyfin with an album of three songs and no book answers.
fn harbour(path: &str, picture: &[u8], sound: &[u8]) -> Vec<u8> {
    if path.contains("/Images/") {
        return picture.to_vec();
    }
    if path.starts_with("/Audio/") {
        return sound.to_vec();
    }
    let song = |number: usize| {
        serde_json::json!({
            "Id": format!("harbour-{number}"),
            "Name": format!("Quay {number}"),
            "Album": "Harbour",
            "AlbumId": "harbour",
            "AlbumArtist": "Ada Morel",
            "AlbumPrimaryImageTag": "tag",
            "IndexNumber": number,
            "RunTimeTicks": 600_000_000,
        })
    };
    let songs: Vec<_> = (1..=3).map(song).collect();
    serde_json::json!({ "Items": songs, "TotalRecordCount": 3 })
        .to_string()
        .into()
}

/// An Audiobookshelf with a book of two files of a minute, and where the listener is in it.
struct Tides {
    picture: Vec<u8>,
    sound: Vec<u8>,
    place: Arc<Mutex<serde_json::Value>>,
}

impl Tides {
    fn answer(&self, path: &str, told: &[u8]) -> Vec<u8> {
        let mut place = self.place.lock().unwrap_or_else(PoisonError::into_inner);
        let file = |ino: &str, start: u32| {
            serde_json::json!({
                "index": 1,
                "ino": ino,
                "title": format!("{ino}.wav"),
                "duration": 60,
                "startOffset": start,
            })
        };
        let answer = match path {
            "/status" => serde_json::json!({
                "app": "audiobookshelf",
                "serverVersion": "3.0.1",
                "isInit": true,
                "authMethods": ["local"],
            }),
            "/login" => serde_json::json!({
                "user": { "id": "reader", "username": "reader", "accessToken": "key", "refreshToken": "next" },
            }),
            "/api/libraries" => serde_json::json!({
                "libraries": [{ "id": "books", "mediaType": "book" }],
            }),
            "/api/libraries/books/items" => serde_json::json!({
                "results": [{ "id": "tides", "addedAt": 1 }],
                "total": 1,
            }),
            "/api/items/batch/get" => serde_json::json!({
                "libraryItems": [{
                    "id": "tides",
                    "addedAt": 1,
                    "updatedAt": 1,
                    "media": {
                        "metadata": {
                            "title": "Tides",
                            "genres": [],
                            "publishedYear": null,
                            "authors": [{ "id": "1", "name": "Ada Morel" }],
                        },
                        "coverPath": "/cover.jpg",
                        "chapters": [],
                        "tracks": [file("1", 0), file("2", 60)],
                    },
                }],
            }),
            "/api/me/progress" => serde_json::json!({ "mediaProgress": [*place] }),
            "/api/me/progress/tides" => {
                if let Ok(serde_json::Value::Object(told)) = serde_json::from_slice(told)
                    && let Some(place) = place.as_object_mut()
                {
                    place.extend(told);
                }
                place.clone()
            }
            "/api/items/tides/cover" => return self.picture.clone(),
            _ => return self.sound.clone(),
        };
        answer.to_string().into()
    }
}

fn place_in_tides(at: u32, heard: Timestamp) -> serde_json::Value {
    serde_json::json!({
        "libraryItemId": "tides",
        "episodeId": null,
        "duration": 120,
        "currentTime": at,
        "isFinished": false,
        "lastUpdate": heard.as_millisecond(),
    })
}

/// That of a Jellyfin, which has a session.
fn listener(address: &str) -> serde_json::Value {
    serde_json::json!({
        "kind": "jellyfin",
        "address": address,
        "side": "home",
        "name": "reader",
        "key": {
            "address": address,
            "device": "device",
            "session": { "viewer": "viewer", "name": "reader", "token": "token" },
        },
    })
}

fn link(kept: &Path, address: &str) -> anyhow::Result<()> {
    let mut account = account();
    account["address"] = address.into();
    keep_server(kept, &account)
}

fn keep_server(kept: &Path, account: &serde_json::Value) -> anyhow::Result<()> {
    fs::create_dir_all(kept)?;
    let servers = serde_json::json!([{ "name": null, "account": account }]);
    fs::write(kept.join("servers.json"), servers.to_string())?;
    // The time of the internet would come at any moment, with a question over the page.
    let options = serde_json::json!({ "is_on_network_time": false });
    fs::write(kept.join("options.json"), options.to_string())?;
    Ok(())
}

#[test]
fn the_volumes_of_a_server_are_picked_and_come_on_the_device() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let picture = page(51)?;
    let port = serve(move |path| orchard(path, &picture))?;
    let address = format!("http://127.0.0.1:{port}");
    link(&kept, &address)?;

    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap((469, 1540))?;
    // Without a network, only what is on the device is shown.
    let (here, first_card) = ((175, 276), (180, 500));
    run.wait_for(here, 0)?;
    run.tap(here)?;
    run.wait_for(first_card, 51)?;
    run.tap(first_card)?;
    run.wait_for((380, 570), 0)?;
    run.tap((1100, 168))?;
    // The next three are picked already; the second goes, and the last comes.
    let (second, last, done) = ((380, 700), (1080, 700), (618, 1396));
    let mark_of_last = (1108, 565);
    run.wait_for((380, 1396), 0)?;
    run.tap(second)?;
    run.tap(last)?;
    run.wait_for(mark_of_last, 0)?;
    run.turn(Network::Off)?;
    run.tap(done)?;
    let turn_on = (400, 872);
    run.wait_for(turn_on, 0)?;
    run.tap(turn_on)?;
    run.wait_for(turn_on, 255)?;
    // The reader does not wait for it.
    run.tap((254, 872))?;
    run.wait_for(turn_on, 51)?;
    assert_eq!(
        *run.network.lock().unwrap_or_else(PoisonError::into_inner),
        Network::Away
    );
    let mut account = account();
    account["address"] = address.into();
    let owner = serde_json::from_value::<Account>(account)?;
    let start = Instant::now();
    let whole = || -> anyhow::Result<Vec<String>> {
        let copies = Store::new(kept.join("downloads")).open(&owner.owner(), SERVER)?;
        let states = copies.states().into_iter();
        let whole = states.filter(|(_, it)| *it == Copy::Whole);
        let mut whole: Vec<String> = whole.map(|(book, _)| book.id).collect();
        whole.sort();
        Ok(whole)
    };
    while whole()?.len() < 3 {
        assert!(start.elapsed() < PATIENCE);
        thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(whole()?, ["orchard-1", "orchard-3", "orchard-5"]);
    run.quit()
}

#[test]
fn the_music_of_a_server_is_heard_from_there_then_from_its_copy() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let file = place.path().join("song.wav");
    sound(&file, 60)?;
    let (picture, song) = (page(51)?, fs::read(file)?);
    let port = serve(move |path| harbour(path, &picture, &song))?;
    keep_server(&kept, &listener(&format!("http://127.0.0.1:{port}")))?;

    let run = Run::start(&kept, &books);
    run.link_headphones(Link::Connected)?;
    run.turn(Network::Connected)?;
    let is_heard = || run.heard.load(Ordering::Relaxed) > 0;
    let (listen, play, back) = ((376, 578), (560, 1234), (130, 170));
    // The cloud of the last song.
    let cloud = (1177, 888);
    run.wait_for((117, 1518), 0)?;
    run.tap((766, 1540))?;
    run.wait_for((711, 1518), 0)?;
    run.tap((480, 170))?;
    run.wait_for((180, 420), 51)?;
    run.tap((180, 460))?;
    run.wait_for(cloud, 0)?;
    run.tap(listen)?;
    run.wait_for(play, 0)?;
    run.wait_until("it is heard from the server", is_heard);
    run.tap(play)?;
    run.wait_until("it stops", || !is_heard());
    run.tap(back)?;
    run.wait_for(cloud, 0)?;

    let copy = (1000, 168);
    run.tap(copy)?;
    run.wait_for(cloud, 255)?;
    run.turn(Network::Off)?;
    run.tap(listen)?;
    run.wait_for(play, 0)?;
    run.wait_until("its copy is heard", is_heard);
    run.tap(back)?;
    run.wait_for(listen, 0)?;
    run.tap(back)?;
    run.wait_for((180, 420), 51)?;

    // The page of the downloads leads to it, and it is taken away from there.
    run.tap((1134, 168))?;
    run.wait_for((180, 420), 255)?;
    run.tap((400, 540))?;
    run.wait_for(listen, 0)?;
    run.tap(copy)?;
    let agree = (400, 872);
    run.wait_for(agree, 0)?;
    run.tap(agree)?;
    run.wait_for(cloud, 0)?;
    run.quit()
}

#[test]
fn an_audiobook_of_a_server_goes_on_from_where_the_listener_was() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let file = place.path().join("sound.wav");
    sound(&file, 60)?;
    let there = Arc::new(Mutex::new(place_in_tides(70, Timestamp::UNIX_EPOCH)));
    let tides = Tides {
        picture: page(51)?,
        sound: fs::read(file)?,
        place: Arc::clone(&there),
    };
    let there = || there.lock().unwrap_or_else(PoisonError::into_inner);
    // Who comes back later hears the last seconds again.
    let is_near = |at: f64| {
        there()["currentTime"]
            .as_f64()
            .is_some_and(|it| it != at && (it - at).abs() < 10.0)
    };
    let port = serve_told(move |path, told| tides.answer(path, told))?;
    let guest: Arc<dyn Guest> = Arc::new(Audiobookshelf::new(guest::keys(&kept)));
    let found = server::find(&format!("http://127.0.0.1:{port}"), None, Some(&*guest))?;
    let account = server::sign_in(&found, "reader", "secret", None, Some(guest))?;
    keep_server(&kept, &serde_json::to_value(account)?)?;

    // The page of the book, its button to listen, then that of the player.
    let (card, listen, play, back) = ((180, 460), (376, 578), (560, 1234), (130, 170));
    let run = Run::start(&kept, &books);
    run.link_headphones(Link::Connected)?;
    run.turn(Network::Connected)?;
    let is_heard = || run.heard.load(Ordering::Relaxed) > 0;
    run.wait_for((117, 1518), 0)?;
    run.tap((766, 1540))?;
    run.wait_for((180, 420), 51)?;
    run.tap(card)?;
    run.wait_for(listen, 0)?;
    run.tap(listen)?;
    run.wait_for(play, 0)?;
    run.wait_until("it is heard from the server", is_heard);
    run.tap(play)?;
    run.wait_until("its server knows where they stopped", || is_near(70.0));

    // They went on from another device.
    *there() = place_in_tides(20, Timestamp::now());
    run.tap(back)?;
    run.wait_for(listen, 0)?;
    run.tap(listen)?;
    run.wait_for(play, 0)?;
    // It plays then stops, until the answer of the server came before.
    run.wait_until("it goes there", || {
        thread::sleep(Duration::from_millis(200));
        run.tap(play).is_ok() && is_near(20.0)
    });
    run.quit()
}

#[test]
fn a_book_of_a_server_comes_once_there_is_a_network() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let picture = page(51)?;
    let port = serve(move |path| orchard(path, &picture))?;
    let address = format!("http://127.0.0.1:{port}");
    link(&kept, &address)?;

    let run = Run::start(&kept, &books);
    let second = (184, 1020);
    run.wait_for(second, 51)?;
    run.turn(Network::Off)?;
    run.tap(second)?;
    // A sleep leaves the question, and the book that waits for its answer.
    let turn_on = (400, 872);
    run.wait_for(turn_on, 0)?;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent: false }))?;
    run.happen.send(Happening::Device(Event::Awake))?;
    run.wait_for((380, 570), 0)?;
    // From the page of its series, then.
    run.tap((400, 700))?;
    run.wait_for(turn_on, 0)?;
    run.tap(turn_on)?;
    run.wait_for(turn_on, 255)?;
    run.turn(Network::Connected)?;
    run.wait_for((618, 1600), 51)?;
    run.quit()?;

    let mut account = account();
    account["address"] = address.into();
    let owner = serde_json::from_value::<Account>(account)?.owner();
    let copies = Store::new(kept.join("downloads")).open(&owner, SERVER)?;
    assert!(copies.states().is_empty());
    Ok(())
}

#[test]
fn a_server_is_given_an_address_away_from_home() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let servers = kept.join("servers.json");
    link(&kept, NOBODY)?;
    let address = format!("127.0.0.1:{}", serve(nothing)?);

    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((1134, 578))?;
    // The button below the servers, the last one of a server, then the keyboard.
    let link = (179, 613);
    run.wait_for(link, 0)?;
    run.tap((1134, 460))?;
    run.wait_for((238, 1110), 0)?;
    run.tap((1100, 630))?;
    run.wait_for((118, 1430), 0)?;
    for sign in address.chars() {
        run.tap(match sign {
            '.' => (1066, 1430),
            ':' => (616, 1562),
            '0' => (966, 1034),
            _ => (
                100 * sign.to_digit(10).context("a digit")? as i32 - 32,
                1034,
            ),
        })?;
    }
    run.tap((1114, 1562))?;
    run.wait_for(link, 0)?;
    run.quit()?;

    let kept: serde_json::Value = serde_json::from_slice(&fs::read(&servers)?)?;
    assert_eq!(kept[0]["account"]["other"], format!("http://{address}"));
    assert_eq!(kept[0]["account"]["address"], account()["address"]);
    Ok(())
}

fn open_copies(kept: &Path) -> anyhow::Result<Copies> {
    let owner = serde_json::from_value::<Account>(account())?.owner();
    Ok(Store::new(kept.join("downloads")).open(&owner, SERVER)?)
}

/// Three volumes that a server which does not answer is to give.
fn downloads_to_come(kept: &Path) -> anyhow::Result<Vec<Key>> {
    link(kept, NOBODY)?;
    let key = |id: String| Key { shelf: SERVER, id };
    let series = Series {
        key: key("orchard".to_owned()),
        title: "Orchard".to_owned(),
        authors: Vec::new(),
        edition: None,
        year: None,
        unread: None,
        books: Some(3),
        kind: None,
        added: None,
        read: None,
    };
    let books = (1..=3).map(|number| Book {
        key: key(format!("orchard-{number}")),
        series: series.key.clone(),
        series_title: series.title.clone(),
        name: Name {
            kind: Kind::Volume,
            number: number.to_string(),
            title: String::new(),
        },
        is_novel: false,
        pages: 10,
        progress: Progress::default(),
        mark: None,
        left_here: None,
        series_read: None,
    });
    let details = Details {
        books: books.collect(),
        series,
        authors: Vec::new(),
        genres: Vec::new(),
        summary: String::new(),
        flow: None,
    };
    let keys: Vec<Key> = details.books.iter().map(|book| book.key.clone()).collect();
    open_copies(kept)?.want(&details, &keys)?;
    Ok(keys)
}

#[test]
fn the_downloads_are_paused_moved_and_taken_away() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let keys = downloads_to_come(&kept)?;
    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap((469, 1540))?;
    // The button of the downloads, then the choice of those that are to come.
    run.wait_for((414, 1518), 0)?;
    run.tap((1134, 168))?;
    run.wait_for((75, 400), 0)?;

    // The last of the three, whose button is then that of a pause, goes up.
    run.tap((1134, 996))?;
    run.wait_for((1134, 996), 0)?;
    run.tap((1030, 996))?;
    run.wait_for((1134, 860), 0)?;
    // The card of the one that is now the last, and its last line.
    run.tap((400, 996))?;
    run.wait_for((618, 714), 187)?;
    run.tap((618, 1024))?;
    run.wait_for((1134, 996), 255)?;
    run.quit()?;

    let copies = open_copies(&kept)?;
    assert_eq!(copies.copied().queue, [keys[0].clone(), keys[2].clone()]);
    assert!(matches!(copies.states()[&keys[2]], Copy::Paused(..)));
    Ok(())
}

#[test]
fn the_reader_decides_what_opens_at_start_and_uninstalls() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let books = place.path().join("books");
    fs::create_dir_all(&books)?;
    let package = Package {
        file: |_| String::new(),
        key: &[],
        root: "",
        parts: &[],
        copied: place.path().join("copied"),
        fetched: place.path().join("fetched"),
    };
    let run = Run::of_package(&place.path().join("kept"), &books, Some(package));
    let opens = || run.opens_at_start.load(Ordering::Relaxed);
    let system = (1134, 1138);
    // Black on the switch only when it is on.
    let switch = (1122, 578);
    let (turn_on, uninstall) = ((392, 984), (1060, 810));

    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap(system)?;
    let back = (57, 170);
    run.wait_for(back, 0)?;
    run.tap(switch)?;
    run.wait_for(turn_on, 0)?;
    assert!(!opens());
    run.tap(turn_on)?;
    run.wait_for(switch, 0)?;
    assert!(opens());
    run.tap(switch)?;
    run.wait_for(switch, 255)?;
    assert!(!opens());

    run.tap(uninstall)?;
    let agree = (392, 958);
    run.wait_for(agree, 0)?;
    run.tap(agree)?;
    assert_eq!(run.end()?, End::Removed);
    Ok(())
}

#[test]
fn the_reader_names_the_device_or_gives_it_up() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    link(&kept, NOBODY)?;
    let file = kept.join("servers.json");
    let mut servers: serde_json::Value = serde_json::from_slice(&fs::read(&file)?)?;
    servers[0]["account"]["other"] = "http://100.64.0.2".into();
    fs::write(&file, servers.to_string())?;

    let run = Run::start(&kept, &books);
    run.wait_for((117, 1518), 0)?;
    run.tap(SETTINGS)?;
    run.wait_for(ON_SETTINGS, 0)?;
    run.tap((1134, 578))?;
    let (link, server) = ((179, 613), (1134, 460));
    run.wait_for(link, 0)?;
    run.tap(server)?;
    let sign_out = (57, 1322);
    run.wait_for(sign_out, 0)?;
    let (keyboard, cancel, done) = ((118, 1430), (190, 170), (1034, 1562));
    // The button above it asks for the name of the server, and only that.
    run.tap((1066, 982))?;
    run.wait_for(keyboard, 0)?;
    run.tap(cancel)?;
    run.wait_for(link, 0)?;
    run.tap(server)?;
    run.wait_for(sign_out, 0)?;
    let rename = (1066, 1146);
    run.tap(rename)?;
    run.wait_for(keyboard, 0)?;
    run.tap(cancel)?;
    run.wait_for(sign_out, 0)?;
    run.tap(rename)?;
    run.wait_for(keyboard, 0)?;
    run.tap(done)?;
    run.wait_for(sign_out, 0)?;
    run.quit()?;
    let kept: serde_json::Value = serde_json::from_slice(&fs::read(kept.join("options.json"))?)?;
    assert_eq!(kept["name"], "bathynomos-paper");
    Ok(())
}
