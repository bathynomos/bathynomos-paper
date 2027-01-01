//! Gives samples to the system, which mixes them with its own sounds and sends them to
//! what is connected.

use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use bathynomos_paper::player::{Output, Stop};

use crate::lipc;
use crate::volume::Volume;

/// The system's own, which takes samples as they come, where its simple player only reads
/// files. Unverified: later firmwares, which have another version of it.
const PIPE: &str = "/usr/bin/gst-launch-0.10";

/// The Bluetooth service: without it, nothing plays.
const BLUETOOTH: &str = "/usr/bin/acsbtfd";

/// Where the player of the system tells what it does. The Bluetooth service listens there:
/// without a word of it, it lets the headphones go after twenty minutes. The name belongs
/// to that player, so its own tools do not speak for it: the bus does.
const PLAYER: &str = "com.lab126.playermgr";

/// How much of the way to another volume each sample goes: most of it in some milliseconds.
const EASE: f32 = 0.002;

pub struct System {
    /// How many sounds there are: the last of one book may end after the first of the next.
    sounds: Arc<Mutex<usize>>,
    volume: Volume,
}

impl System {
    /// `None` on a device that plays no sound.
    pub fn find(volume: Volume) -> Option<Self> {
        let is_there = [PIPE, BLUETOOTH].iter().all(|it| Path::new(it).exists());
        is_there.then(|| Self {
            sounds: Arc::default(),
            volume,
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
        drop(open);
        let sound = Sound {
            player,
            input,
            sounds,
            gain: self.volume.gain(),
            volume: self.volume.clone(),
            quieter: Vec::new(),
        };
        Ok((Box::new(sound), Box::new(move || kill(&stopped))))
    }
}

struct Sound {
    player: Arc<Mutex<Child>>,
    input: ChildStdin,
    sounds: Arc<Mutex<usize>>,
    volume: Volume,
    /// That of the last sample: it goes to the one that is wanted without a click.
    gain: f32,
    quieter: Vec<u8>,
}

impl Write for Sound {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        scale(bytes, &mut self.gain, self.volume.gain(), &mut self.quieter);
        self.input.write_all(&self.quieter)?;
        Ok(bytes.len())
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
        }
    }
}

/// Goes from the gain of the last sample to the one that is wanted.
fn scale(samples: &[u8], gain: &mut f32, wanted: f32, scaled: &mut Vec<u8>) {
    scaled.clear();
    let (samples, _) = samples.as_chunks();
    scaled.extend(samples.iter().flat_map(|&sample| {
        let sample = i16::from_le_bytes(sample);
        *gain += (wanted - *gain) * EASE;
        ((f32::from(sample) * *gain).round() as i16).to_le_bytes()
    }));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_go_to_another_volume_without_a_jump() {
        let samples = [i16::MIN, i16::MAX].repeat(4000);
        let bytes: Vec<u8> = samples.iter().flat_map(|it| it.to_le_bytes()).collect();
        let (mut gain, mut scaled) = (1.0, Vec::new());
        scale(&bytes, &mut gain, 1.0, &mut scaled);
        assert_eq!(scaled, bytes);
        scale(&bytes, &mut gain, 0.5, &mut scaled);
        let (scaled, _) = scaled.as_chunks();
        let loud: Vec<_> = scaled
            .iter()
            .map(|&sample| i16::from_le_bytes(sample).unsigned_abs())
            .collect();
        let jump = loud.windows(2).map(|it| it[0].abs_diff(it[1])).max();
        assert!(jump.is_some_and(|it| it < 50));
        assert_eq!(loud.last(), Some(&16384));
    }
}
