//! The commands, the data and the answers, over the packets of a [`Link`].

use std::io::{self, Read};

use crate::Link;
use crate::codes::Answer;
use crate::wire::{HEADER, Header, Kind, Reader, Writer};

/// What is handed to the link at once, which is a whole number of packets.
const CHUNK: usize = 16 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Command {
    pub code: u16,
    transaction: u32,
    /// Those that the computer did not give are 0.
    pub parameters: [u32; 5],
}

pub struct Pipe<'a, L> {
    link: &'a mut L,
    buffer: Box<[u8]>,
}

impl<'a, L: Link> Pipe<'a, L> {
    pub fn new(link: &'a mut L) -> Self {
        Self {
            link,
            buffer: vec![0; CHUNK].into(),
        }
    }

    /// Waits for the next command, and leaves out all that is not one: what is left of a
    /// file that the computer gave up, or a packet without anything.
    pub fn command(&mut self) -> io::Result<Command> {
        loop {
            let packet = self.link.packet();
            let count = self.link.read(&mut self.buffer[..packet])?;
            let bytes = &self.buffer[..count];
            if let Some(header) = Header::read(bytes)
                && header.kind == Kind::Command as u16
                && header.length as usize == count
            {
                let mut reader = Reader(&bytes[HEADER..]);
                return Ok(Command {
                    code: header.code,
                    transaction: header.transaction,
                    parameters: [(); 5].map(|()| reader.u32().unwrap_or(0)),
                });
            }
        }
    }

    /// Hands over the data that follows a command, piece by piece, and returns whether
    /// all that was promised came.
    pub fn receive(&mut self, mut take: impl FnMut(&[u8])) -> io::Result<bool> {
        let packet = self.link.packet();
        // Some computers send the header alone. One packet tells how much is to come:
        // to ask for more than that would wait for ever.
        let (header, first) = loop {
            let count = self.link.read(&mut self.buffer[..packet])?;
            if let Some(header) = Header::read(&self.buffer[..count])
                && header.kind == Kind::Data as u16
            {
                break (header, count);
            }
        };
        take(&self.buffer[HEADER..first]);
        // Of what was read last.
        let mut last = first;
        let mut left = (header.length as usize).saturating_sub(first);
        while left > 0 {
            let room = left.min(CHUNK).next_multiple_of(packet);
            let count = self.link.read(&mut self.buffer[..room])?;
            take(&self.buffer[..count.min(left)]);
            left = left.saturating_sub(count);
            last = count;
            if count < room && left > 0 {
                return Ok(false);
            }
        }
        if last > 0 && last.is_multiple_of(packet) {
            // Nothing else told that a full packet was the last, and the computer does not
            // read the answer until this one was taken.
            self.link.read(&mut self.buffer[..packet])?;
        }
        Ok(true)
    }

    /// Sends this many bytes of a file, and returns whether it had as many: what is
    /// missing is sent as zeros, since the computer waits for all of it.
    pub fn send(
        &mut self,
        command: &Command,
        length: u64,
        mut from: impl Read,
    ) -> io::Result<bool> {
        let total = length + HEADER as u64;
        self.buffer[..HEADER].copy_from_slice(&header(
            // More than that cannot be told, and the computer then reads to the end.
            u32::try_from(total).unwrap_or(u32::MAX),
            Kind::Data,
            command.code,
            command,
        ));
        let (mut left, mut start, mut is_whole) = (length, HEADER, true);
        loop {
            let end = start + left.min((CHUNK - start) as u64) as usize;
            let mut at = start;
            while is_whole && at < end {
                match from.read(&mut self.buffer[at..end]) {
                    Ok(0) => is_whole = false,
                    Ok(count) => at += count,
                    Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                    Err(_) => is_whole = false,
                }
            }
            self.buffer[at..end].fill(0);
            self.link.write(&self.buffer[..end])?;
            left -= (end - start) as u64;
            start = 0;
            if left == 0 {
                break;
            }
        }
        if total.is_multiple_of(self.link.packet() as u64) {
            // Nothing else tells that a full packet was the last.
            self.link.write(&[])?;
        }
        Ok(is_whole)
    }

    pub fn respond(&mut self, command: &Command, answer: Answer, told: &[u32]) -> io::Result<()> {
        let length = HEADER + size_of_val(told);
        let mut response = Writer(header(
            length as u32,
            Kind::Response,
            answer as u16,
            command,
        ));
        told.iter().for_each(|parameter| response.u32(*parameter));
        self.link.write(&response.0)
    }
}

fn header(length: u32, kind: Kind, code: u16, command: &Command) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.header(Header {
        length,
        kind: kind as u16,
        code,
        transaction: command.transaction,
    });
    writer.0
}
