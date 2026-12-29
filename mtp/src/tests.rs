//! A computer, which sends and reads packets kept in memory.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::error::Error;
use std::fs;
use std::io;

use tempfile::TempDir;

use crate::codes::{Answer, Format, Operation, Property};
use crate::wire::{HEADER, Header, Kind, Reader, Writer};
use crate::{Identity, Link, News, Share, serve};

type Done = Result<(), Box<dyn Error>>;

const PACKET: usize = 512;
const STORAGE: u32 = 0x0001_0001;
const TOP: u32 = u32::MAX;
/// Where the name of a file is in what tells about it.
const NAME: usize = 52;

/// What the computer sends at once, which ends with a packet that is not full, or its
/// giving up.
type Sent = Result<Vec<u8>, io::ErrorKind>;

#[derive(Default)]
struct Cable {
    sent: VecDeque<Sent>,
    received: Vec<Vec<u8>>,
}

impl Link for Cable {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        assert!(buffer.len().is_multiple_of(PACKET));
        let Some(sent) = self.sent.pop_front() else {
            return Err(io::ErrorKind::UnexpectedEof.into());
        };
        let mut sent = sent?;
        let count = sent.len().min(buffer.len());
        buffer[..count].copy_from_slice(&sent[..count]);
        let is_given_up = matches!(self.sent.front(), Some(Err(_)));
        if count == buffer.len() && !(count == sent.len() && is_given_up) {
            // Nothing more is a packet too.
            self.sent.push_front(Ok(sent.split_off(count)));
        }
        Ok(count)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        // The computer does not read before the device took all that it sent.
        let left = self.sent.front().and_then(|sent| sent.as_ref().ok());
        assert!(!left.is_some_and(Vec::is_empty));
        self.received.push(bytes.to_vec());
        Ok(())
    }

    fn packet(&self) -> usize {
        PACKET
    }
}

fn container(kind: Kind, code: u16, transaction: u32, body: &[u8]) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.header(Header {
        length: (HEADER + body.len()) as u32,
        kind: kind as u16,
        code,
        transaction,
    });
    writer.0.extend(body);
    writer.0
}

#[derive(Default)]
struct Computer {
    cable: Cable,
    transaction: u32,
}

impl Computer {
    fn new() -> Self {
        let mut computer = Self::default();
        computer.ask(Operation::OpenSession, &[1]);
        computer
    }

    fn ask(&mut self, operation: Operation, parameters: &[u32]) -> &mut Self {
        self.transaction += 1;
        let body: Vec<u8> = parameters.iter().flat_map(|it| it.to_le_bytes()).collect();
        let command = container(Kind::Command, operation as u16, self.transaction, &body);
        self.cable.sent.push_back(Ok(command));
        self
    }

    fn give(&mut self, body: &[u8]) -> &mut Self {
        let data = container(Kind::Data, 0, self.transaction, body);
        self.cable.sent.push_back(Ok(data));
        self
    }

    fn announce(&mut self, folder: u32, format: Format, name: &str, size: u32) -> &mut Self {
        let mut info = Writer::default();
        info.u32(STORAGE);
        info.u16(format as u16);
        info.u16(0);
        info.u32(size);
        info.0.resize(NAME, 0);
        info.text(name);
        (0..3).for_each(|_| info.text(""));
        self.ask(Operation::SendObjectInfo, &[STORAGE, folder])
            .give(&info.0)
    }

    fn copy(&mut self, folder: u32, name: &str, body: &[u8]) -> &mut Self {
        self.announce(folder, Format::File, name, body.len() as u32);
        self.ask(Operation::SendObject, &[]).give(body)
    }

    /// Plugs it in, and returns what it was answered.
    fn talk(self, drive: &TempDir) -> (Vec<Told>, Vec<News>) {
        let share = Share {
            root: drive.path().to_owned(),
            hidden: vec!["system".to_owned()],
        };
        let identity = Identity {
            name: "Paper".to_owned(),
            maker: "BathynomOS".to_owned(),
            version: "1".to_owned(),
            serial: "2".to_owned(),
        };
        let (mut cable, news) = (self.cable, RefCell::new(Vec::new()));
        let hear = |it| news.borrow_mut().push(it);
        let error = serve(&mut cable, &share, &identity, hear);
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
        let mut told = Vec::new();
        let mut data = Vec::new();
        for bytes in &cable.received {
            match Header::read(bytes) {
                Some(header) if header.kind == Kind::Response as u16 => {
                    assert_eq!(header.length as usize, bytes.len());
                    told.push(Told {
                        answer: header.code,
                        parameters: numbers(&bytes[HEADER..]),
                        data: std::mem::take(&mut data),
                    });
                }
                _ => data.extend(bytes),
            }
        }
        (told, news.into_inner())
    }
}

