//! What is listened to, an audiobook or songs: where the listener is in it, and when it
//! stops by itself.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use bathynomos_audio_core::book::{Book, Chapter, Place};
use bathynomos_audio_core::timer::{Heard, Step, Timer, Until};
use bathynomos_sound::Source;
use jiff::Timestamp;

use super::servers::Reach;
use super::{Kind, Record, Sound};
use crate::app::Happening;
use crate::player::{Output, Player, State, Told};

/// The previous chapter is that one only near the start of a chapter, which is played
/// again from further.
const START: Duration = Duration::from_secs(5);
/// A book that goes on is still at its former place for this long: a later one, from
/// another device, may only be learnt meanwhile.
const HASTE: Duration = Duration::from_secs(30);

/// Now, for a place that replaces the one of that time: the clock of the device that told
/// it may be ahead.
pub fn now_after(before: Option<Timestamp>) -> Timestamp {
    let now = Timestamp::now();
    before.map_or(now, |it| now.max(it + Duration::from_millis(1)))
}

/// How far the buttons of headphones go in a book, in seconds.
const ON: f64 = 30.0;
const BACK: f64 = 15.0;

/// A file of a record.
pub type Song = (Arc<Record>, usize);

pub struct Listening {
    /// What is played, one after the other. Not empty.
    queue: Vec<Song>,
    /// The chapters of the audiobook, or the songs.
    pub book: Book,
    player: Player,
    timer: Option<Timer>,
    /// When the listener was at the last place that is known.
    since: Option<Timestamp>,
    /// When it last went on.
    resumed: Option<Instant>,
    /// It was heard since its place was kept.
    is_heard: bool,
    /// The listener chose another place since then.
    is_moved: bool,
    /// The volume is in the place of the bar of the chapter.
    pub is_volume_open: bool,
}

impl Listening {
    /// Ready to play them from this place of this one, where the listener was at the time
    /// that `since` tells.
    pub fn new(
        queue: Vec<Song>,
        start: (usize, Duration),
        since: Option<Timestamp>,
        reach: &Reach,
        output: Arc<dyn Output>,
        happen: Sender<Happening>,
    ) -> io::Result<Self> {
        if queue.is_empty() {
            return Err(io::ErrorKind::NotFound.into());
        }
        let tell = Box::new(move || {
            // The application may have ended.
            happen.send(Happening::Audio).ok();
        });
        let files = queue.iter().map(|(it, at)| match &it.sounds[*at] {
            Sound::Here(file) => Arc::new(file.clone()) as Arc<dyn Source>,
            Sound::Far(song) => reach.source(&song.id),
        });
        let book = match &queue[0].0 {
            // All of it is played, and it knows what it lacks.
            record if record.kind == Kind::Audiobook => record.book.clone(),
            _ => {
                let songs = queue.iter().map(|(it, at)| it.book.files()[*at].clone());
                Book::new(songs.collect())
            }
        };
        let player = Player::new(files.collect(), start, output, tell)?;
        Ok(Self {
            queue,
            book,
            player,
            timer: None,
            since,
            resumed: None,
            is_heard: false,
            is_moved: false,
            is_volume_open: false,
        })
    }

    /// The record that is heard, and its file.
    pub fn now(&self) -> &Song {
        let last = self.queue.len() - 1;
        &self.queue[self.told().file.min(last)]
    }

    /// Those of all the queue that a server has.
    pub fn songs(&self) -> impl Iterator<Item = &bathynomos_audio_core::library::Song> {
        let sounds = self.queue.iter().filter_map(|(it, at)| it.sounds.get(*at));
        sounds.filter_map(|it| match it {
            Sound::Here(_) => None,
            Sound::Far(song) => Some(&**song),
        })
    }

    /// Whether these are what is played, in this order.
    pub fn is_queue(&self, queue: &[Song]) -> bool {
        // The same one is read again now and then.
        let same = |((a, at), (b, to)): (&Song, &Song)| at == to && (Arc::ptr_eq(a, b) || a == b);
        self.queue.len() == queue.len() && self.queue.iter().zip(queue).all(same)
    }

    pub fn is_of(&self, record: &Record) -> bool {
        let now = &self.now().0;
        (now.kind, &now.id) == (record.kind, &record.id)
    }

    /// Waits for the device to be silent.
    pub fn end(self) {
        self.player.end();
    }

    pub fn told(&self) -> Told {
        self.player.told()
    }

    pub fn is_playing(&self) -> bool {
        self.told().state == State::Playing
    }

    pub fn play(&mut self) {
        self.resumed = Some(Instant::now());
        self.is_heard = true;
        self.player.play();
    }

    pub fn pause(&mut self) {
        self.player.pause();
        if let Some(timer) = &mut self.timer {
            timer.rest();
        }
    }

