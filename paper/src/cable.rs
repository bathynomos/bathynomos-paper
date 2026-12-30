//! Paper while a computer has the drive of the books. Nothing is read from the drive or
//! written to it meanwhile, and the screen says what to do.

use std::io;
use std::path::Path;

use anyhow::Context as _;
use bathynomos_ink::canvas::Canvas;
use bathynomos_ink::text::Writer;
use bathynomos_reader_core::novel::MANROPE;
use jiff::tz::TimeZone;

use crate::app;
use crate::clock;
use crate::device::{Device, Event, Refresh};
use crate::finishing::PUT_OFF;
use crate::paint::Painter;
use crate::screen::cable::{self, Cable};
use crate::status::Now;
use crate::words::Words;

pub struct Waiting<D> {
    device: D,
    writer: Writer,
    words: &'static Words,
    zone: TimeZone,
    now: Now,
    cable: Cable,
    /// What is on the screen, once something is.
    seen: Option<Canvas>,
}

impl<D: Device> Waiting<D> {
    /// The drive is still there: what the reader chose is read from `kept`.
    pub fn start(mut device: D, words: &'static Words, kept: &Path) -> anyhow::Result<Self> {
        let writer = Writer::new([MANROPE.into()]);
        let writer = writer.context("the typeface of the interface cannot be read")?;
        let chosen = app::chosen(kept)?;
        let words = chosen.options.words(words);
        device.wake();
        let mut waiting = Self {
            now: Now::of(&device),
            zone: clock::zone(chosen.options.zone.as_deref()),
            device,
            writer,
            words,
            cable: Cable::Given,
            seen: None,
        };
        waiting.keep_time()?;
        Ok(waiting)
    }

    pub fn show(&mut self, cable: Cable) -> io::Result<()> {
        self.cable = cable;
        self.draw()
    }

    /// Has the screen tell the time as it is.
    pub fn keep_time(&mut self) -> io::Result<()> {
        let time = self.now.time.clone();
        self.now.tell_time(self.words, &self.zone);
        if self.now.time == time {
            return Ok(());
        }
        self.device.look();
        self.draw()
    }

    pub fn hear(&mut self, event: Event) -> io::Result<()> {
        match event {
            Event::Status => {
                self.now.status = self.device.status();
                self.draw()
            }
            Event::Stopping => {
                self.device.put_off_stop(PUT_OFF);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    /// The reader finds the device awake, whatever it did meanwhile.
    pub fn end(mut self) {
        self.device.wake();
    }

    fn draw(&mut self) -> io::Result<()> {
        let mut paint = Painter::new(self.device.size(), &mut self.writer);
        cable::draw(&mut paint, &self.now, self.words, self.cable);
        let (canvas, _) = paint.finish();
        let (area, refresh) = match &self.seen {
            // Paper has shown the same as it ended.
            None => (Some(canvas.bounds()), Refresh::Page),
            Some(seen) => (canvas.changed(seen), Refresh::Part),
        };
        if let Some(area) = area {
            self.device.show(&canvas, area, refresh)?;
            self.seen = Some(canvas);
        }
        Ok(())
    }
}
