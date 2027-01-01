//! Plays files one after the other, on a thread of its own, whatever is on the screen.

use std::io::{self, Write};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use bathynomos_sound::{Decoder, Error, Leave, Source};
use tracing::warn;

/// What the device had taken when it stopped was not all heard.
const UNHEARD: Duration = Duration::from_secs(1);

/// Ends a sound at once, from another thread than the one that gives it: a device may
/// take nothing any more, and tell nothing.
pub type Stop = Box<dyn FnOnce() + Send>;

/// Where the sound of the device goes.
pub trait Output: Send + Sync {
    /// Takes samples of 16 bits for the left ear and the right one in turn, the lowest
    /// byte first, this many of each in a second. It takes them as they are heard, and
    /// falls silent once it is dropped. Once it is stopped, it takes nothing.
    fn open(&self, rate: u32) -> io::Result<(Box<dyn Write + Send>, Stop)>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Paused,
    Playing,
    /// The last file came to its end.
    Over,
    /// A file is damaged, or is not one of sound.
    Unreadable,
    /// Nothing here decodes the sound of a file.
    Unsupported,
    /// The server that has a file does not give it.
    Unanswered,
    /// The device plays no sound, or no more.
    Silent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Told {
    pub state: State,
    /// Its place among the files.
    pub file: usize,
    pub at: Duration,
}

/// Told each time the state or the file changes by itself.
pub type Tell = Box<dyn Fn() + Send>;

/// A sound that the device has.
struct Heard {
    /// Where it started.
    from: (usize, Duration),
    stop: Stop,
}

/// What the listener wants, and how far the thread is.
struct Wanted {
    told: Told,
    /// Changes with what they want: what was done for another is not to be told.
    turn: u64,
    heard: Option<Heard>,
    /// For what is read in this turn.
    leave: Leave,
    loud: f64,
    has_left: bool,
}

struct Shared {
    wanted: Mutex<Wanted>,
    changed: Condvar,
}

impl Shared {
    fn look(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has the thread leave what it is at for what is wanted from now on.
    fn change(&self, change: impl FnOnce(&mut Wanted)) {
        let mut wanted = self.look();
        change(&mut wanted);
        wanted.turn += 1;
        std::mem::take(&mut wanted.leave).leave();
        let heard = wanted.heard.take();
        drop(wanted);
        self.changed.notify_one();
        if let Some(heard) = heard {
            (heard.stop)();
        }
    }
}

/// Plays until it is dropped.
pub struct Player {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Player {
    fn drop(&mut self) {
        self.shared.change(|wanted| wanted.has_left = true);
    }
}

impl Player {
    /// At this place of this one of the `files`, without a sound until [`Self::play`].
    pub fn new(
        files: Vec<Arc<dyn Source>>,
        (file, at): (usize, Duration),
        output: Arc<dyn Output>,
        tell: Tell,
    ) -> io::Result<Self> {
        let wanted = Wanted {
            told: Told {
                state: State::Paused,
                file,
                at,
            },
            turn: 0,
            heard: None,
            leave: Leave::default(),
            loud: 1.0,
            has_left: false,
        };
        let shared = Arc::new(Shared {
            wanted: Mutex::new(wanted),
            changed: Condvar::new(),
        });
        let playing = Playing {
            files,
            output,
            tell,
            shared: Arc::clone(&shared),
            turn: 0,
            leave: Leave::default(),
            decoder: None,
            sound: None,
            bytes: Vec::new(),
        };
        let thread = thread::Builder::new()
            .name("player".to_owned())
            .spawn(move || playing.run())?;
        Ok(Self {
            shared,
            thread: Some(thread),
        })
    }

    pub fn told(&self) -> Told {
        self.shared.look().told
    }

    pub fn play(&self) {
        if self.told().state == State::Playing {
            return;
        }
        self.shared.change(|wanted| {
            if wanted.told.state == State::Over {
                (wanted.told.file, wanted.told.at) = (0, Duration::ZERO);
            }
            wanted.told.state = State::Playing;
        });
    }

    pub fn pause(&self) {
        if self.told().state != State::Playing {
            return;
        }
        self.shared.change(|wanted| {
            let told = &mut wanted.told;
            if let Some(heard) = &wanted.heard {
                let (file, from) = heard.from;
                let least = if file == told.file {
                    from
                } else {
                    Duration::ZERO
                };
                told.at = told.at.saturating_sub(UNHEARD).max(least);
            }
            (told.state, wanted.loud) = (State::Paused, 1.0);
        });
    }

