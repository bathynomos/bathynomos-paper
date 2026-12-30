//! A finger goes through the application, on a screen that is only in memory.

use std::fs::{self, File};
use std::io::{self, BufRead as _, BufReader, Cursor, Read as _, Write};
use std::net::{Ipv4Addr, TcpListener};
use std::path::Path;
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use anyhow::anyhow;
use bathynomos_ink::canvas::{Canvas, Rect, Shade, WHITE};
use bathynomos_ink::touch::{Phase, Touch};
use bathynomos_kit::servers::Account as _;
use bathynomos_paper::app::{self, App, Happening};
use bathynomos_paper::clock::Told;
use bathynomos_paper::device::{Device, Event, Found, Light, Network, Refresh, Status, Wifi};
use bathynomos_paper::words::Language;
use bathynomos_reader_core::copies::{Copies, Copy, Store};
use bathynomos_reader_core::naming::{Kind, Name};
use bathynomos_reader_core::server::Account;
use bathynomos_reader_core::shelf::{Book, Details, Key, Progress, Series, ShelfId};
use image::{ImageFormat, Luma, Pixel};
use jiff::Timestamp;
use zip::write::SimpleFileOptions;

const SCREEN: (u16, u16) = (1236, 1648);
const MIDDLE: (i32, i32) = (618, 1000);
/// The first that is linked.
const SERVER: ShelfId = 1;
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
    has_answered: Arc<AtomicBool>,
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
            battery: Some(80),
            is_charging: false,
            network: Network::Away,
            network_name: None,
            wifi: Wifi {
                found: vec![network("Harbour", true), network("Lantern", false)],
                ..Wifi::default()
            },
        }
    }

    fn light(&self) -> Light {
        Light {
            brightness: 0,
            warmth: Some(0),
        }
    }

    fn most_light(&self) -> u8 {
        24
    }

    fn look(&mut self) {}

    fn set_light(&mut self, _: Light) {}

    fn set_airplane(&mut self, _: bool) {}

    fn set_wifi(&mut self, _: bool) {}

    fn search_networks(&mut self) {}

    fn join_network(&mut self, name: &str, password: Option<&str>) {
        let joined = (name.to_owned(), password.map(str::to_owned));
        self.joined.send(joined).ok();
    }

    fn forget_network(&mut self, _: &str) {}

    fn set_time(&mut self, _: Timestamp) {}

    fn sleep(&mut self) {}

    fn has_answered(&mut self) {
        self.has_answered.store(true, Ordering::Relaxed);
    }

    fn stay_awake(&mut self) {}

    fn put_off_stop(&mut self, _: Duration) {}
}

struct Run {
    happen: Sender<Happening>,
    screens: Receiver<(Canvas, Refresh)>,
    joined: Receiver<Joined>,
    has_answered: Arc<AtomicBool>,
    app: JoinHandle<anyhow::Result<()>>,
}

