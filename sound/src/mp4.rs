//! What Symphonia does not read of an MP4 file, such as an M4B: its chapters. They are in
//! one of two places: a track of text that the one of sound refers to, or a list that
//! holds 255 at most.

use std::io::{self, Read, Seek, SeekFrom};
use std::time::Duration;

use symphonia::core::io::MediaSource;

use crate::Stream;

/// Where a chapter starts, as a file marks it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Mark {
    pub title: Option<String>,
    pub start: Duration,
}

/// The description of a day of sound takes a few of them.
const MOST_BYTES: u64 = 64 << 20;
const MOST_MARKS: usize = 10_000;
/// The list counts tenths of a microsecond.
const LIST_UNIT: u64 = 100;

/// What the description of an MP4 file tells.
#[derive(Default)]
pub struct Told {
    /// In order.
    pub marks: Vec<Mark>,
    /// Where the kinds of the tracks that are not of sound are written.
    others: Vec<u64>,
}

/// Another file, or one whose description is damaged, tells nothing.
pub fn read(file: &mut (impl Read + Seek)) -> io::Result<Told> {
    let Some((start, movie)) = movie(file)? else {
        return Ok(Told::default());
    };
    let mut marks = match track(&movie) {
        Some(track) => read_track(file, &track)?,
        None => Vec::new(),
    };
    if marks.is_empty() {
        marks = list(&movie).unwrap_or_default();
    }
    marks.sort_by_key(|mark| mark.start);
    let mut others = Vec::new();
    let mut at = start;
    for (kind, body) in Boxes(&movie) {
        let what = inside(body, &[b"mdia", b"hdlr"]).and_then(|it| it.get(8..12));
        if kind == b"trak" && what != Some(b"soun") {
            others.push(at + 4);
        }
        at += 8 + body.len() as u64;
    }
    Ok(Told { marks, others })
}

/// A file where only the tracks of sound are seen: a cover and chapters are shorter than
/// it, and Symphonia, which moves all the tracks at once, fails after the end of one.
pub struct Sound {
    file: Box<dyn Stream>,
    length: u64,
    others: Vec<u64>,
    at: u64,
}

impl Sound {
    pub fn new(mut file: Box<dyn Stream>, told: Told) -> io::Result<Self> {
        let length = file.seek(SeekFrom::End(0))?;
        file.rewind()?;
        let others = told.others;
        Ok(Self {
            file,
            length,
            others,
            at: 0,
        })
    }
}

impl Read for Sound {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read(into)?;
        for &other in &self.others {
            for (place, byte) in (other..).zip(b"free") {
                let place = place.checked_sub(self.at).map(|it| it as usize);
                if let Some(place) = place.filter(|place| *place < count) {
                    into[place] = *byte;
                }
            }
        }
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Sound {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.at = self.file.seek(to)?;
        Ok(self.at)
    }
}

impl MediaSource for Sound {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.length)
    }
}

/// What describes the file, and where that is in it.
fn movie(file: &mut (impl Read + Seek)) -> io::Result<Option<(u64, Vec<u8>)>> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut at = 0;
    while at + 8 <= end {
        file.seek(SeekFrom::Start(at))?;
        let mut head = [0; 16];
        file.read_exact(&mut head[..8])?;
        let mut size = u64::from(number(&head[..4]));
        let mut start = 8;
        match size {
            0 => size = end - at,
            1 => {
                file.read_exact(&mut head[8..])?;
                size = long(&head[8..]);
                start = 16;
            }
            _ => {}
        }
        if size < start || size > end - at {
            return Ok(None);
        }
        if &head[4..8] == b"moov" {
            if size > MOST_BYTES {
                return Ok(None);
            }
            let mut movie = Vec::new();
            file.take(size - start).read_to_end(&mut movie)?;
            return Ok(Some((at + start, movie)));
        }
        at += size;
    }
    Ok(None)
}

/// Where the titles of a track of text are, and when each starts.
struct Titles {
    places: Vec<(u64, u32)>,
    starts: Vec<Duration>,
}

fn track(movie: &[u8]) -> Option<Titles> {
    let tracks = || Boxes(movie).filter(|(kind, _)| *kind == b"trak");
    let chapters = tracks().find_map(|(_, track)| inside(track, &[b"tref", b"chap"]))?;
    let (chapters, _) = chapters.as_chunks::<4>();
    tracks().find_map(|(_, track)| {
        let is_long = |header: &[u8]| header.first() == Some(&1);
        let header = inside(track, &[b"tkhd"])?;
        let name = header.get(if is_long(header) { 20 } else { 12 }..)?;
        if !chapters.contains(name.first_chunk()?) {
            return None;
        }
        let media = inside(track, &[b"mdia"])?;
        // Another one may hold a picture for each chapter.
        let what = inside(media, &[b"hdlr"])?.get(8..12)?;
        if what != b"text" && what != b"sbtl" {
            return None;
        }
        let header = inside(media, &[b"mdhd"])?;
        let scale = header.get(if is_long(header) { 20 } else { 12 }..)?;
        let scale = u64::from(number(scale.get(..4)?)).max(1);
        titles(inside(media, &[b"minf", b"stbl"])?, scale)
    })
}

