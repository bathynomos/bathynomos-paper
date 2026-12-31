//! The audiobook that is listened to: where the listener is in it, and when it stops by
//! itself.

use std::io;
use std::sync::Arc;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

use bathynomos_audio_core::book::{Chapter, Place};
use bathynomos_audio_core::timer::{Heard, Step, Timer, Until};
use jiff::Timestamp;

use super::Audiobook;
use crate::app::Happening;
use crate::player::{Output, Player, State, Told};

/// The previous chapter is that one only near the start of a chapter, which is played
/// again from further.
const START: Duration = Duration::from_secs(5);

pub struct Listening {
    pub book: Arc<Audiobook>,
    player: Player,
    timer: Option<Timer>,
    /// The volume is in the place of the bar of the chapter.
    pub is_volume_open: bool,
}

impl Listening {
    /// Ready to go on from where the listener was, if they have been in it.
    pub fn new(
        book: Arc<Audiobook>,
        place: Option<&Place>,
        output: Arc<dyn Output>,
        happen: Sender<Happening>,
    ) -> io::Result<Self> {
        let start = place.map_or((0, Duration::ZERO), |place| book.book.resume(place));
        let tell = Box::new(move || {
            // The application may have ended.
            happen.send(Happening::Audio).ok();
        });
        let player = Player::new(book.files.clone(), start, output, tell)?;
        Ok(Self {
            book,
            player,
            timer: None,
            is_volume_open: false,
        })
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

    pub fn play(&self) {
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
        self.book.book.chapter_at(told.file, told.at).unwrap_or(0)
    }

    fn current(&self) -> Option<&Chapter> {
        self.book.book.chapters().get(self.chapter())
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
        if let Some(it) = self.book.book.chapters().get(chapter) {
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

    /// Goes so far in the chapter, from 0 to 1.
    pub fn go_in_chapter(&mut self, share: f64) {
        if let Some(it) = self.current() {
            // Its very end is the next one.
            let most = it.length.saturating_sub(Duration::from_secs(1));
            let to = it.start + it.length.mul_f64(share.clamp(0.0, 1.0)).min(most);
            self.go(it.file, to);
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

    /// What is kept of where the listener is.
    pub fn place(&self) -> Option<Place> {
        let told = self.told();
        let mut place = self.book.book.place(told.file, told.at, Timestamp::now())?;
        place.is_finished |= told.state == State::Over;
        Some(place)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use bathynomos_audio_core::book::{Book, File};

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
        let book = Audiobook {
            id: "storm".to_owned(),
            title: "Storm".to_owned(),
            author: String::new(),
            added: 0,
            book: Book::new(told.collect()),
            files,
        };
        let (sound, _) = mpsc::sync_channel(0);
        let (happen, _) = mpsc::channel();
        Listening::new(Arc::new(book), None, Arc::new(Stuck(sound)), happen)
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
}