    /// The place of the chapter that is heard, among those of the book.
    pub fn chapter(&self) -> usize {
        let told = self.told();
        self.book.chapter_at(told.file, told.at).unwrap_or(0)
    }

    fn current(&self) -> Option<&Chapter> {
        self.book.chapters().get(self.chapter())
    }

    /// How much of the chapter is heard, and its length.
    pub fn heard(&self) -> (Duration, Duration) {
        let at = self.told().at;
        self.current().map_or((at, at), |it| {
            let heard = at.saturating_sub(it.start);
            // The file may be longer than it was told to be.
            (heard, it.length.max(heard))
        })
    }

    pub fn go_to_chapter(&mut self, chapter: usize) {
        if let Some(it) = self.book.chapters().get(chapter) {
            self.is_moved = true;
            self.go(it.file, it.start);
        }
    }

    pub fn go_to_next(&mut self) {
        self.go_to_chapter(self.chapter() + 1);
    }

    pub fn go_to_previous(&mut self) {
        let (heard, _) = self.heard();
        let back = usize::from(heard < START);
        self.go_to_chapter(self.chapter().saturating_sub(back));
    }

    /// As the buttons of headphones do: the next song, or a little further in a book.
    pub fn go_on(&mut self) {
        self.skip(ON, Self::go_to_next);
    }

    pub fn go_back(&mut self) {
        self.skip(-BACK, Self::go_to_previous);
    }

    fn skip(&mut self, seconds: f64, go_elsewhere: impl FnOnce(&mut Self)) {
        if self.now().0.kind != Kind::Audiobook {
            return go_elsewhere(self);
        }
        let told = self.told();
        let (file, at) = self.book.away_from(told.file, told.at, seconds);
        self.is_moved = true;
        self.go(file, at);
    }

    /// Goes so far in the chapter, from 0 to 1.
    pub fn go_in_chapter(&mut self, share: f64) {
        if let Some(it) = self.current() {
            // Its very end is the next one.
            let most = it.length.saturating_sub(Duration::from_secs(1));
            let to = it.start + it.length.mul_f64(share.clamp(0.0, 1.0)).min(most);
            let file = it.file;
            self.is_moved = true;
            self.go(file, to);
        }
    }

    /// The listener was there at that time, on another device: the book goes on from it,
    /// but one that they finished stays where it is.
    pub fn follow(&mut self, place: &Place) {
        if !place.is_finished {
            let (file, at) = self.book.resume(place);
            self.go(file, at);
        }
        (self.since, self.resumed) = (Some(place.heard), Some(Instant::now()));
        self.is_heard = self.is_playing();
    }

    /// Whether a later place, from another device, is where it is to be.
    pub fn is_to_follow(&self) -> bool {
        !self.is_moved && (!self.is_playing() || self.is_resuming())
    }

    fn is_resuming(&self) -> bool {
        self.now().0.songs().next().is_some() && self.resumed.is_none_or(|it| it.elapsed() < HASTE)
    }

    /// Its place was kept with this time.
    pub fn is_kept(&mut self, heard: Timestamp) {
        self.since = Some(heard);
        self.is_moved = false;
        self.is_heard = self.is_playing();
    }

    /// The time that the place that is heard has.
    fn date(&self) -> Timestamp {
        if self.is_resuming() && !self.is_moved {
            // Whatever another device tells is later than what is not known.
            self.since.unwrap_or(Timestamp::UNIX_EPOCH)
        } else {
            now_after(self.since)
        }
    }

    fn go(&mut self, file: usize, at: Duration) {
        self.player.go(file, at);
        if let Some(timer) = &mut self.timer {
            timer.go_elsewhere();
        }
    }

    pub fn until(&self) -> Option<Until> {
        self.timer.as_ref().map(Timer::until)
    }

    pub fn stop_at(&mut self, until: Option<Until>) {
        self.timer = until.map(Timer::new);
        self.player.fade(1.0);
    }

    /// Before the timer stops the sound.
    pub fn left(&self) -> Option<Duration> {
        let timer = self.timer.as_ref()?;
        Some(timer.left().unwrap_or_else(|| self.left_of_chapter()))
    }

    fn left_of_chapter(&self) -> Duration {
        let (heard, length) = self.heard();
        length.saturating_sub(heard)
    }

    /// Has the timer follow what is heard.
    pub fn keep_time(&mut self, now: Instant) {
        if !self.is_playing() {
            // It may have ended by itself.
            if let Some(timer) = &mut self.timer {
                timer.rest();
            }
            return;
        }
        let heard = Heard {
            file: self.told().file,
            chapter: self.chapter(),
            left: self.left_of_chapter(),
        };
        match self.timer.as_mut().map(|it| it.hear(heard, now)) {
            Some(Step::GoesOn(loud)) => self.player.fade(loud),
            Some(Step::Stops) => {
                self.pause();
                self.timer = None;
            }
            None => {}
        }
    }

