//! The finger on the screen, which the system does not see meanwhile.

use std::collections::HashMap;
use std::io;
use std::os::fd::AsFd;
use std::sync::Arc;
use std::thread;
use std::time::Instant;

use bathynomos_ink::touch::{Phase, Touch};
use evdev::{AbsoluteAxisCode, Device, EventSummary, KeyCode, SynchronizationCode};
use tracing::error;

use crate::hold::Hold;
use bathynomos_paper::device::{Event, Tell};

/// The largest value of an axis of the panel, and that of the screen.
#[derive(Debug, Clone, Copy)]
struct Axis {
    panel: i32,
    screen: i32,
}

impl Axis {
    fn on_screen(self, value: i32) -> i32 {
        let value = i64::from(value) * i64::from(self.screen) / i64::from(self.panel.max(1));
        i32::try_from(value).map_or(0, |value| value.clamp(0, self.screen))
    }
}

#[derive(Debug, Clone, Copy)]
struct Panel {
    across: Axis,
    down: Axis,
}

impl Panel {
    fn on_screen(self, (x, y): (i32, i32), is_upside_down: bool) -> (i32, i32) {
        let (x, y) = (self.across.on_screen(x), self.down.on_screen(y));
        if is_upside_down {
            (self.across.screen - x, self.down.screen - y)
        } else {
            (x, y)
        }
    }
}

/// How much further apart two fingers go to enlarge what is under them, and how much
/// closer to undo it, in tenths of where they were.
const APART: i64 = 14;
const CLOSER: i64 = 7;

/// A finger beside the one that is followed.
#[derive(Debug, Clone, Copy)]
struct Second {
    finger: i32,
    /// How far it was from the other, as the square of it, once this is known.
    from: Option<i64>,
    /// What they did was told.
    is_told: bool,
}

/// The panel numbers the fingers: the first that is put is the one that counts.
#[derive(Debug, Default)]
struct Fingers {
    /// The one that the events are about.
    current: i32,
    followed: Option<i32>,
    second: Option<Second>,
    /// Where each was last, as only what changes is told: a part of it is not known if it
    /// was the same before this program started.
    places: HashMap<i32, (Option<i32>, Option<i32>)>,
    /// What happened at once, by which finger: one may leave as another comes.
    changes: Vec<(Phase, i32)>,
}

impl Fingers {
    /// `id` is negative once the finger is gone.
    fn track(&mut self, id: i32) {
        if id >= 0 && self.followed.is_none() {
            self.followed = Some(self.current);
            self.changes.push((Phase::Down, self.current));
        } else if id >= 0 && self.followed != Some(self.current) {
            self.second.get_or_insert(Second {
                finger: self.current,
                from: None,
                is_told: false,
            });
        } else if id < 0 && self.second.is_some_and(|it| it.finger == self.current) {
            self.second = None;
        } else if id < 0 && self.followed == Some(self.current) {
            self.lift();
        }
    }

    /// No finger is left. Some panels tell nothing else when one goes.
    fn lift(&mut self) {
        self.second = None;
        if let Some(finger) = self.followed.take() {
            self.changes.push((Phase::Up, finger));
        }
    }

    fn go_to(&mut self, change: impl FnOnce(&mut (Option<i32>, Option<i32>))) {
        change(self.places.entry(self.current).or_default());
        let is_told = self
            .changes
            .iter()
            .any(|(_, finger)| *finger == self.current);
        if self.followed == Some(self.current) && !is_told {
            self.changes.push((Phase::Move, self.current));
        }
    }

    fn go(&mut self, code: AbsoluteAxisCode, value: i32) {
        match code {
            AbsoluteAxisCode::ABS_MT_SLOT => self.current = value,
            AbsoluteAxisCode::ABS_MT_TRACKING_ID => self.track(value),
            AbsoluteAxisCode::ABS_MT_POSITION_X => self.go_to(|place| place.0 = Some(value)),
            AbsoluteAxisCode::ABS_MT_POSITION_Y => self.go_to(|place| place.1 = Some(value)),
            _ => {}
        }
    }

    /// What happened since the last time, where the panel has it.
    fn report(&mut self) -> Vec<Touch> {
        let changes = std::mem::take(&mut self.changes).into_iter();
        let touches = changes.filter_map(|(phase, finger)| {
            let &(Some(x), Some(y)) = self.places.get(&finger)? else {
                return None;
            };
            Some(Touch { phase, x, y })
        });
        touches.collect()
    }

