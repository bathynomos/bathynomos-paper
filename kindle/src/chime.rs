//! Two notes, for the reader to hear where the sound comes from.

use std::f32::consts::TAU;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{fs, io};

/// What headphones take without a conversion.
const RATE: u32 = 44_100;
const CHANNELS: u16 = 2;
const BYTES: u16 = 2;

/// Headphones lose the start of a sound as they wake.
const SILENCE: f32 = 0.5;
/// In hertz, and how long each lasts.
const NOTES: [f32; 2] = [523.25, 783.99];
const NOTE: f32 = 0.6;
/// Out of the loudest: the reader may have them on their ears.
const LOUD: f32 = 0.2;
/// A note that starts at once clicks.
const RISE: f32 = 0.01;

/// The player of the system, which gives the sound to what is connected.
const PLAYER: &str = "mplay";
const FILE: &str = "/tmp/bathynomos-paper-chime.wav";
const LOOKED_AGAIN: Duration = Duration::from_millis(500);
/// A player that has nothing to play on may never end.
const PLAYING: Duration = Duration::from_secs(20);

/// Under way until it is dropped.
pub struct Chime {
    player: Child,
    next: Instant,
    end: Instant,
}

impl Drop for Chime {
    fn drop(&mut self) {
        // One that has ended cannot be stopped, and that is well.
        self.player.kill().and_then(|()| self.player.wait()).ok();
        fs::remove_file(FILE).ok();
    }
}

impl Chime {
    pub fn play(gain: f32) -> io::Result<Self> {
        fs::write(FILE, wave(gain))?;
        let player = Command::new(PLAYER)
            .arg(FILE)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        let now = Instant::now();
        Ok(Self {
            player,
            next: now + LOOKED_AGAIN,
            end: now + PLAYING,
        })
    }

    /// When to ask for its end again.
    pub fn next(&self) -> Instant {
        self.next
    }

    /// `None` as long as it plays.
    pub fn end(&mut self) -> Option<io::Result<()>> {
        let now = Instant::now();
        self.next = now + LOOKED_AGAIN;
        match self.player.try_wait() {
            Ok(None) if now < self.end => None,
            Ok(None) => Some(Err(io::ErrorKind::TimedOut.into())),
            Ok(Some(status)) if status.success() => Some(Ok(())),
            Ok(Some(status)) => Some(Err(io::Error::other(status.to_string()))),
            Err(error) => Some(Err(error)),
        }
    }
}

/// As a file that the player of the system reads.
fn wave(gain: f32) -> Vec<u8> {
    let samples = samples(gain);
    let frame = u32::from(CHANNELS * BYTES);
    let size = samples.len() as u32 * frame;
    let mut wave = Vec::with_capacity(44 + size as usize);
    wave.extend(b"RIFF");
    wave.extend((36 + size).to_le_bytes());
    wave.extend(b"WAVEfmt ");
    wave.extend(16_u32.to_le_bytes());
    // Samples as they are.
    wave.extend(1_u16.to_le_bytes());
    wave.extend(CHANNELS.to_le_bytes());
    wave.extend(RATE.to_le_bytes());
    wave.extend((RATE * frame).to_le_bytes());
    wave.extend((CHANNELS * BYTES).to_le_bytes());
    wave.extend((8 * BYTES).to_le_bytes());
    wave.extend(b"data");
    wave.extend(size.to_le_bytes());
    for sample in samples {
        for _ in 0..CHANNELS {
            wave.extend(sample.to_le_bytes());
        }
    }
    wave
}

fn samples(gain: f32) -> Vec<i16> {
    let count = |seconds: f32| (seconds * RATE as f32) as usize;
    let mut samples = vec![0; count(SILENCE)];
    for pitch in NOTES {
        samples.extend((0..count(NOTE)).map(|at| {
            let time = at as f32 / RATE as f32;
            let loud = gain * LOUD * (time / RISE).min(1.0) * (1.0 - time / NOTE);
            ((TAU * pitch * time).sin() * loud * f32::from(i16::MAX)) as i16
        }));
    }
    samples.extend(vec![0; count(SILENCE)]);
    samples
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_tells_its_own_size_and_is_never_loud() {
        let wave = wave(1.0);
        let size = |at: usize| {
            let bytes = wave[at..at + 4].iter().rev();
            bytes.fold(0, |size, byte| size << 8 | usize::from(*byte))
        };
        assert_eq!(size(4) + 8, wave.len());
        assert_eq!(size(40) + 44, wave.len());
        let loudest = samples(1.0).iter().map(|it| it.unsigned_abs()).max();
        assert!(loudest.is_some_and(|it| (6000..7000).contains(&it)));
    }
}