impl Run {
    fn start(kept: &Path, books: &Path) -> Self {
        let (happen, happenings) = mpsc::channel();
        let (show, screens) = mpsc::channel();
        let (join, joined) = mpsc::channel();
        let (kept, books) = (kept.to_owned(), vec![books.to_owned()]);
        let tell = happen.clone();
        let has_answered = Arc::new(AtomicBool::new(false));
        let screen = Screen {
            show,
            joined: join,
            has_answered: Arc::clone(&has_answered),
        };
        let app = thread::spawn(move || {
            let opened = app::open(&kept, None, None, "en", &tell)?;
            let words = Language::English.words();
            App::start(screen, words, opened, books, &tell)?.run(&happenings)?;
            Ok(())
        });
        Self {
            happen,
            screens,
            joined,
            has_answered,
            app,
        }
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
    fn wait_for(&self, (x, y): (i32, i32), shade: Shade) -> anyhow::Result<Refresh> {
        let at = y as usize * usize::from(SCREEN.0) + x as usize;
        loop {
            let (screen, refresh) = self.screens.recv_timeout(PATIENCE)?;
            if screen.pixels()[at].abs_diff(shade) < 4 {
                return Ok(refresh);
            }
        }
    }

    fn quit(self) -> anyhow::Result<()> {
        self.happen.send(Happening::Device(Event::Quit))?;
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

    // Asleep, it shows the cover of the book, and no finger is for it.
    let is_lent = false;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    run.tap(right)?;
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
    run.quit()?;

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
    run.wait_for((167, 1518), 0)?;
    let is_lent = false;
    run.happen
        .send(Happening::Device(Event::Asleep { is_lent }))?;
    assert_eq!(run.wait_for(MIDDLE, 51)?, Refresh::Clean);
    run.quit()
}

#[test]
fn a_book_that_a_computer_brings_is_there_at_once() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    run.wait_for(MIDDLE, 255)?;
    // The library is there before any book.
    run.tap((618, 1540))?;
    run.wait_for((563, 1518), 0)?;
    comic(&books.join("Harbour T01.cbz"), &[51, 102])?;
    run.happen.send(Happening::Device(Event::Copying))?;
    run.happen.send(Happening::Device(Event::Books))?;
    run.wait_for((1144, 380), 51)?;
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
    run.wait_for((167, 1518), 0)?;
    run.tap((618, 1540))?;
    // The cover of the second series, at the end of the line of their author.
    run.wait_for((1144, 380), 153)?;
    run.tap((300, 380))?;
    let harbour = (180, 580);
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
    run.wait_for((167, 1518), 0)?;
    run.tap((1014, 1540))?;
    run.wait_for((959, 1518), 0)?;
    run.tap((1110, 1010))?;
    let switch = (1124, 438);
    run.wait_for(switch, 255)?;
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
    let (first, button) = ((1144, 380), (775, 170));
    // The home screen is there, under its tab.
    run.wait_for((167, 1518), 0)?;
    run.tap((618, 1540))?;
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
    let wifi = (775, 170);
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
    run.tap((618, 1540))?;
    run.wait_for((1144, 380), 51)?;
    run.tap((300, 380))?;
    run.wait_for(read, 0)?;
    run.tap(read)?;
    run.wait_for((618, 1300), 51)?;
    run.tap(MIDDLE)?;
    run.wait_for(wifi, 0)?;
    run.tap((190, 170))?;
    run.wait_for((167, 1518), 0)?;
    run.quit()
}

#[test]
fn a_network_is_joined_with_what_is_typed() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let run = Run::start(&kept, &books);
    run.wait_for((167, 1518), 0)?;
    run.tap((1014, 1540))?;
    run.wait_for((959, 1518), 0)?;
    run.tap((1086, 518))?;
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
fn the_time_zone_is_asked_once() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    let told = || Happening::Time(Some(Told::new(Timestamp::now())));
    // In the black of the answer that leads to the cities.
    let (choose, not_now) = ((418, 932), (260, 932));
    let run = Run::start(&kept, &books);
    let home = (167, 1518);
    run.wait_for(home, 0)?;
    // Not under the panel, but once it is closed.
    let button = (775, 170);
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

fn account() -> serde_json::Value {
    serde_json::json!({
        "kind": "komga",
        "address": "http://127.0.0.1:1",
        "name": "reader",
        "key": "none",
    })
}

/// A Komga without books, for as long as the test runs. Gives its port.
fn empty_server() -> io::Result<u16> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
    let port = listener.local_addr()?.port();
    thread::spawn(move || -> io::Result<()> {
        loop {
            let (mut stream, _) = listener.accept()?;
            let mut request = BufReader::new(&stream);
            let (mut asked, mut length) = (String::new(), 0);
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
            }
            // One that is not read would cut the answer.
            io::copy(&mut request.take(length), &mut io::sink())?;
            let answer = match asked.split(' ').nth(1) {
                Some("/api/v1/claim") => r#"{"isClaimed":true}"#,
                Some(path) if path.starts_with("/api/v1/libraries") => "[]",
                _ => r#"{"content":[],"last":true}"#,
            };
            let length = answer.len();
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{answer}"
            )?;
        }
    });
    Ok(port)
}

#[test]
fn a_server_is_given_an_address_away_from_home() -> anyhow::Result<()> {
    let place = tempfile::tempdir()?;
    let (kept, books) = (place.path().join("kept"), place.path().join("books"));
    fs::create_dir_all(&books)?;
    fs::create_dir_all(&kept)?;
    let servers = kept.join("servers.json");
    let linked = serde_json::json!([{ "name": null, "account": account() }]);
    fs::write(&servers, linked.to_string())?;
    let address = format!("127.0.0.1:{}", empty_server()?);

    let run = Run::start(&kept, &books);
    run.wait_for((167, 1518), 0)?;
    run.tap((1014, 1540))?;
    run.wait_for((959, 1518), 0)?;
    run.tap((1134, 310))?;
    // The button below the servers, the last one of a server, then the keyboard.
    let link = (179, 613);
    run.wait_for(link, 0)?;
    run.tap((1134, 460))?;
    run.wait_for((233, 1246), 0)?;
    run.tap((1100, 676))?;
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
    fs::create_dir_all(kept)?;
    let servers = serde_json::json!([{ "name": null, "account": account() }]);
    fs::write(kept.join("servers.json"), servers.to_string())?;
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
    run.wait_for((167, 1518), 0)?;
    run.tap((618, 1540))?;
    // The button of the downloads, then the choice of those that are to come.
    run.wait_for((563, 1518), 0)?;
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