    /// The middle of two fingers and whether they went apart, once for each time that
    /// they are put. On `screen`, as the panel may be finer one way than the other.
    fn pinch(&mut self, screen: impl Fn(i32, i32) -> (i32, i32)) -> Option<((i32, i32), bool)> {
        let second = self.second.as_mut().filter(|it| !it.is_told)?;
        let place = |finger| match self.places.get(&finger) {
            Some(&(Some(x), Some(y))) => Some(screen(x, y)),
            _ => None,
        };
        let (one, other) = (place(self.followed?)?, place(second.finger)?);
        let [across, down] = [one.0 - other.0, one.1 - other.1].map(i64::from);
        let far = across * across + down * down;
        let from = *second.from.get_or_insert(far);
        let is_apart = 100 * far > APART * APART * from;
        second.is_told = is_apart || 100 * far < CLOSER * CLOSER * from;
        let middle = (i32::midpoint(one.0, other.0), i32::midpoint(one.1, other.1));
        second.is_told.then_some((middle, is_apart))
    }
}

/// Keeps what the finger does, and the buttons, from the system.
#[derive(Default)]
pub struct Grip(Vec<Device>);

impl Grip {
    /// Holds this one too, which stays with whoever waits on it.
    pub fn hold(&mut self, device: &Device) -> io::Result<()> {
        let mut same = Device::from_fd(device.as_fd().try_clone_to_owned()?)?;
        same.grab()?;
        self.0.push(same);
        Ok(())
    }

    pub fn take(&mut self) -> io::Result<()> {
        self.0.iter_mut().try_for_each(Device::grab)
    }

    pub fn release(&mut self) -> io::Result<()> {
        self.0.iter_mut().try_for_each(Device::ungrab)
    }
}

fn largest(panel: &Device, axis: AbsoluteAxisCode) -> io::Result<i32> {
    let mut axes = panel.get_absinfo()?;
    axes.find(|(code, _)| *code == axis)
        .map(|(_, about)| about.maximum())
        .ok_or_else(|| io::ErrorKind::Unsupported.into())
}

/// Tells what the finger does, on a thread of its own, and only to the application
/// until the grip is released.
pub fn follow((width, height): (u16, u16), hold: Hold, tell: Tell) -> io::Result<Grip> {
    let is_panel = |device: &Device| {
        let axes = device.supported_absolute_axes();
        axes.is_some_and(|axes| axes.contains(AbsoluteAxisCode::ABS_MT_POSITION_X))
    };
    let mut panel = evdev::enumerate()
        .map(|(_, device)| device)
        .find(is_panel)
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the screen feels no finger"))?;
    let axis = |code, size: u16| -> io::Result<Axis> {
        Ok(Axis {
            panel: largest(&panel, code)?,
            screen: i32::from(size) - 1,
        })
    };
    let places = Panel {
        across: axis(AbsoluteAxisCode::ABS_MT_POSITION_X, width)?,
        down: axis(AbsoluteAxisCode::ABS_MT_POSITION_Y, height)?,
    };
    let mut grip = Grip::default();
    grip.hold(&panel)?;
    let mut fingers = Fingers::default();
    let hear = Arc::clone(&tell);
    let mut follow = move || -> io::Result<()> {
        loop {
            for event in panel.fetch_events()? {
                match event.destructure() {
                    EventSummary::AbsoluteAxis(_, code, value) => fingers.go(code, value),
                    EventSummary::Key(_, KeyCode::BTN_TOUCH, 0) => fingers.lift(),
                    EventSummary::Synchronization(_, SynchronizationCode::SYN_REPORT, _) => {
                        let is_upside_down = hold.is_upside_down();
                        let screen = |x, y| places.on_screen((x, y), is_upside_down);
                        for Touch { phase, x, y } in fingers.report() {
                            let (x, y) = screen(x, y);
                            let touch = Touch { phase, x, y };
                            hear(Event::Touch(touch, Instant::now()));
                        }
                        if let Some((around, is_apart)) = fingers.pinch(screen) {
                            hear(Event::Pinch { around, is_apart });
                        }
                    }
                    _ => {}
                }
            }
        }
    };
    thread::Builder::new()
        .name("finger".to_owned())
        .spawn(move || {
            if let Err(error) = follow() {
                error!(%error, "the finger is not followed any more");
                // The reader could not even leave.
                tell(Event::Quit);
            }
        })?;
    Ok(grip)
}

#[cfg(test)]
mod tests {
    use super::*;

    const SLOT: AbsoluteAxisCode = AbsoluteAxisCode::ABS_MT_SLOT;
    const ID: AbsoluteAxisCode = AbsoluteAxisCode::ABS_MT_TRACKING_ID;
    const X: AbsoluteAxisCode = AbsoluteAxisCode::ABS_MT_POSITION_X;
    const Y: AbsoluteAxisCode = AbsoluteAxisCode::ABS_MT_POSITION_Y;

