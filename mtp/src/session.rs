//! What each command does.

use std::fs::{self, File, Metadata};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use jiff::Timestamp;
use jiff::tz::TimeZone;
use tracing::warn;

use crate::codes::{Answer, FRIENDLY_NAME, Format, Operation, Property, kind};
use crate::objects::{Objects, ROOT};
use crate::pipe::{Command, Pipe};
use crate::wire::{Reader, Writer};
use crate::{Identity, Link, News, Share};

const STORAGE: u32 = 0x0001_0001;
/// All the objects, all the properties or the top of the storage, as it is asked.
const ALL: u32 = u32::MAX;
/// Of what tells about a file, which is a few hundred bytes. Files have no limit.
const MOST_TOLD: usize = 64 * 1024;
/// A file has this name, out of sight, until all of it is there.
pub const COMING: &str = ".bathynomos-paper-coming";
const TELL_EVERY: Duration = Duration::from_secs(1);

/// The file that the computer sends next.
#[derive(Debug, Clone, Copy)]
struct Announced {
    number: u32,
    size: u32,
}

/// What a command gives back, before its answer.
enum Reply {
    Nothing(Vec<u32>),
    Data(Vec<u8>),
    /// This many bytes of a file, from where it is.
    Part(File, u64, Vec<u32>),
}

type Outcome = Result<Reply, Answer>;

impl From<io::Error> for Answer {
    fn from(error: io::Error) -> Self {
        warn!(%error, "the drive refuses");
        match error.kind() {
            io::ErrorKind::NotFound => Self::InvalidHandle,
            io::ErrorKind::StorageFull => Self::StorageFull,
            io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
                Self::AccessDenied
            }
            _ => Self::GeneralError,
        }
    }
}

pub struct Session<'a, L, T> {
    pipe: Pipe<'a, L>,
    identity: &'a Identity,
    tell: T,
    objects: Objects,
    is_open: bool,
    announced: Option<Announced>,
}

impl<'a, L: Link, T: Fn(News)> Session<'a, L, T> {
    pub fn new(link: &'a mut L, share: &Share, identity: &'a Identity, tell: T) -> Self {
        Self {
            pipe: Pipe::new(link),
            identity,
            tell,
            objects: Objects::new(share.root.clone(), share.hidden.clone()),
            is_open: false,
            announced: None,
        }
    }

    /// Until the computer is gone.
    pub fn run(mut self) -> io::Error {
        loop {
            let done = self.pipe.command().and_then(|command| self.obey(&command));
            match done {
                Ok(()) => {}
                // It gave up, and has something else to ask.
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return error,
            }
        }
    }

    fn obey(&mut self, command: &Command) -> io::Result<()> {
        let outcome = match Operation::of(command.code.into()) {
            None => Err(Answer::OperationNotSupported),
            // What comes with these is read before anything is answered.
            Some(Operation::SendObjectInfo) => {
                let told = self.told()?;
                self.check().and_then(|()| self.announce(command, &told))
            }
            Some(Operation::SetObjectPropValue) => {
                let told = self.told()?;
                self.check().and_then(|()| self.rename(command, &told))
            }
            Some(Operation::SendObject) => self.take_file()?,
            Some(operation) => self.answer(operation, command.parameters),
        };
        let (answer, told) = match outcome {
            Ok(Reply::Nothing(told)) => (Answer::Ok, told),
            Ok(Reply::Data(data)) => {
                self.pipe.send(command, data.len() as u64, &*data)?;
                (Answer::Ok, Vec::new())
            }
            Ok(Reply::Part(file, length, told)) => {
                let is_whole = self.pipe.send(command, length, file)?;
                let answer = if is_whole {
                    Answer::Ok
                } else {
                    Answer::IncompleteTransfer
                };
                (answer, told)
            }
            Err(answer) => (answer, Vec::new()),
        };
        self.pipe.respond(command, answer, &told)
    }

    fn check(&self) -> Result<(), Answer> {
        self.is_open.then_some(()).ok_or(Answer::SessionNotOpen)
    }

    /// `None` when it is cut short, or too long to be what it should.
    fn told(&mut self) -> io::Result<Option<Vec<u8>>> {
        let mut told = Vec::new();
        let is_whole = self.pipe.receive(|bytes| {
            if told.len() <= MOST_TOLD {
                told.extend_from_slice(bytes);
            }
        })?;
        Ok(Some(told).filter(|told| is_whole && told.len() <= MOST_TOLD))
    }

