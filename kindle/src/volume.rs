//! The volume in finer steps than those of the system, which has eight.
//!
//! Two steps of Paper are one of the system, and the quietest are below it: Paper makes its
//! own samples quieter by what the system cannot do.

use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tracing::warn;

pub const MOST: u8 = 24;

/// A step of the system is twice this, from the fourth on, in the curve of its own mixer.
/// Unverified: that it is the same in headphones.
const DECIBELS: f32 = 2.5;
/// Its first steps are further from each other, and Paper does without them. The system
/// starts at this one.
const LEAST_OF_SYSTEM: u8 = 4;
const MOST_OF_SYSTEM: u8 = 8;

/// The step that the reader chose, once it is known.
#[derive(Clone, Default)]
pub struct Volume(Arc<Mutex<Option<u8>>>);

impl Volume {
    fn look(&self) -> MutexGuard<'_, Option<u8>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What samples are multiplied by.
    pub fn gain(&self) -> f32 {
        self.look().map_or(1.0, gain)
    }
}

/// Keeps the step from one start to the next, as the system only knows its own.
pub struct Keeper {
    volume: Volume,
    file: Option<PathBuf>,
}

impl Keeper {
    pub fn new(volume: Volume, file: Option<PathBuf>) -> Self {
        let kept = file.as_ref().and_then(|it| fs::read_to_string(it).ok());
        let kept = kept.and_then(|it| it.trim().parse().ok());
        *volume.look() = kept.filter(|step| (1..=MOST).contains(step));
        Self { volume, file }
    }

    /// The step where the system is at this one of its own. What was kept is only good
    /// if the system was not changed without Paper.
    pub fn step(&self, system: u8) -> u8 {
        let kept = *self.volume.look();
        kept.filter(|step| of_system(*step) == system)
            .unwrap_or_else(|| from_system(system))
    }

    /// Returns what to have the system at.
    pub fn set(&self, step: u8) -> u8 {
        let before = self.volume.look().replace(step);
        if let Some(file) = self.file.as_ref().filter(|_| before != Some(step))
            && let Err(error) = fs::write(file, step.to_string())
        {
            warn!(%error, "the volume is not kept");
        }
        of_system(step)
    }
}

fn of_system(step: u8) -> u8 {
    let least = loudest_at(LEAST_OF_SYSTEM);
    LEAST_OF_SYSTEM + step.saturating_sub(least).div_ceil(2)
}

/// The step that the system does by itself.
fn loudest_at(system: u8) -> u8 {
    MOST - 2 * (MOST_OF_SYSTEM - system)
}

/// About as loud, and no louder.
fn from_system(system: u8) -> u8 {
    match system.clamp(1, MOST_OF_SYSTEM) {
        low @ ..LEAST_OF_SYSTEM => low * (loudest_at(LEAST_OF_SYSTEM) / LEAST_OF_SYSTEM),
        system => loudest_at(system),
    }
}

fn gain(step: u8) -> f32 {
    let below = loudest_at(of_system(step)).saturating_sub(step);
    10_f32.powf(-DECIBELS * f32::from(below) / 20.0)
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::*;

    #[test]
    fn each_step_is_as_much_louder_than_the_one_before() {
        let heard = |step| {
            let system = f32::from(MOST_OF_SYSTEM - of_system(step)) * 2.0 * DECIBELS;
            20.0 * gain(step).log10() - system
        };
        for step in 1..=MOST {
            let wanted = -DECIBELS * f32::from(MOST - step);
            assert!((heard(step) - wanted).abs() < 0.01, "{step}");
            assert!((LEAST_OF_SYSTEM..=MOST_OF_SYSTEM).contains(&of_system(step)));
        }
    }

    #[test]
    fn the_step_is_kept_unless_the_system_was_changed() -> io::Result<()> {
        let directory = tempfile::tempdir()?;
        let file = Some(directory.path().join("volume"));
        let start = || Keeper::new(Volume::default(), file.clone());
        // Nothing was chosen in Paper yet.
        let first = start();
        assert!((first.volume.gain() - 1.0).abs() < f32::EPSILON);
        assert_eq!(
            [1, 3, 4, 5, 8].map(|it| first.step(it)),
            [4, 12, 16, 18, 24]
        );
        assert_eq!(first.set(3), 4);
        let second = start();
        assert!(second.volume.gain() < 0.03);
        assert_eq!(second.step(4), 3);
        assert_eq!(second.step(6), 20);
        Ok(())
    }
}