fn titles(table: &[u8], scale: u64) -> Option<Titles> {
    let sizes = inside(table, &[b"stsz"])?;
    let (same, count) = (number(sizes.get(4..8)?), number(sizes.get(8..12)?));
    let count = (count as usize).min(MOST_MARKS);
    let mut sizes = numbers::<1>(sizes.get(12..)?).map(|[size]| size);
    let mut size = || if same == 0 { sizes.next() } else { Some(same) };

    let mut starts = Vec::new();
    let mut time = 0_u64;
    for [many, lasts] in entries::<2>(inside(table, &[b"stts"])?)? {
        for _ in 0..many {
            if starts.len() == count {
                break;
            }
            let part = Duration::from_secs(time / scale);
            starts.push(part + Duration::from_nanos(time % scale * 1_000_000_000 / scale));
            time = time.saturating_add(lasts.into());
        }
    }

    let offsets: Vec<u64> = if let Some(offsets) = inside(table, &[b"stco"]) {
        let offsets = entries::<1>(offsets)?;
        offsets.map(|[offset]| offset.into()).collect()
    } else {
        let offsets = entries::<2>(inside(table, &[b"co64"])?)?;
        let offsets = offsets.map(|[high, low]| u64::from(high) << 32 | u64::from(low));
        offsets.collect()
    };
    let groups: Vec<_> = entries::<3>(inside(table, &[b"stsc"])?)?.collect();
    let mut places = Vec::new();
    for (chunk, mut offset) in (1..).zip(offsets) {
        // The last group that starts before this chunk is its own.
        let group = groups.iter().rfind(|[first, ..]| *first <= chunk)?;
        for _ in 0..group[1] {
            if places.len() == count {
                return Some(Titles { places, starts });
            }
            let size = size()?;
            places.push((offset, size));
            offset = offset.checked_add(size.into())?;
        }
    }
    Some(Titles { places, starts })
}

fn read_track(file: &mut (impl Read + Seek), track: &Titles) -> io::Result<Vec<Mark>> {
    let end = file.seek(SeekFrom::End(0))?;
    let mut marks = Vec::new();
    for (&(place, size), &start) in track.places.iter().zip(&track.starts) {
        if place.saturating_add(size.into()) > end || size < 2 {
            return Ok(Vec::new());
        }
        file.seek(SeekFrom::Start(place))?;
        let mut length = [0; 2];
        file.read_exact(&mut length)?;
        // What follows the title tells its encoding again.
        let length = u32::from(u16::from_be_bytes(length)).min(size - 2);
        let mut title = Vec::new();
        file.take(length.into()).read_to_end(&mut title)?;
        marks.push(Mark {
            title: text(&title),
            start,
        });
    }
    Ok(marks)
}

fn list(movie: &[u8]) -> Option<Vec<Mark>> {
    let list = inside(movie, &[b"udta", b"chpl"])?;
    // Those of the first version have no four bytes before their number.
    let mut left = list.get(if list.first()? == &0 { 5 } else { 9 }..)?;
    let count = *list.get(if list.first()? == &0 { 4 } else { 8 })?;
    let mut marks = Vec::new();
    for _ in 0..count {
        let start = long(left.get(..8)?).saturating_mul(LIST_UNIT);
        let length = usize::from(*left.get(8)?);
        marks.push(Mark {
            title: text(left.get(9..9 + length)?),
            start: Duration::from_nanos(start),
        });
        left = &left[9 + length..];
    }
    Some(marks)
}

fn text(bytes: &[u8]) -> Option<String> {
    let text = if let Some(wide) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let units = wide.as_chunks().0.iter().copied().map(u16::from_be_bytes);
        char::decode_utf16(units)
            .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    };
    let text = text.trim_matches(|letter: char| letter.is_whitespace() || letter == '\0');
    (!text.is_empty()).then(|| text.to_owned())
}

/// The boxes that follow each other in these bytes, by kind.
struct Boxes<'a>(&'a [u8]);

impl<'a> Iterator for Boxes<'a> {
    type Item = (&'a [u8; 4], &'a [u8]);

    fn next(&mut self) -> Option<Self::Item> {
        let size = number(self.0.get(..4)?) as usize;
        let kind = self.0.get(4..)?.first_chunk()?;
        // One that is too long to be told in four bytes is not in a description.
        let (this, rest) = self.0.split_at_checked(size.max(8))?;
        self.0 = rest;
        Some((kind, &this[8..]))
    }
}

/// The first box of these kinds, each in the one before.
fn inside<'a>(within: &'a [u8], kinds: &[&[u8; 4]]) -> Option<&'a [u8]> {
    kinds.iter().try_fold(within, |within, kind| {
        Boxes(within).find_map(|(this, body)| (this == *kind).then_some(body))
    })
}

/// The rows of a table, of `N` numbers each.
fn entries<const N: usize>(table: &[u8]) -> Option<impl Iterator<Item = [u32; N]>> {
    let count = number(table.get(4..8)?);
    Some(numbers(&table[8..]).take(count as usize))
}

fn numbers<const N: usize>(bytes: &[u8]) -> impl Iterator<Item = [u32; N]> {
    let rows = bytes.as_chunks().0.as_chunks().0.iter();
    rows.map(|row: &[[u8; 4]; N]| row.map(u32::from_be_bytes))
}

fn number(bytes: &[u8]) -> u32 {
    bytes
        .iter()
        .take(4)
        .fold(0, |number, byte| number << 8 | u32::from(*byte))
}

fn long(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .take(8)
        .fold(0, |number, byte| number << 8 | u64::from(*byte))
}