    fn answer(&mut self, operation: Operation, parameters: [u32; 5]) -> Outcome {
        let [first, second, third, ..] = parameters;
        if !matches!(operation, Operation::GetDeviceInfo | Operation::OpenSession) {
            self.check()?;
        }
        match operation {
            Operation::GetDeviceInfo => Ok(Reply::Data(self.device())),
            Operation::OpenSession if self.is_open => Err(Answer::SessionAlreadyOpen),
            Operation::OpenSession | Operation::CloseSession => {
                self.is_open = operation == Operation::OpenSession;
                self.announced = None;
                Ok(Reply::Nothing(Vec::new()))
            }
            Operation::GetStorageIds => {
                let mut data = Writer::default();
                data.u32s(&[STORAGE]);
                Ok(Reply::Data(data.0))
            }
            Operation::GetStorageInfo if first != STORAGE => Err(Answer::InvalidStorage),
            Operation::GetStorageInfo => self.storage(),
            Operation::GetNumObjects => {
                let count = self.within(first, second, third)?.len() as u32;
                Ok(Reply::Nothing(vec![count]))
            }
            Operation::GetObjectHandles => {
                let mut data = Writer::default();
                data.u32s(&self.within(first, second, third)?);
                Ok(Reply::Data(data.0))
            }
            Operation::GetObjectInfo => self.object(first),
            Operation::GetObject => self.part(first, 0, u32::MAX),
            Operation::GetPartialObject => self.part(first, second, third),
            // Each file has to be named: none is lost to a single command.
            Operation::DeleteObject if [ROOT, ALL].contains(&first) => Err(Answer::AccessDenied),
            Operation::DeleteObject => {
                self.about(first)?;
                let removed = self.objects.remove(first);
                (self.tell)(News::Settled);
                removed?;
                Ok(Reply::Nothing(Vec::new()))
            }
            Operation::MoveObject if ![0, STORAGE].contains(&second) => Err(Answer::InvalidStorage),
            Operation::MoveObject => {
                let folder = self.folder(third)?;
                let name = self.name(first)?;
                self.go(first, folder, &name)
            }
            Operation::GetDevicePropDesc | Operation::GetDevicePropValue
                if first != FRIENDLY_NAME.into() =>
            {
                Err(Answer::DevicePropertyNotSupported)
            }
            Operation::GetDevicePropDesc => {
                let mut data = Writer::default();
                data.u16(FRIENDLY_NAME);
                data.u16(kind::TEXT);
                data.u8(0);
                data.text(&self.identity.name);
                data.text(&self.identity.name);
                data.u8(0);
                Ok(Reply::Data(data.0))
            }
            Operation::GetDevicePropValue => {
                let mut data = Writer::default();
                data.text(&self.identity.name);
                Ok(Reply::Data(data.0))
            }
            Operation::GetObjectPropsSupported => {
                let mut data = Writer::default();
                data.u16s(Property::ALL.iter().map(|property| *property as u16));
                Ok(Reply::Data(data.0))
            }
            Operation::GetObjectPropDesc => describe(first),
            Operation::GetObjectPropValue => {
                let property = Property::of(second).ok_or(Answer::PropertyNotSupported)?;
                let mut data = Writer::default();
                self.property(&mut data, first, &self.about(first)?, property)?;
                Ok(Reply::Data(data.0))
            }
            Operation::GetObjectPropList => self.properties(parameters),
            Operation::SendObjectInfo | Operation::SendObject | Operation::SetObjectPropValue => {
                Err(Answer::OperationNotSupported)
            }
        }
    }

    fn device(&self) -> Vec<u8> {
        let mut data = Writer::default();
        // The version of the standard, and that of MTP, which is an extension of it.
        data.u16(100);
        data.u32(6);
        data.u16(100);
        data.text("microsoft.com: 1.0;");
        data.u16(0);
        data.u16s(Operation::ALL.iter().map(|operation| *operation as u16));
        // No events, one property, and no pictures to take.
        data.u32(0);
        data.u16s([FRIENDLY_NAME].into_iter());
        data.u32(0);
        data.u16s(Format::ALL.iter().map(|format| *format as u16));
        data.text(&self.identity.maker);
        data.text(&self.identity.name);
        data.text(&self.identity.version);
        data.text(&self.identity.serial);
        data.0
    }