#[derive(Debug)]
struct Told {
    answer: u16,
    parameters: Vec<u32>,
    data: Vec<u8>,
}

impl Told {
    fn is(&self, answer: Answer) -> bool {
        self.answer == answer as u16
    }

    fn body(&self) -> &[u8] {
        &self.data[HEADER..]
    }
}

fn numbers(bytes: &[u8]) -> Vec<u32> {
    let mut reader = Reader(bytes);
    std::iter::from_fn(|| reader.u32()).collect()
}

fn names(drive: &TempDir) -> io::Result<Vec<String>> {
    let entries = fs::read_dir(drive.path())?;
    let names: io::Result<Vec<_>> = entries.map(|entry| Ok(entry?.file_name())).collect();
    let mut names: Vec<String> = names?
        .into_iter()
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    Ok(names)
}

#[test]
fn a_file_is_copied_whatever_its_size() -> Done {
    let drive = TempDir::new()?;
    // Those that end with a full packet, and those that are longer than what is read at once.
    for size in [0, 1, 500, 501, 1012, 16 * 1024 - 12, 16 * 1024, 100_000] {
        let body: Vec<u8> = (0..size).map(|it| (it % 251) as u8).collect();
        let mut computer = Computer::new();
        computer.copy(TOP, "Book.epub", &body);
        computer.ask(Operation::GetObject, &[1]);
        computer.ask(Operation::GetObjectInfo, &[1]);
        let (told, news) = computer.talk(&drive);
        assert!(told.iter().all(|told| told.is(Answer::Ok)), "{told:?}");
        assert_eq!(told[1].parameters, [STORAGE, TOP, 1]);
        assert_eq!(fs::read(drive.path().join("Book.epub"))?, body);
        assert_eq!(told[3].body(), body);
        let info = told[4].body();
        assert_eq!(numbers(&info[8..12]), [size]);
        let name = Reader(&info[NAME..]).text();
        assert_eq!(name.as_deref(), Some("Book.epub"));
        assert_eq!(news.last(), Some(&News::Settled));
    }
    assert_eq!(names(&drive)?, ["Book.epub"]);
    Ok(())
}

#[test]
fn a_header_may_come_alone() -> Done {
    let drive = TempDir::new()?;
    for size in [4, 500, 512, 513, 16 * 1024, 16 * 1024 + 500] {
        let mut computer = Computer::new();
        computer.announce(TOP, Format::File, "Book.cbz", size);
        computer.ask(Operation::SendObject, &[]);
        let page = vec![7; size as usize];
        let mut data = container(Kind::Data, 0, 3, &page);
        data.truncate(HEADER);
        computer.cable.sent.extend([Ok(data), Ok(page.clone())]);
        computer.ask(Operation::GetStorageIds, &[]);
        let (told, _) = computer.talk(&drive);
        assert_eq!(told.len(), 4);
        assert!(told.iter().all(|told| told.is(Answer::Ok)), "{told:?}");
        assert_eq!(fs::read(drive.path().join("Book.cbz"))?, page);
    }
    Ok(())
}

#[test]
fn a_full_packet_at_the_end_is_followed_by_an_empty_one() -> Done {
    let drive = TempDir::new()?;
    fs::write(drive.path().join("a"), [1; PACKET - HEADER])?;
    let mut computer = Computer::new();
    computer.ask(Operation::GetObjectHandles, &[STORAGE, 0, TOP]);
    computer.ask(Operation::GetObject, &[1]);
    let sent = {
        let share = Share {
            root: drive.path().to_owned(),
            hidden: Vec::new(),
        };
        let identity = Identity {
            name: String::new(),
            maker: String::new(),
            version: String::new(),
            serial: String::new(),
        };
        serve(&mut computer.cable, &share, &identity, |_| {});
        computer.cable.received
    };
    let lengths: Vec<usize> = sent.iter().map(Vec::len).collect();
    assert_eq!(lengths, [12, 20, 12, PACKET, 0, 16]);
    Ok(())
}

