//! Two notes, for the reader to hear where the sound comes from.

use std::f32::consts::TAU;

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

/// As a file that the player of the system reads.
pub fn wave() -> Vec<u8> {
    let samples = samples();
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

fn samples() -> Vec<i16> {
    let count = |seconds: f32| (seconds * RATE as f32) as usize;
    let mut samples = vec![0; count(SILENCE)];
    for pitch in NOTES {
        samples.extend((0..count(NOTE)).map(|at| {
            let time = at as f32 / RATE as f32;
            let loud = LOUD * (time / RISE).min(1.0) * (1.0 - time / NOTE);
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
        let wave = wave();
        let size = |at: usize| {
            let bytes = wave[at..at + 4].iter().rev();
            bytes.fold(0, |size, byte| size << 8 | usize::from(*byte))
        };
        assert_eq!(size(4) + 8, wave.len());
        assert_eq!(size(40) + 44, wave.len());
        let loudest = samples().iter().map(|it| it.unsigned_abs()).max();
        assert!(loudest.is_some_and(|it| (6000..7000).contains(&it)));
    }
}