    fn storage(&self) -> Outcome {
        let about = rustix::fs::statvfs(self.objects.root()).map_err(io::Error::from)?;
        let mut data = Writer::default();
        // A drive that stays in the device, with folders, to read and to write.
        data.u16(3);
        data.u16(2);
        data.u16(0);
        data.u64(about.f_blocks * about.f_frsize);
        data.u64(about.f_bavail * about.f_frsize);
        data.u32(u32::MAX);
        data.text(&self.identity.name);
        data.text("");
        Ok(Reply::Data(data.0))
    }

    /// The number of a folder, as the computer names it where it asks for one.
    fn folder(&self, number: u32) -> Result<u32, Answer> {
        match number {
            0 | ALL => Ok(ROOT),
            number if self.objects.is_folder(number) => Ok(number),
            _ => Err(Answer::InvalidParent),
        }
    }

    fn about(&self, number: u32) -> Result<Metadata, Answer> {
        let about = self.objects.about(number).filter(|_| number != ROOT);
        about.ok_or(Answer::InvalidHandle)
    }

    fn name(&self, number: u32) -> Result<String, Answer> {
        let name = self.objects.name(number).ok_or(Answer::InvalidHandle)?;
        Ok(name.to_owned())
    }

    fn within(&mut self, storage: u32, format: u32, folder: u32) -> Result<Vec<u32>, Answer> {
        if ![ALL, STORAGE].contains(&storage) {
            return Err(Answer::InvalidStorage);
        }
        let mut numbers = if folder == 0 {
            self.objects.all(ROOT)?
        } else {
            let folder = self.folder(folder)?;
            self.objects.children(folder)?
        };
        self.keep(&mut numbers, format);
        Ok(numbers)
    }

    /// Those of this format, or of any when it is 0.
    fn keep(&self, numbers: &mut Vec<u32>, wanted: u32) {
        if ![0, ALL].contains(&wanted) {
            numbers.retain(|number| {
                let about = self.objects.about(*number);
                about.is_some_and(|about| format(&about) as u32 == wanted)
            });
        }
    }

    fn object(&self, number: u32) -> Outcome {
        let about = self.about(number)?;
        let mut data = Writer::default();
        data.u32(STORAGE);
        data.u16(format(&about) as u16);
        data.u16(0);
        data.u32(u32::try_from(size(&about)).unwrap_or(u32::MAX));
        // No small picture of it: its format, its sizes, and those of the picture.
        data.u16(0);
        (0..6).for_each(|_| data.u32(0));
        data.u32(self.objects.parent(number).unwrap_or(ROOT));
        // A plain folder, where it is one.
        data.u16(about.is_dir().into());
        data.u32(0);
        data.u32(0);
        data.text(&self.name(number)?);
        data.text("");
        data.text(&modified(&about));
        data.text("");
        Ok(Reply::Data(data.0))
    }

    fn part(&self, number: u32, start: u32, most: u32) -> Outcome {
        if self.about(number)?.is_dir() {
            return Err(Answer::InvalidHandle);
        }
        let path = self.objects.path(number).ok_or(Answer::InvalidHandle)?;
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        file.seek(SeekFrom::Start(start.into()))?;
        let mut length = size.saturating_sub(start.into());
        if most != u32::MAX {
            length = length.min(most.into());
        }
        let told = u32::try_from(length).unwrap_or(u32::MAX);
        Ok(Reply::Part(file, length, vec![told]))
    }

    /// Puts it in this folder with this name, and nothing in its place.
    fn go(&mut self, number: u32, folder: u32, name: &str) -> Outcome {
        self.about(number)?;
        if !self.objects.accepts(folder, name) || !self.objects.go(number, folder, name)? {
            return Err(Answer::AccessDenied);
        }
        (self.tell)(News::Settled);
        Ok(Reply::Nothing(Vec::new()))
    }

    fn rename(&mut self, command: &Command, told: &Option<Vec<u8>>) -> Outcome {
        let [number, property, ..] = command.parameters;
        let property = Property::of(property).ok_or(Answer::PropertyNotSupported)?;
        if property != Property::FileName {
            return Err(Answer::AccessDenied);
        }
        let told = told.as_deref().ok_or(Answer::IncompleteTransfer)?;
        let name = Reader(told).text().ok_or(Answer::InvalidParameter)?;
        let folder = self.objects.parent(number);
        self.go(number, folder.ok_or(Answer::InvalidHandle)?, &name)
    }