#[test]
fn what_is_given_up_leaves_the_former_file() -> Done {
    let drive = TempDir::new()?;
    fs::write(drive.path().join("Book.epub"), "former")?;
    for gone in [io::ErrorKind::Interrupted, io::ErrorKind::ConnectionReset] {
        let mut computer = Computer::new();
        computer.announce(TOP, Format::File, "Book.epub", 100_000);
        computer.ask(Operation::SendObject, &[]);
        let mut data = container(Kind::Data, 0, 3, &[7; 100_000]);
        data.truncate(PACKET);
        computer.cable.sent.extend([Ok(data), Err(gone)]);
        computer.ask(Operation::OpenSession, &[1]);
        let (told, news) = computer.talk(&drive);
        // Once it is gone, it starts from nothing.
        let is_open = gone == io::ErrorKind::Interrupted;
        let answer = if is_open {
            Answer::SessionAlreadyOpen
        } else {
            Answer::Ok
        };
        assert_eq!(told.len(), 3);
        assert!(told[2].is(answer));
        assert_eq!(news.last(), Some(&News::Settled));
        assert_eq!(names(&drive)?, ["Book.epub"]);
        assert_eq!(fs::read(drive.path().join("Book.epub"))?, b"former");
    }
    Ok(())
}

#[test]
fn a_file_that_is_cut_short_is_not_kept() -> Done {
    let drive = TempDir::new()?;
    let mut computer = Computer::new();
    computer.announce(TOP, Format::File, "Book.epub", 9);
    computer.ask(Operation::SendObject, &[]).give(b"short");
    computer
        .ask(Operation::SendObject, &[])
        .give(b"unannounced");
    let (told, _) = computer.talk(&drive);
    assert!(told[2].is(Answer::IncompleteTransfer));
    assert!(told[3].is(Answer::NoValidObjectInfo));
    assert!(names(&drive)?.is_empty());
    Ok(())
}

#[test]
fn what_is_hidden_is_neither_seen_nor_written() -> Done {
    let drive = TempDir::new()?;
    fs::create_dir(drive.path().join("system"))?;
    fs::write(drive.path().join(".hidden"), "")?;
    let mut computer = Computer::new();
    computer.ask(Operation::GetObjectHandles, &[STORAGE, 0, 0]);
    let refused = ["System", ".x", "..", "a/b", "a\\b", "a:b", "", "end."];
    for name in refused {
        computer.copy(TOP, name, b"x");
    }
    computer.announce(TOP, Format::File, "Huge.cbz", u32::MAX);
    computer.ask(Operation::DeleteObject, &[u32::MAX]);
    let (told, _) = computer.talk(&drive);
    assert_eq!(numbers(told[1].body()), [0]);
    for (name, told) in refused.iter().zip(told[2..].chunks(2)) {
        assert!(told[0].is(Answer::AccessDenied), "{name}");
        assert!(told[1].is(Answer::NoValidObjectInfo), "{name}");
    }
    let last = &told[2 + refused.len() * 2..];
    assert!(last[0].is(Answer::ObjectTooLarge));
    assert!(last[1].is(Answer::AccessDenied));
    assert_eq!(names(&drive)?, [".hidden", "system"]);
    Ok(())
}

