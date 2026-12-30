//! The time: where the reader is, as they set it, and that of the network.

use std::io;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

use jiff::tz::TimeZone;
use jiff::{SignedDuration, Span, Timestamp, Zoned, civil};

/// Open to all the products, which those of the distributions are not.
const SERVER: (&str, u16) = ("time.cloudflare.com", 123);
const PATIENCE: Duration = Duration::from_secs(5);
/// From the start of the time of the network, in 1900, to that of the device.
const FROM_1900_TO_1970: u32 = 2_208_988_800;
/// What is asked and answered: a header, then four times of eight bytes.
const MESSAGE: usize = 48;
const REFERENCE: usize = 16;
const ORIGIN: usize = 24;
const SENT: usize = 40;
/// Version 4, asked by a client.
const ASKED: u8 = 4 << 3 | 3;
/// What the mode is when a server answers.
const ANSWERED: u8 = 4;

/// How long a network that does not tell the time is let be: twice as long each time.
const REST: Duration = Duration::from_secs(60);
const LONGEST_REST: Duration = Duration::from_secs(60 * 60);

/// When the network is to be asked for the time, if it is.
pub struct Due {
    at: Option<Instant>,
    rest: Duration,
}

impl Due {
    pub fn now() -> Self {
        Self {
            at: Some(Instant::now()),
            rest: REST,
        }
    }

    pub fn is_now(&self) -> bool {
        self.at.is_some_and(|at| Instant::now() >= at)
    }

    pub fn asked(&mut self) {
        self.at = None;
    }

    /// It is due again after a while, unless it became so since the network was asked.
    pub fn not_told(&mut self) {
        if self.at.is_none() {
            self.at = Some(Instant::now() + self.rest);
            self.rest = (self.rest * 2).min(LONGEST_REST);
        }
    }
}

/// A part of the date and the time that can be set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Hour,
    Minute,
    Day,
    Month,
    Year,
}

/// The time zone of this name, or that of the device.
pub fn zone(name: Option<&str>) -> TimeZone {
    name.and_then(|name| TimeZone::get(name).ok())
        .unwrap_or_else(TimeZone::system)
}

/// Goes to what follows or comes before, without a change of the other parts: after the
/// last minute comes the first of the same hour. `None` past the years that can be told.
pub fn turn(now: &Zoned, part: Part, is_up: bool) -> Option<Timestamp> {
    let step = if is_up { 1 } else { -1 };
    let now_there = now.datetime();
    let around = |value: i8, first: i8, last: i8| {
        let count = last - first + 1;
        first + (value - first + step).rem_euclid(count)
    };
    let with = now_there.with();
    let turned: civil::DateTime = match part {
        Part::Hour => with.hour(around(now_there.hour(), 0, 23)).build(),
        // A clock is set as the minute starts.
        Part::Minute => with
            .minute(around(now_there.minute(), 0, 59))
            .second(0)
            .subsec_nanosecond(0)
            .build(),
        Part::Day => {
            let last = now_there.date().days_in_month();
            with.day(around(now_there.day(), 1, last)).build()
        }
        Part::Month => {
            let months = i64::from(around(now_there.month(), 1, 12) - now_there.month());
            now_there.checked_add(Span::new().try_months(months).ok()?)
        }
        Part::Year => now_there.checked_add(Span::new().years(i64::from(step))),
    }
    .ok()?;
    // An hour that a change of time skips is gone through.
    let turned = now.time_zone().to_ambiguous_zoned(turned);
    let turned = if is_up {
        turned.later()
    } else {
        turned.earlier()
    };
    Some(turned.ok()?.timestamp())
}

/// What a server of the network told, and when.
#[derive(Debug, Clone, Copy)]
pub struct Told {
    time: Timestamp,
    since: Instant,
}

impl Told {
    /// What is the time now.
    pub fn new(time: Timestamp) -> Self {
        Self {
            time,
            since: Instant::now(),
        }
    }

    /// How far the clock of the device is behind.
    pub fn behind(&self) -> SignedDuration {
        let there = self.time.saturating_add(self.since.elapsed());
        there.map_or(SignedDuration::ZERO, |it| {
            it.duration_since(Timestamp::now())
        })
    }
}