    /// What is to be kept of where the listener is, in an audiobook: nothing before
    /// they heard some of it, or went elsewhere in it.
    pub fn place(&self) -> Option<Place> {
        let has_changed = self.is_heard || self.is_moved;
        if self.now().0.kind != Kind::Audiobook || !has_changed {
            return None;
        }
        let told = self.told();
        let mut place = self.book.place(told.file, told.at, self.date())?;
        place.is_finished |= told.state == State::Over && self.book.ends_here();
        Some(place)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use bathynomos_audio_core::book::File;

    use super::*;
    use crate::player::tests::{Stuck, file};

    /// One of three files, whose sound stands where it was asked for.
    fn listen(directory: &tempfile::TempDir) -> io::Result<Listening> {
        let files = [1, 2, 3].map(|level| file(directory.path(), level, 100));
        let files = files.into_iter().collect::<io::Result<Vec<_>>>()?;
        let told = files.iter().map(|it| File {
            id: it.display().to_string(),
            title: String::new(),
            length: Duration::from_secs(100),
            marks: Vec::new(),
        });
        let book = Record {
            kind: Kind::Audiobook,
            id: "storm".to_owned(),
            title: "Storm".to_owned(),
            author: String::new(),
            added: 0,
            book: Book::new(told.collect()),
            sounds: files.into_iter().map(Sound::Here).collect(),
        };
        let (sound, _) = mpsc::sync_channel(0);
        let (happen, _) = mpsc::channel();
        let book = Arc::new(book);
        let queue = (0..3).map(|at| (Arc::clone(&book), at)).collect();
        let start = (0, Duration::ZERO);
        let reach = Reach::nowhere(directory.path());
        Listening::new(queue, start, None, &reach, Arc::new(Stuck(sound)), happen)
    }

    #[test]
    fn a_chapter_that_is_chosen_does_not_end_the_one_before() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut it = listen(&directory)?;
        let now = Instant::now();
        it.stop_at(Some(Until::Chapter));
        it.play();
        it.keep_time(now);
        it.go_to_next();
        it.keep_time(now);
        assert_eq!((it.chapter(), it.is_playing()), (1, true));
        it.pause();
        it.go_to_next();
        it.play();
        it.keep_time(now);
        assert_eq!((it.chapter(), it.is_playing()), (2, true));
        Ok(())
    }

    #[test]
    fn headphones_go_on_and_back_in_a_book() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut it = listen(&directory)?;
        for (is_on, file, at) in [
            (true, 0, 30),
            (true, 0, 60),
            (true, 0, 90),
            (true, 1, 20),
            (false, 1, 5),
            (false, 0, 90),
        ] {
            if is_on {
                it.go_on()
            } else {
                it.go_back()
            }
            let told = it.told();
            assert_eq!((told.file, told.at), (file, Duration::from_secs(at)));
        }
        Ok(())
    }

    #[test]
    fn a_pause_does_not_bring_the_end_of_the_timer_nearer() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut it = listen(&directory)?;
        it.stop_at(Some(Until::After(Duration::from_secs(60))));
        let start = Instant::now();
        it.play();
        it.keep_time(start);
        it.keep_time(start + Duration::from_secs(20));
        it.pause();
        it.play();
        it.keep_time(start + Duration::from_secs(500));
        assert_eq!(it.left(), Some(Duration::from_secs(40)));
        assert!(it.is_playing());
        it.keep_time(start + Duration::from_secs(540));
        assert!(!it.is_playing());
        Ok(())
    }

    #[test]
    fn a_place_is_kept_once_the_book_was_heard_or_moved() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let mut it = listen(&directory)?;
        assert_eq!(it.place(), None);
        it.play();
        let heard = it.place().map(|it| it.heard);
        it.pause();
        it.is_kept(heard.unwrap_or_default());
        assert_eq!(it.place(), None);
        it.go_to_next();
        assert!(it.place().is_some_and(|it| Some(it.heard) > heard));

        // They finished it on another device, whose clock is ahead.
        let mut place = it.place().ok_or(io::ErrorKind::NotFound)?;
        let ahead = Timestamp::now() + Duration::from_secs(600);
        (place.is_finished, place.heard) = (true, ahead);
        assert!(!it.is_to_follow());
        it.is_kept(place.heard);
        it.follow(&place);
        assert_eq!((it.chapter(), it.place()), (1, None));
        it.go_to_next();
        assert!(it.place().is_some_and(|it| it.heard > ahead));
        Ok(())
    }
}