    /// Goes to this place of this file, and on as it was.
    pub fn go(&self, file: usize, at: Duration) {
        self.shared.change(|wanted| {
            let state = match wanted.told.state {
                State::Playing => State::Playing,
                _ => State::Paused,
            };
            wanted.told = Told { state, file, at };
        });
    }

    /// How loud it is until it stops, from 0 to 1.
    pub fn fade(&self, loud: f64) {
        self.shared.look().loud = loud;
    }

    /// Waits for the device to be silent.
    pub fn end(mut self) {
        self.shared.change(|wanted| wanted.has_left = true);
        if let Some(thread) = self.thread.take() {
            // One that failed is silent too.
            thread.join().ok();
        }
    }
}

/// What keeps a file from being played.
fn trouble(error: &Error) -> State {
    match error {
        Error::Io(error) if error.kind() == io::ErrorKind::NotConnected => State::Unanswered,
        Error::Unsupported => State::Unsupported,
        Error::Io(_) | Error::Unreadable(_) => State::Unreadable,
    }
}

struct Playing {
    files: Vec<Arc<dyn Source>>,
    output: Arc<dyn Output>,
    tell: Tell,
    shared: Arc<Shared>,
    /// That of what is done now, and what ends it.
    turn: u64,
    leave: Leave,
    /// That of the file that is told, once it was needed.
    decoder: Option<Decoder>,
    /// With how many samples it takes in a second.
    sound: Option<(u32, Box<dyn Write + Send>)>,
    bytes: Vec<u8>,
}

impl Playing {
    fn run(mut self) {
        loop {
            let wanted = self.shared.look();
            let (told, loud, turn) = (wanted.told, wanted.loud, wanted.turn);
            if wanted.has_left {
                return;
            }
            self.leave = wanted.leave.clone();
            drop(wanted);
            if turn != self.turn {
                (self.turn, self.decoder, self.sound) = (turn, None, None);
            }
            if told.state == State::Playing {
                self.go_on(told, loud);
                continue;
            }
            let is_same = |wanted: &mut Wanted| wanted.turn == turn;
            let wanted = self.shared.changed.wait_while(self.shared.look(), is_same);
            drop(wanted);
        }
    }

    /// Tells where it is, unless the listener went elsewhere meanwhile.
    fn change(&self, told: Told) {
        let mut wanted = self.shared.look();
        if wanted.turn != self.turn {
            return;
        }
        let before = wanted.told;
        wanted.told = told;
        drop(wanted);
        if (before.state, before.file) != (told.state, told.file) {
            (self.tell)();
        }
    }

    fn stop(&mut self, state: State, now: Told) {
        (self.decoder, self.sound) = (None, None);
        let mut wanted = self.shared.look();
        if wanted.turn == self.turn {
            (wanted.heard, wanted.loud) = (None, 1.0);
        }
        drop(wanted);
        self.change(Told { state, ..now });
    }

    /// Plays a packet more.
    fn go_on(&mut self, now: Told, loud: f64) {
        let Some(file) = self.files.get(now.file) else {
            return self.stop(State::Over, now);
        };
        if self.decoder.is_none() {
            let opened =
                Decoder::of(Arc::clone(file), self.leave.clone()).and_then(|mut decoder| {
                    if !now.at.is_zero() {
                        decoder.seek(now.at)?;
                    }
                    Ok(decoder)
                });
            match opened {
                Ok(decoder) => self.decoder = Some(decoder),
                Err(error) => {
                    warn!(%error, "a file cannot be played");
                    return self.stop(trouble(&error), now);
                }
            }
        }
        let Some(decoder) = &mut self.decoder else {
            return;
        };
        let rate = decoder.rate();
        self.bytes.clear();
        match decoder.next_samples() {
            Ok(Some(samples)) => {
                let samples = samples.iter().flatten();
                let samples = samples.map(|&it| (f64::from(it) * loud) as i16);
                self.bytes.extend(samples.flat_map(i16::to_le_bytes));
            }
            Ok(None) => {
                self.decoder = None;
                if now.file + 1 == self.files.len() {
                    // Silence takes the place of the last words in what the device holds.
                    let silence = UNHEARD.as_secs() as usize * rate as usize * 4;
                    self.bytes.resize(silence, 0);
                    self.give(rate, now).ok();
                    return self.stop(State::Over, now);
                }
                return self.change(Told {
                    file: now.file + 1,
                    at: Duration::ZERO,
                    ..now
                });
            }
            Err(error) => {
                warn!(%error, "a file cannot be played to its end");
                return self.stop(trouble(&error), now);
            }
        }
        let at = decoder.at();
        if let Err(error) = self.give(rate, now) {
            // It fails too when it is stopped, for something else that is wanted.
            if self.shared.look().turn == self.turn {
                warn!(%error, "the device plays no sound");
            }
            return self.stop(State::Silent, now);
        }
        self.change(Told { at, ..now });
    }