    /// What tells of a file comes before it. A folder is made at once.
    fn announce(&mut self, command: &Command, told: &Option<Vec<u8>>) -> Outcome {
        self.announced = None;
        let [storage, folder, ..] = command.parameters;
        if ![0, STORAGE].contains(&storage) {
            return Err(Answer::InvalidStorage);
        }
        let folder = self.folder(folder)?;
        let told = told.as_deref().ok_or(Answer::IncompleteTransfer)?;
        let (format, size, name) = read_info(told).ok_or(Answer::InvalidParameter)?;
        if !self.objects.accepts(folder, &name) || self.objects.is_alias(folder, &name)? {
            return Err(Answer::AccessDenied);
        }
        let number = self.objects.number(folder, &name);
        let there = self.objects.about(number);
        if format == Format::Folder as u16 {
            match there {
                Some(about) if about.is_dir() => {}
                Some(_) => return Err(Answer::AccessDenied),
                None => {
                    let path = self.objects.path(number).ok_or(Answer::InvalidParent)?;
                    fs::create_dir(path)?;
                    (self.tell)(News::Settled);
                }
            }
        } else {
            if there.is_some_and(|about| about.is_dir()) {
                return Err(Answer::AccessDenied);
            }
            // The drive has no larger files, and this is how a computer tells them.
            if size == u32::MAX {
                return Err(Answer::ObjectTooLarge);
            }
            if u64::from(size) > self.room()? {
                return Err(Answer::StorageFull);
            }
            self.announced = Some(Announced { number, size });
        }
        let parent = if folder == ROOT { ALL } else { folder };
        Ok(Reply::Nothing(vec![STORAGE, parent, number]))
    }

    fn room(&self) -> io::Result<u64> {
        let about = rustix::fs::statvfs(self.objects.root())?;
        Ok(about.f_bavail * about.f_frsize)
    }

    fn take_file(&mut self) -> io::Result<Outcome> {
        let announced = self.announced.take().and_then(|announced| {
            let name = self.objects.name(announced.number)?.to_owned();
            Some((announced, name, self.objects.path(announced.number)?))
        });
        let Some((announced, name, path)) = announced else {
            self.pipe.receive(|_| {})?;
            return Ok(Err(Answer::NoValidObjectInfo));
        };
        let total = u64::from(announced.size);
        let mut coming = Coming::new(self.objects.root().join(COMING));
        let mut told = Instant::now();
        let copying = |done| News::Copying {
            name: name.clone(),
            done,
            total,
        };
        (self.tell)(copying(0));
        let received = self.pipe.receive(|bytes| {
            coming.write(bytes);
            if told.elapsed() >= TELL_EVERY {
                told = Instant::now();
                (self.tell)(copying(coming.size));
            }
        });
        let kept = received.map(|is_whole| {
            if is_whole && coming.size == total {
                coming.keep(&path)
            } else {
                Err(Answer::IncompleteTransfer)
            }
        });
        (self.tell)(News::Settled);
        Ok(kept?.map(|()| Reply::Nothing(Vec::new())))
    }

    fn properties(&mut self, parameters: [u32; 5]) -> Outcome {
        let [number, format, wanted, group, depth] = parameters;
        if wanted == 0 && group != 0 {
            return Err(Answer::GroupNotSupported);
        }
        let wanted = match wanted {
            ALL => Property::ALL.to_vec(),
            wanted => vec![Property::of(wanted).ok_or(Answer::PropertyNotSupported)?],
        };
        let mut numbers = match (number, depth) {
            (0 | ALL, 0 | ALL) => self.objects.all(ROOT)?,
            (_, 0) => vec![number],
            (_, 1) => {
                let folder = self.folder(number)?;
                self.objects.children(folder)?
            }
            (_, ALL) => self.objects.all(self.folder(number)?)?,
            _ => return Err(Answer::DepthNotSupported),
        };
        self.keep(&mut numbers, format);
        let (mut data, mut count) = (Writer::default(), 0);
        for number in &numbers {
            // One of many may have gone since they were counted.
            let about = match self.about(*number) {
                Err(_) if numbers.len() > 1 => continue,
                about => about?,
            };
            for property in &wanted {
                data.u32(*number);
                data.u16(*property as u16);
                data.u16(property.kind());
                self.property(&mut data, *number, &about, *property)?;
                count += 1;
            }
        }
        let mut list = Writer::default();
        list.u32(count);
        list.0.extend(data.0);
        Ok(Reply::Data(list.0))
    }