pub fn ask_network() -> io::Result<Told> {
    let socket = UdpSocket::bind(("0.0.0.0", 0))?;
    socket.set_read_timeout(Some(PATIENCE))?;
    socket.connect(SERVER)?;
    let mut asked = [0; MESSAGE];
    asked[0] = ASKED;
    // The answer gives it back, which tells it from any other.
    let mark = u64::try_from(Timestamp::now().as_nanosecond()).unwrap_or(1);
    asked[SENT..].copy_from_slice(&mark.to_be_bytes());
    let since = Instant::now();
    socket.send(&asked)?;
    let mut answer = [0; MESSAGE];
    let length = socket.recv(&mut answer)?;
    let sent = read(&answer[..length], mark).ok_or(io::ErrorKind::InvalidData)?;
    let time = sent.checked_add(since.elapsed() / 2);
    Ok(Told::new(time.map_err(io::Error::other)?))
}

/// When this answer to that mark was sent, by the clock of the server.
fn read(answer: &[u8], mark: u64) -> Option<Timestamp> {
    let answer: &[u8; MESSAGE] = answer.try_into().ok()?;
    let is_set = answer[0] >> 6 != 3 && (1..16).contains(&answer[1]);
    let is_answer = answer[0] & 7 == ANSWERED && answer[ORIGIN..][..8] == mark.to_be_bytes();
    if !is_set || !is_answer || answer[REFERENCE..][..8] == [0; 8] {
        return None;
    }
    let number = |at: usize| Some(u32::from_be_bytes(answer[at..at + 4].try_into().ok()?));
    // They start again in 2036, which this goes through.
    let seconds = number(SENT)?.wrapping_sub(FROM_1900_TO_1970);
    let part = (u64::from(number(SENT + 4)?) * 1_000_000_000) >> 32;
    Timestamp::new(seconds.into(), i32::try_from(part).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(from: &str, part: Part, is_up: bool) -> Option<String> {
        let from: Zoned = from.parse().ok()?;
        let turned = turn(&from, part, is_up)?.to_zoned(from.time_zone().clone());
        Some(turned.strftime("%Y-%m-%d %H:%M:%S").to_string())
    }

    #[test]
    fn a_network_that_does_not_tell_the_time_is_asked_less_and_less() {
        let mut due = Due::now();
        assert!(due.is_now());
        let mut rests = Vec::new();
        for _ in 0..8 {
            due.asked();
            assert!(!due.is_now());
            rests.push(due.rest.as_secs() / 60);
            due.not_told();
            assert!(!due.is_now());
        }
        assert_eq!(rests, [1, 2, 4, 8, 16, 32, 60, 60]);
        // The network came back meanwhile.
        due.asked();
        due = Due::now();
        due.not_told();
        assert!(due.is_now());
    }

    #[test]
    fn a_part_of_the_time_turns_alone() {
        let night = "2026-12-31T23:59:42[Europe/Paris]";
        for (part, is_up, expected) in [
            (Part::Hour, true, "2026-12-31 00:59:42"),
            (Part::Minute, true, "2026-12-31 23:00:00"),
            (Part::Day, true, "2026-12-01 23:59:42"),
            (Part::Month, true, "2026-01-31 23:59:42"),
            (Part::Month, false, "2026-11-30 23:59:42"),
            (Part::Year, false, "2025-12-31 23:59:42"),
        ] {
            assert_eq!(turned(night, part, is_up).as_deref(), Some(expected));
        }
        let spring = "2026-03-29T03:10[Europe/Paris]";
        let before = turned(spring, Part::Hour, false);
        assert_eq!(before.as_deref(), Some("2026-03-29 01:10:00"));
        let leap = turned("2028-02-29T12:00[Europe/Paris]", Part::Year, true);
        assert_eq!(leap.as_deref(), Some("2029-02-28 12:00:00"));
    }

    #[test]
    fn only_an_answer_to_what_was_asked_is_read() {
        let mark = 42_u64;
        let mut answer = [0; MESSAGE];
        (answer[0], answer[1], answer[REFERENCE]) = (4 << 3 | ANSWERED, 3, 1);
        answer[ORIGIN..][..8].copy_from_slice(&mark.to_be_bytes());
        let sent = 1_798_570_800_u32.wrapping_add(FROM_1900_TO_1970);
        answer[SENT..][..4].copy_from_slice(&sent.to_be_bytes());
        answer[SENT + 4] = 0x80;
        let told = read(&answer, mark).map(Timestamp::as_millisecond);
        assert_eq!(told, Some(1_798_570_800_500));
        assert_eq!(read(&answer, 43), None);
        assert_eq!(read(&answer[..40], mark), None);
        // Its clock was never set.
        answer[0] |= 3 << 6;
        assert_eq!(read(&answer, mark), None);
    }
}