    fn give(&mut self, rate: u32, now: Told) -> io::Result<()> {
        if self.sound.as_ref().is_none_or(|(its, _)| *its != rate) {
            self.sound = None;
            // A long search may have come before.
            if self.shared.look().turn != self.turn {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let (sound, stop) = self.output.open(rate)?;
            let mut wanted = self.shared.look();
            if wanted.turn != self.turn {
                return Err(io::ErrorKind::Interrupted.into());
            }
            let from = (now.file, now.at);
            wanted.heard = Some(Heard { from, stop });
            self.sound = Some((rate, sound));
        }
        match &mut self.sound {
            Some((_, sound)) => sound.write_all(&self.bytes),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc::{self, Receiver, SyncSender, sync_channel};

    use super::*;

    const RATE: u32 = 8_000;
    const PATIENCE: Duration = Duration::from_secs(10);

    /// Takes what is played as the test asks for it.
    struct Ear(SyncSender<Option<Vec<u8>>>);

    struct Sound(SyncSender<Option<Vec<u8>>>);

    impl Output for Ear {
        fn open(&self, rate: u32) -> io::Result<(Box<dyn Write + Send>, Stop)> {
            assert_eq!(rate, RATE);
            Ok((Box::new(Sound(self.0.clone())), Box::new(|| {})))
        }
    }

    impl Write for Sound {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            let gone = |_| io::Error::from(io::ErrorKind::BrokenPipe);
            self.0.send(Some(bytes.to_vec())).map_err(gone)?;
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl Drop for Sound {
        fn drop(&mut self) {
            self.0.send(None).ok();
        }
    }

    /// Seconds of sound where each sample is `level`.
    pub fn file(directory: &Path, level: i16, seconds: u32) -> io::Result<PathBuf> {
        let size = seconds * RATE * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + size).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        bytes.extend([RATE, RATE * 2].map(u32::to_le_bytes).concat());
        bytes.extend(b"\x02\0\x10\0data");
        bytes.extend(size.to_le_bytes());
        bytes.extend(level.to_le_bytes().repeat(size as usize / 2));
        let path = directory.join(format!("{level}.wav"));
        fs::write(&path, bytes)?;
        Ok(path)
    }

    struct Listener {
        player: Player,
        heard: Receiver<Option<Vec<u8>>>,
        /// Each time that it changes by itself.
        told: Receiver<()>,
        _directory: tempfile::TempDir,
    }

    fn listen(from: (usize, Duration)) -> Result<Listener, Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let files = [(1, 10), (2, 5)].map(|(level, lasts)| file(directory.path(), level, lasts));
        let files = files
            .into_iter()
            .map(|it| Ok(Arc::new(it?) as Arc<dyn Source>));
        let files = files.collect::<io::Result<_>>()?;
        let (send, heard) = sync_channel(0);
        let (tell, told) = mpsc::channel();
        let tell = Box::new(move || {
            tell.send(()).ok();
        });
        Ok(Listener {
            player: Player::new(files, from, Arc::new(Ear(send)), tell)?,
            heard,
            told,
            _directory: directory,
        })
    }

    /// How many seconds of each level come until the sound is closed.
    fn rest(heard: &Receiver<Option<Vec<u8>>>) -> Result<[f64; 3], mpsc::RecvTimeoutError> {
        let mut seconds = [0.0; 3];
        while let Some(bytes) = heard.recv_timeout(PATIENCE)? {
            for sample in bytes.as_chunks::<4>().0 {
                assert_eq!(sample[..2], sample[2..]);
                seconds[usize::from(sample[0])] += 1.0 / f64::from(RATE);
            }
        }
        Ok(seconds.map(|it: f64| (it * 100.0).round() / 100.0))
    }

    #[test]
    fn files_are_played_one_after_the_other_to_the_end() -> Result<(), Box<dyn std::error::Error>> {
        let it = listen((0, Duration::from_secs(8)))?;
        it.player.play();
        // The silence is for the last words to be heard.
        assert_eq!(rest(&it.heard)?, [1.0, 2.0, 5.0]);
        for _ in 0..2 {
            it.told.recv_timeout(PATIENCE)?;
        }
        let told = it.player.told();
        assert_eq!(
            (told.state, told.file, told.at.as_secs()),
            (State::Over, 1, 5)
        );
        // Once more, from the start.
        it.player.play();
        assert_eq!(rest(&it.heard)?, [1.0, 10.0, 5.0]);
        Ok(())
    }

    #[test]
    fn a_pause_goes_on_from_a_little_before() -> Result<(), Box<dyn std::error::Error>> {
        let it = listen((0, Duration::ZERO))?;
        it.player.play();
        let mut taken = 0;
        while taken < 4 * RATE as usize * 4 {
            taken += it
                .heard
                .recv_timeout(PATIENCE)?
                .map_or(0, |bytes| bytes.len());
        }
        it.player.pause();
        let told = it.player.told();
        assert_eq!(told.state, State::Paused);
        rest(&it.heard)?;
        // What the device took last may not be told yet.
        assert!((2.8..3.5).contains(&told.at.as_secs_f64()), "{told:?}");
        // What was done for another is not told.
        assert_eq!(it.player.told(), told);
        it.player.play();
        let [_, first, _] = rest(&it.heard)?;
        assert!((first + told.at.as_secs_f64() - 10.0).abs() < 0.02);
        Ok(())
    }

    #[test]
    fn it_goes_elsewhere_as_it_was() -> Result<(), Box<dyn std::error::Error>> {
        let it = listen((0, Duration::ZERO))?;
        it.player.go(1, Duration::from_secs(1));
        let told = it.player.told();
        assert_eq!((told.state, told.file), (State::Paused, 1));
        it.player.play();
        assert!(it.heard.recv_timeout(PATIENCE)?.is_some());
        it.player.go(1, Duration::from_secs(4));
        rest(&it.heard)?;
        assert_eq!(rest(&it.heard)?, [1.0, 0.0, 1.0]);
        Ok(())
    }

    #[test]
    fn what_cannot_be_played_is_told() -> Result<(), Box<dyn std::error::Error>> {
        let it = listen((0, Duration::ZERO))?;
        fs::write(it._directory.path().join("1.wav"), "nothing")?;
        it.player.play();
        it.told.recv_timeout(PATIENCE)?;
        assert_eq!(it.player.told().state, State::Unreadable);
        drop(it.heard);
        it.player.go(1, Duration::ZERO);
        it.player.play();
        it.told.recv_timeout(PATIENCE)?;
        assert_eq!(it.player.told().state, State::Silent);
        Ok(())
    }

    /// Takes nothing, and only tells once it is stopped.
    pub struct Stuck(pub SyncSender<()>);

    struct Waits(Receiver<()>, SyncSender<()>);

    impl Output for Stuck {
        fn open(&self, _: u32) -> io::Result<(Box<dyn Write + Send>, Stop)> {
            let (stop, stopped) = mpsc::channel();
            let sound = Waits(stopped, self.0.clone());
            Ok((Box::new(sound), Box::new(move || drop(stop))))
        }
    }

    impl Write for Waits {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            self.1.send(()).ok();
            self.0.recv().ok();
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Gives nothing until it is left.
    struct Mute(SyncSender<()>);

    impl Source for Mute {
        fn open(&self, leave: &Leave) -> io::Result<Box<dyn bathynomos_sound::Stream>> {
            self.0.send(()).ok();
            while !leave.is_asked() {
                thread::sleep(Duration::from_millis(1));
            }
            Err(io::ErrorKind::NotConnected.into())
        }

        fn extension(&self) -> Option<&str> {
            None
        }
    }

    #[test]
    fn a_server_that_gives_nothing_is_left() -> Result<(), Box<dyn std::error::Error>> {
        let (send, asked) = sync_channel(0);
        let files: Vec<Arc<dyn Source>> = vec![Arc::new(Mute(send))];
        let output = Arc::new(Ear(sync_channel(0).0));
        let player = Player::new(files, (0, Duration::ZERO), output, Box::new(|| {}))?;
        player.play();
        asked.recv_timeout(PATIENCE)?;
        player.pause();
        assert_eq!(player.told().state, State::Paused);
        player.play();
        asked.recv_timeout(PATIENCE)?;
        player.end();
        Ok(())
    }

    #[test]
    fn a_device_that_takes_nothing_is_left() -> Result<(), Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let files: Vec<Arc<dyn Source>> = vec![Arc::new(file(directory.path(), 1, 10)?)];
        let (send, gives) = sync_channel(0);
        let start = (0, Duration::from_secs(4));
        let player = Player::new(files, start, Arc::new(Stuck(send)), Box::new(|| {}))?;
        for _ in 0..2 {
            player.play();
            gives.recv_timeout(PATIENCE)?;
            player.pause();
            // Nothing of it was heard.
            let (state, at) = (State::Paused, start.1);
            assert_eq!(player.told(), Told { state, file: 0, at });
        }
        player.play();
        gives.recv_timeout(PATIENCE)?;
        player.end();
        Ok(())
    }
}
