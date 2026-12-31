//! Plays files one after the other, on a thread of its own, whatever is on the screen.

use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use bathynomos_sound::Decoder;
use tracing::warn;

/// What the device had taken when it stopped was not all heard.
const UNHEARD: Duration = Duration::from_secs(1);

/// Where the sound of the device goes.
pub trait Output: Send + Sync {
    /// Takes samples of 16 bits for the left ear and the right one in turn, the lowest
    /// byte first, this many of each in a second. It takes them as they are heard, and
    /// falls silent once it is dropped.
    fn open(&self, rate: u32) -> io::Result<Box<dyn Write + Send>>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Paused,
    Playing,
    /// The last file came to its end.
    Over,
    /// A file cannot be read.
    Unreadable,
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

/// What is told of it each time the state or the file changes.
pub type Tell = Box<dyn Fn(Told) + Send>;

enum Order {
    Play,
    Pause,
    Go(usize, Duration),
    Loud(f64),
}

/// Plays until it is dropped.
pub struct Player {
    orders: Sender<Order>,
    told: Arc<Mutex<Told>>,
}

impl Player {
    /// At this place of this one of the `files`, without a sound until [`Self::play`].
    pub fn new(
        files: Vec<PathBuf>,
        (file, at): (usize, Duration),
        output: Arc<dyn Output>,
        tell: Tell,
    ) -> io::Result<Self> {
        let told = Told {
            state: State::Paused,
            file,
            at,
        };
        let told = Arc::new(Mutex::new(told));
        let (orders, receive) = mpsc::channel();
        let playing = Playing {
            files,
            output,
            tell,
            told: Arc::clone(&told),
            decoder: None,
            sound: None,
            bytes: Vec::new(),
            loud: 1.0,
        };
        thread::Builder::new()
            .name("player".to_owned())
            .spawn(move || playing.run(&receive))?;
        Ok(Self { orders, told })
    }

    pub fn told(&self) -> Told {
        *self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn play(&self) {
        self.order(Order::Play);
    }

    pub fn pause(&self) {
        self.order(Order::Pause);
    }

    /// Goes to this place of this file, and on as it was.
    pub fn go(&self, file: usize, at: Duration) {
        self.order(Order::Go(file, at));
    }

    /// How loud it is until it stops, from 0 to 1.
    pub fn fade(&self, loud: f64) {
        self.order(Order::Loud(loud));
    }

    fn order(&self, order: Order) {
        // The thread ends after this only.
        self.orders.send(order).ok();
    }
}

struct Playing {
    files: Vec<PathBuf>,
    output: Arc<dyn Output>,
    tell: Tell,
    told: Arc<Mutex<Told>>,
    /// That of the file that is told, once it was needed.
    decoder: Option<Decoder>,
    /// With how many samples it takes in a second.
    sound: Option<(u32, Box<dyn Write + Send>)>,
    bytes: Vec<u8>,
    loud: f64,
}

impl Playing {
    fn run(mut self, orders: &Receiver<Order>) {
        loop {
            let order = if self.now().state == State::Playing {
                match orders.try_recv() {
                    Ok(order) => Some(order),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => return,
                }
            } else {
                match orders.recv() {
                    Ok(order) => Some(order),
                    Err(_) => return,
                }
            };
            match order {
                Some(order) => self.obey(order),
                None => self.go_on(),
            }
        }
    }

    fn now(&self) -> Told {
        *self.told.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&mut self, told: Told) {
        let before = self.now();
        *self.told.lock().unwrap_or_else(PoisonError::into_inner) = told;
        if (before.state, before.file) != (told.state, told.file) {
            (self.tell)(told);
        }
    }

    fn obey(&mut self, order: Order) {
        let now = self.now();
        match order {
            Order::Play if now.state == State::Playing => {}
            Order::Play => {
                let mut told = Told {
                    state: State::Playing,
                    ..now
                };
                if now.state == State::Over {
                    (told.file, told.at) = (0, Duration::ZERO);
                }
                self.decoder = None;
                self.change(told);
            }
            Order::Pause if now.state == State::Playing => self.stop(State::Paused),
            Order::Pause => {}
            Order::Loud(loud) => self.loud = loud,
            Order::Go(file, at) => {
                // What the device still holds is of the place before.
                (self.decoder, self.sound) = (None, None);
                let state = match now.state {
                    State::Playing => State::Playing,
                    _ => State::Paused,
                };
                self.change(Told { state, file, at });
            }
        }
    }

