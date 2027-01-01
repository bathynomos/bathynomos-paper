//! Gives samples to the system, which mixes them with its own sounds and sends them to
//! what is connected.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_paper::player::{Output, Stop};

use crate::{bluetooth, lipc};

/// The system's own, which takes samples as they come, where its simple player only reads
/// files. Unverified: later firmwares, which have another version of it.
const PIPE: &str = "/usr/bin/gst-launch-0.10";

/// The Bluetooth service: without it, nothing plays.
const BLUETOOTH: &str = "/usr/bin/acsbtfd";

/// Where the player of the system tells what it does. The Bluetooth service listens there:
/// without a word of it, it lets the headphones go after twenty minutes. The name belongs
/// to that player, so its own tools do not speak for it: the bus does.
const PLAYER: &str = "com.lab126.playermgr";

pub struct System {
    /// How many sounds there are: the last of one book may end after the first of the next.
    sounds: Arc<Mutex<usize>>,
}

impl System {
    /// `None` on a device that plays no sound.
    pub fn find() -> Option<Self> {
        let is_there = [PIPE, BLUETOOTH].iter().all(|it| Path::new(it).exists());
        is_there.then(|| Self {
            sounds: Arc::default(),
        })
    }
}

impl Output for System {
    fn open(&self, rate: u32) -> io::Result<(Box<dyn Write + Send>, Stop)> {
        let samples = format!(
            "audio/x-raw-int,rate={rate},channels=2,width=16,depth=16,endianness=1234,signed=true"
        );
        let mut player = Command::new(PIPE)
            .args(["fdsrc", "fd=0", "!", &samples, "!", "mixersink"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // The log tells why it fails.
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = player.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let player = Arc::new(Mutex::new(player));
        let stopped = Arc::clone(&player);
        let sounds = Arc::clone(&self.sounds);
        let mut open = lock(&sounds);
        *open += 1;
        tell("playermgrPlaybackStarted");
        bluetooth::tell_playing(true);
        drop(open);
        let sound = Sound {
            player,
            input,
            sounds,
        };
        Ok((Box::new(sound), Box::new(move || kill(&stopped))))
    }
}

struct Sound {
    player: Arc<Mutex<Child>>,
    input: ChildStdin,
    sounds: Arc<Mutex<usize>>,
}

impl Write for Sound {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.input.write(bytes)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.input.flush()
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        kill(&self.player);
        let mut open = lock(&self.sounds);
        *open -= 1;
        if *open == 0 {
            tell("playermgrPlaybackStopped");
            bluetooth::tell_playing(false);
        }
    }
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One that has ended cannot be stopped, and that is well.
fn kill(player: &Mutex<Child>) {
    let mut player = lock(player);
    player.kill().and_then(|()| player.wait()).ok();
}

fn tell(what: &str) {
    let signal = format!("{PLAYER}.{what}");
    lipc::run("dbus-send", &["--system", "/default", &signal]);
}