    fn property(
        &self,
        data: &mut Writer,
        number: u32,
        about: &Metadata,
        property: Property,
    ) -> Result<(), Answer> {
        match property {
            Property::Storage => data.u32(STORAGE),
            Property::Format => data.u16(format(about) as u16),
            Property::Protection => data.u16(0),
            Property::Size => data.u64(size(about)),
            Property::FileName | Property::Name => data.text(&self.name(number)?),
            Property::Modified => data.text(&modified(about)),
            Property::Parent => data.u32(self.objects.parent(number).unwrap_or(ROOT)),
            // It is to be the same the next time, which its number is not.
            Property::UniqueId => {
                let mut hasher = DefaultHasher::new();
                self.objects.path(number).hash(&mut hasher);
                data.u128(hasher.finish().into());
            }
        }
        Ok(())
    }
}

fn describe(property: u32) -> Outcome {
    let property = Property::of(property).ok_or(Answer::PropertyNotSupported)?;
    let mut data = Writer::default();
    data.u16(property as u16);
    data.u16(property.kind());
    data.u8((property == Property::FileName).into());
    match property.kind() {
        kind::U16 => data.u16(0),
        kind::U32 => data.u32(0),
        kind::U64 => data.u64(0),
        kind::U128 => data.u128(0),
        _ => data.text(""),
    }
    data.u32(0);
    data.u8(0);
    Ok(Reply::Data(data.0))
}

fn format(about: &Metadata) -> Format {
    if about.is_dir() {
        Format::Folder
    } else {
        Format::File
    }
}

fn size(about: &Metadata) -> u64 {
    if about.is_dir() { 0 } else { about.len() }
}

/// In the time of the device, as the drive has it. Empty where it is not known.
fn modified(about: &Metadata) -> String {
    let at = about
        .modified()
        .ok()
        .and_then(|at| Timestamp::try_from(at).ok());
    at.map_or_else(String::new, |at| {
        let at = at.to_zoned(TimeZone::system());
        at.strftime("%Y%m%dT%H%M%S").to_string()
    })
}

/// The format, the size and the name.
fn read_info(told: &[u8]) -> Option<(u16, u32, String)> {
    let mut reader = Reader(told);
    let (_storage, format, _protection) = (reader.u32()?, reader.u16()?, reader.u16()?);
    let size = reader.u32()?;
    // What tells of its picture, of its folder and of its place in it.
    reader.u16()?;
    for _ in 0..7 {
        reader.u32()?;
    }
    reader.u16()?;
    reader.u32()?;
    reader.u32()?;
    Some((format, size, reader.text()?))
}

/// A file that is not all there yet, and goes away unless it is kept.
struct Coming {
    path: PathBuf,
    file: io::Result<File>,
    size: u64,
}

impl Coming {
    fn new(path: PathBuf) -> Self {
        Self {
            file: File::create(&path),
            path,
            size: 0,
        }
    }

    /// Once the drive has refused some of it, the rest is only counted.
    fn write(&mut self, bytes: &[u8]) {
        self.size += bytes.len() as u64;
        if let Ok(file) = &mut self.file
            && let Err(error) = file.write_all(bytes)
        {
            self.file = Err(error);
        }
    }

    /// In the place of the file that had this name, if there was one.
    fn keep(mut self, path: &Path) -> Result<(), Answer> {
        let file = std::mem::replace(&mut self.file, Err(io::ErrorKind::NotFound.into()))?;
        file.sync_all()?;
        drop(file);
        fs::rename(&self.path, path)?;
        if let Some(folder) = path.parent() {
            File::open(folder)?.sync_all()?;
        }
        Ok(())
    }
}

impl Drop for Coming {
    fn drop(&mut self) {
        // It has another name once it was kept.
        clean(&self.path);
    }
}

/// Removes what came of a file, if there is any.
pub fn clean(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        warn!(%error, "what came of a file stays on the drive");
    }
}