#[test]
fn folders_are_made_filled_renamed_moved_and_removed() -> Done {
    let drive = TempDir::new()?;
    let mut name = Writer::default();
    name.text("Novels");
    let mut computer = Computer::new();
    computer.announce(TOP, Format::Folder, "Books", 0);
    computer.copy(1, "One.epub", b"one");
    computer.copy(TOP, "Two.epub", b"two");
    let rename = [1, Property::FileName as u32];
    computer
        .ask(Operation::SetObjectPropValue, &rename)
        .give(&name.0);
    computer.ask(Operation::MoveObject, &[3, STORAGE, 1]);
    computer.ask(Operation::GetNumObjects, &[STORAGE, 0, 1]);
    computer.ask(Operation::DeleteObject, &[2]);
    let (told, _) = computer.talk(&drive);
    assert!(told.iter().all(|told| told.is(Answer::Ok)), "{told:?}");
    assert_eq!(told[8].parameters, [2]);
    assert_eq!(names(&drive)?, ["Novels"]);
    let left = fs::read_dir(drive.path().join("Novels"))?.count();
    assert_eq!(left, 1);
    assert_eq!(fs::read(drive.path().join("Novels/Two.epub"))?, b"two");

    // What is there is not lost to what takes its name.
    fs::write(drive.path().join("Two.epub"), "other")?;
    let mut computer = Computer::new();
    computer.ask(Operation::GetObjectHandles, &[STORAGE, 0, 0]);
    let (told, _) = computer.talk(&drive);
    let top = numbers(told[1].body());
    assert_eq!(top, [3, 1, 2, 3]);
    let mut computer = Computer::new();
    computer.ask(Operation::GetObjectHandles, &[STORAGE, 0, 0]);
    computer.ask(Operation::MoveObject, &[3, STORAGE, 0]);
    let (told, _) = computer.talk(&drive);
    assert!(told[2].is(Answer::AccessDenied));
    assert_eq!(fs::read(drive.path().join("Two.epub"))?, b"other");
    Ok(())
}

#[test]
fn all_is_told_at_once_of_what_a_folder_has() -> Done {
    let drive = TempDir::new()?;
    fs::write(drive.path().join("Book.epub"), "book")?;
    let mut computer = Computer::new();
    let size = Property::Size as u32;
    computer.ask(Operation::GetObjectPropList, &[TOP, 0, size, 0, 1]);
    computer.ask(Operation::GetObjectPropList, &[0, 0, TOP, 0, TOP]);
    computer.ask(Operation::GetObjectPropList, &[9, 0, TOP, 0, 0]);
    let (told, _) = computer.talk(&drive);
    let mut reader = Reader(told[1].body());
    assert_eq!((reader.u32(), reader.u32()), (Some(1), Some(1)));
    assert_eq!(reader.u16(), Some(Property::Size as u16));
    assert_eq!(reader.0, [8, 0, 4, 0, 0, 0, 0, 0, 0, 0]);
    let count = Reader(told[2].body()).u32();
    assert_eq!(count, Some(Property::ALL.len() as u32));
    assert!(told[3].is(Answer::InvalidHandle));
    Ok(())
}

#[test]
fn nothing_is_told_before_a_session_is_open() -> Done {
    let drive = TempDir::new()?;
    let mut computer = Computer::default();
    computer.ask(Operation::GetDeviceInfo, &[]);
    computer.ask(Operation::GetStorageIds, &[]);
    computer.copy(TOP, "Book.epub", b"book");
    let (told, _) = computer.talk(&drive);
    assert!(told[0].is(Answer::Ok));
    assert!(told[1].is(Answer::SessionNotOpen));
    assert!(told[2].is(Answer::SessionNotOpen));
    assert!(names(&drive)?.is_empty());
    Ok(())
}

#[test]
fn another_case_is_another_name_only_where_the_drive_says_so() -> Done {
    let drive = TempDir::new()?;
    fs::write(drive.path().join("École.epub"), "mine")?;
    let rename = |name: &str| {
        let mut told = Writer::default();
        told.text(name);
        let mut computer = Computer::new();
        computer.ask(Operation::GetObjectHandles, &[STORAGE, 0, TOP]);
        let parameters = [1, Property::FileName as u32];
        computer
            .ask(Operation::SetObjectPropValue, &parameters)
            .give(&told.0);
        computer.talk(&drive).0
    };
    assert!(rename("école.epub")[2].is(Answer::Ok));
    assert_eq!(names(&drive)?, ["école.epub"]);
    fs::write(drive.path().join("École.epub"), "other")?;
    for name in ["École.epub", "école.epub"] {
        // One of the two is itself, whichever comes first.
        rename(name);
        assert_eq!(names(&drive)?.len(), 2);
    }
    Ok(())
}

#[test]
fn what_a_program_that_ended_was_copying_is_removed() -> Done {
    let drive = TempDir::new()?;
    fs::write(drive.path().join(".bathynomos-paper-coming"), "half")?;
    Computer::new().talk(&drive);
    assert!(names(&drive)?.is_empty());
    Ok(())
}