    fn stop(&mut self, state: State) {
        let now = self.now();
        let was_heard = self.sound.take().is_some();
        let at = match state {
            State::Over => now.at,
            _ if was_heard => now.at.saturating_sub(UNHEARD),
            // It just went there.
            _ => now.at,
        };
        (self.decoder, self.loud) = (None, 1.0);
        self.change(Told { state, at, ..now });
    }

    /// Plays a packet more.
    fn go_on(&mut self) {
        let now = self.now();
        let Some(file) = self.files.get(now.file) else {
            return self.stop(State::Over);
        };
        if self.decoder.is_none() {
            let opened = Decoder::open(file).and_then(|mut decoder| {
                if !now.at.is_zero() {
                    decoder.seek(now.at)?;
                }
                Ok(decoder)
            });
            match opened {
                Ok(decoder) => self.decoder = Some(decoder),
                Err(error) => {
                    warn!(%error, "a file cannot be played");
                    return self.stop(State::Unreadable);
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
                let loud = self.loud;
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
                    self.give(rate).ok();
                    return self.stop(State::Over);
                }
                return self.change(Told {
                    file: now.file + 1,
                    at: Duration::ZERO,
                    ..now
                });
            }
            Err(error) => {
                warn!(%error, "a file cannot be played to its end");
                return self.stop(State::Unreadable);
            }
        }
        let at = decoder.at();
        if let Err(error) = self.give(rate) {
            warn!(%error, "the device plays no sound");
            return self.stop(State::Silent);
        }
        self.change(Told { at, ..now });
    }

    fn give(&mut self, rate: u32) -> io::Result<()> {
        if self.sound.as_ref().is_none_or(|(its, _)| *its != rate) {
            self.sound = None;
            self.sound = Some((rate, self.output.open(rate)?));
        }
        match &mut self.sound {
            Some((_, sound)) => sound.write_all(&self.bytes),
            None => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::mpsc::{Receiver, SyncSender, sync_channel};

    use super::*;

    const RATE: u32 = 8_000;
    const PATIENCE: Duration = Duration::from_secs(10);

    /// Takes what is played as the test asks for it.
    struct Ear(SyncSender<Option<Vec<u8>>>);

    struct Sound(SyncSender<Option<Vec<u8>>>);

    impl Output for Ear {
        fn open(&self, rate: u32) -> io::Result<Box<dyn Write + Send>> {
            assert_eq!(rate, RATE);
            Ok(Box::new(Sound(self.0.clone())))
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
    fn file(directory: &Path, level: i16, seconds: u32) -> io::Result<PathBuf> {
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
        told: Receiver<Told>,
        _directory: tempfile::TempDir,
    }

    fn listen(from: (usize, Duration)) -> Result<Listener, Box<dyn std::error::Error>> {
        let directory = tempfile::tempdir()?;
        let files = [(1, 10), (2, 5)].map(|(level, lasts)| file(directory.path(), level, lasts));
        let files = files.into_iter().collect::<io::Result<_>>()?;
        let (send, heard) = sync_channel(0);
        let (tell, told) = mpsc::channel();
        let tell = Box::new(move |now| {
            tell.send(now).ok();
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
        let told: Vec<_> = (0..3)
            .map(|_| it.told.recv_timeout(PATIENCE))
            .collect::<Result<_, _>>()?;
        let told = told.iter().map(|it| (it.state, it.file, it.at.as_secs()));
        let expected = [
            (State::Playing, 0, 8),
            (State::Playing, 1, 0),
            (State::Over, 1, 5),
        ];
        assert!(told.eq(expected));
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
        rest(&it.heard)?;
        let state = |state| move |told: &Told| told.state == state;
        let told = it
            .told
            .iter()
            .find(state(State::Paused))
            .ok_or("it is paused")?;
        assert!((2.9..3.5).contains(&told.at.as_secs_f64()), "{told:?}");
        it.player.play();
        let [_, first, _] = rest(&it.heard)?;
        assert!((first + told.at.as_secs_f64() - 10.0).abs() < 0.02);
        Ok(())
    }

    #[test]
    fn it_goes_elsewhere_as_it_was() -> Result<(), Box<dyn std::error::Error>> {
        let it = listen((0, Duration::ZERO))?;
        it.player.go(1, Duration::from_secs(1));
        let told = it.told.recv_timeout(PATIENCE)?;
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
        let told = it.told.iter().nth(1).map(|told| told.state);
        assert_eq!(told, Some(State::Unreadable));
        drop(it.heard);
        it.player.go(1, Duration::ZERO);
        it.player.play();
        let mut told = it.told.iter().map(|told| told.state);
        assert!(told.any(|state| state == State::Silent));
        Ok(())
    }
}