    /// What is told of all this, which happened at once.
    fn at_once(fingers: &mut Fingers, events: &[(AbsoluteAxisCode, i32)]) -> Vec<Touch> {
        for &(code, value) in events {
            fingers.go(code, value);
        }
        fingers.report()
    }

    const fn touch(phase: Phase, x: i32, y: i32) -> Touch {
        Touch { phase, x, y }
    }

    #[test]
    fn the_first_finger_is_followed_and_not_the_second() {
        let mut fingers = Fingers::default();
        let told = at_once(&mut fingers, &[(ID, 7), (X, 30), (Y, 40)]);
        assert_eq!(told, [touch(Phase::Down, 30, 40)]);
        let told = at_once(&mut fingers, &[(SLOT, 1), (ID, 8), (X, 500), (Y, 600)]);
        assert_eq!(told, []);
        // Only what changed is told.
        let told = at_once(&mut fingers, &[(SLOT, 0), (Y, 45)]);
        assert_eq!(told, [touch(Phase::Move, 30, 45)]);
        assert_eq!(at_once(&mut fingers, &[(SLOT, 1), (ID, -1)]), []);
        let told = at_once(&mut fingers, &[(SLOT, 0), (ID, -1)]);
        assert_eq!(told, [touch(Phase::Up, 30, 45)]);
    }

    #[test]
    fn two_fingers_go_apart_or_closer_once() {
        let mut fingers = Fingers::default();
        let mut go = |events: &[(AbsoluteAxisCode, i32)]| {
            at_once(&mut fingers, events);
            fingers.pinch(|x, y| (x, y))
        };
        assert_eq!(go(&[(ID, 7), (X, 100), (Y, 100)]), None);
        assert_eq!(go(&[(SLOT, 1), (ID, 8), (X, 200), (Y, 100)]), None);
        assert_eq!(go(&[(X, 230)]), None);
        assert_eq!(go(&[(X, 250)]), Some(((175, 100), true)));
        assert_eq!(go(&[(X, 500)]), None);
        // Put again, and closer this time.
        assert_eq!(go(&[(ID, -1)]), None);
        assert_eq!(go(&[(ID, 9)]), None);
        assert_eq!(go(&[(X, 360)]), Some(((230, 100), false)));
    }

    #[test]
    fn a_finger_that_comes_as_another_leaves_is_a_touch_of_its_own() {
        let mut fingers = Fingers::default();
        at_once(&mut fingers, &[(ID, 7), (X, 30), (Y, 40)]);
        let events = [(ID, -1), (SLOT, 1), (ID, 8), (X, 500), (Y, 600)];
        let told = [touch(Phase::Up, 30, 40), touch(Phase::Down, 500, 600)];
        assert_eq!(at_once(&mut fingers, &events), told);
    }

    #[test]
    fn a_quick_finger_that_comes_where_it_was_is_not_lost() {
        let mut fingers = Fingers::default();
        at_once(&mut fingers, &[(ID, 7), (X, 30), (Y, 40)]);
        at_once(&mut fingers, &[(ID, -1)]);
        let told = [touch(Phase::Down, 30, 40), touch(Phase::Up, 30, 40)];
        assert_eq!(at_once(&mut fingers, &[(ID, 8), (ID, -1)]), told);
    }

    #[test]
    fn a_finger_whose_place_is_not_known_touches_nothing() {
        let mut fingers = Fingers::default();
        assert_eq!(at_once(&mut fingers, &[(ID, 7), (Y, 40)]), []);
        assert_eq!(at_once(&mut fingers, &[(ID, -1)]), []);
        let told = at_once(&mut fingers, &[(ID, 8), (X, 30)]);
        assert_eq!(told, [touch(Phase::Down, 30, 40)]);
    }

    #[test]
    fn a_finger_leaves_once_whichever_way_the_panel_tells_it() {
        for says_who_leaves in [true, false] {
            let mut fingers = Fingers::default();
            for _ in 0..2 {
                at_once(&mut fingers, &[(ID, 0), (X, 30), (Y, 40)]);
                if says_who_leaves {
                    fingers.go(ID, -1);
                }
                fingers.lift();
                assert_eq!(fingers.report(), [touch(Phase::Up, 30, 40)]);
            }
        }
    }

    #[test]
    fn the_panel_is_as_large_as_the_screen_and_turns_with_it() {
        let axis = |panel, screen| Axis { panel, screen };
        let panel = Panel {
            across: axis(4095, 1235),
            down: axis(8191, 1647),
        };
        for (place, upright, turned) in [
            ((0, 0), (0, 0), (1235, 1647)),
            ((4095, 0), (1235, 0), (0, 1647)),
            ((5000, 9000), (1235, 1647), (0, 0)),
        ] {
            assert_eq!(panel.on_screen(place, false), upright);
            assert_eq!(panel.on_screen(place, true), turned);
        }
    }
}
