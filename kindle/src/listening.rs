//! An hour of soft notes, for the log to tell whether listening goes on while the device
//! seems to sleep, and what it takes from the battery. It is a trial, which goes once it has
//! lasted an hour on a real Kindle.

use std::f32::consts::TAU;
use std::fs;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use tracing::{info, warn};

use crate::sound::Playing;

/// What the system mixes in.
const RATE: u32 = 48_000;
/// In hertz, one after the other.
const NOTES: [f32; 5] = [261.63, 329.63, 392.0, 329.63, 293.66];
/// In seconds, how long each lasts, and how long it takes to rise and to fall.
const NOTE: u32 = 3;
const RISE: f32 = 0.05;
const FALL: f32 = 0.8;
/// Out of the loudest.
const LOUD: f32 = 0.08;

const LASTS: Duration = Duration::from_hours(1);
const EVERY: Duration = Duration::from_secs(60);

/// The system's own, which takes samples as they come, where its simple player only reads
/// files. Unverified: later firmwares, which have another version of it.
const PLAYER: &str = "gst-launch-0.10";
const SAMPLES: &str =
    "audio/x-raw-int,rate=48000,channels=2,width=16,depth=16,endianness=1234,signed=true";
/// Unverified: another Kindle, whose battery may have another name.
const BATTERY: &str = "/sys/class/power_supply/bd71827_bat";
const WIFI: &str = "/sys/class/net/wlan0/operstate";

/// Under way until it is dropped.
pub struct Listening {
    player: Child,
    _playing: Playing,
    /// How many seconds of sound the player took.
    taken: Arc<AtomicU32>,
    start: Instant,
    next: Instant,
}

impl Drop for Listening {
    fn drop(&mut self) {
        // One that has ended cannot be stopped, and that is well.
        self.player.kill().and_then(|()| self.player.wait()).ok();
        self.tell();
    }
}

impl Listening {
    pub fn start() -> io::Result<Self> {
        let mut player = Command::new(PLAYER)
            .args(["fdsrc", "fd=0", "!", SAMPLES, "!", "mixersink"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            // The log tells why it fails.
            .stderr(Stdio::inherit())
            .spawn()?;
        let input = player.stdin.take().ok_or(io::ErrorKind::BrokenPipe)?;
        let taken = Arc::new(AtomicU32::new(0));
        let count = Arc::clone(&taken);
        // It ends with the player.
        thread::Builder::new()
            .name("listening".to_owned())
            .spawn(move || play(input, &count))?;
        let start = Instant::now();
        let listening = Self {
            player,
            _playing: Playing::start(),
            taken,
            start,
            next: start + EVERY,
        };
        listening.tell();
        Ok(listening)
    }

    /// When to look at it again.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// `None` as long as it goes on.
    pub fn end(&mut self) -> Option<io::Result<()>> {
        let now = Instant::now();
        match self.player.try_wait() {
            Ok(None) if now >= self.start + LASTS => return Some(Ok(())),
            Ok(None) => {}
            Ok(Some(status)) => return Some(Err(io::Error::other(status.to_string()))),
            Err(error) => return Some(Err(error)),
        }
        if now >= self.next {
            self.next = now + EVERY;
            self.tell();
        }
        None
    }

    fn tell(&self) {
        let battery = |of: &str| told(&Path::new(BATTERY).join(of));
        info!(
            seconds = self.start.elapsed().as_secs(),
            taken = self.taken.load(Ordering::Relaxed),
            level = battery("capacity"),
            charge = battery("charge_now"),
            current = battery("current_now"),
            is_charging = battery("charging"),
            wifi = told(Path::new(WIFI)),
            "listening"
        );
    }
}

fn told(file: &Path) -> String {
    let told = fs::read_to_string(file).unwrap_or_default();
    told.trim().to_owned()
}

fn play(mut input: impl Write, taken: &AtomicU32) {
    for pitch in NOTES.into_iter().cycle() {
        for second in 0..NOTE {
            if let Err(error) = input.write_all(&samples(pitch, second)) {
                if error.kind() != io::ErrorKind::BrokenPipe {
                    warn!(%error, "the player takes no sound");
                }
                return;
            }
            taken.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// One second of a note, the same for both ears.
fn samples(pitch: f32, second: u32) -> Vec<u8> {
    let start = second * RATE;
    let samples = (start..start + RATE).flat_map(|at| {
        let time = at as f32 / RATE as f32;
        let loud = LOUD * (time / RISE).min(1.0) * (-time / FALL).exp();
        let sample = ((TAU * pitch * time).sin() * loud * f32::from(i16::MAX)) as i16;
        [sample, sample].map(i16::to_le_bytes)
    });
    samples.flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_is_soft_and_has_faded_when_the_next_one_starts() {
        let loudest = |second| {
            let samples = samples(NOTES[0], second);
            assert_eq!(samples.len(), RATE as usize * 4);
            let samples = samples.chunks_exact(2);
            let samples = samples.map(|it| i16::from_le_bytes([it[0], it[1]]).unsigned_abs());
            samples.max().unwrap_or(0)
        };
        assert!((1000..3000).contains(&loudest(0)));
        assert!(loudest(NOTE - 1) < 300);
    }
}
