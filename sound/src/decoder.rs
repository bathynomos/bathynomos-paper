use std::io;
use std::mem;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use symphonia::core::codecs::audio::{AudioCodecParameters, AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error as Fault;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{
    Chapter, ChapterGroupItem, MetadataContainer, MetadataOptions, RawValue, StandardTag,
};
use symphonia::core::packet::Packet;
use symphonia::core::units::{Time, TimeBase, Timestamp};
use symphonia::default::{get_codecs, get_probe};

#[cfg(ffmpeg)]
use crate::ffmpeg;
use crate::mp4::{self, Mark, Sound};
use crate::{Leave, Source, mp3};

/// A file whose packets are damaged one after the other is not one of sound.
const MOST_DAMAGED: usize = 100;

/// A codec needs what comes before a place to tell it well: Opus asks for the most.
const LEAD: Duration = Duration::from_millis(80);

#[derive(Debug)]
pub enum Error {
    Io(io::Error),
    /// It is sound, in a format that nothing here decodes.
    Unsupported,
    /// It is not sound, or it is damaged.
    Unreadable(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => error.fmt(f),
            Self::Unsupported => f.write_str("nothing decodes this format"),
            Self::Unreadable(why) => why.fmt(f),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<Fault> for Error {
    fn from(fault: Fault) -> Self {
        match fault {
            Fault::IoError(error) => Self::Io(error),
            other => Self::Unreadable(other.to_string()),
        }
    }
}

/// What a file tells of itself.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Tags {
    pub title: Option<String>,
    /// The book, the podcast or the record that it is a part of.
    pub album: Option<String>,
    pub artist: Option<String>,
    pub album_artist: Option<String>,
    pub disc: Option<u64>,
    pub number: Option<u64>,
    /// An encoded picture.
    pub cover: Option<Vec<u8>>,
}

/// What makes samples of packets.
enum Codec {
    Symphonia(Box<dyn AudioDecoder>),
    #[cfg(ffmpeg)]
    Ffmpeg(ffmpeg::Decoder),
}

impl Codec {
    fn of(codec: &AudioCodecParameters) -> Result<Self, Error> {
        let options = AudioDecoderOptions::default();
        if let Ok(decoder) = get_codecs().make_audio_decoder(codec, &options) {
            return Ok(Self::Symphonia(decoder));
        }
        #[cfg(ffmpeg)]
        if let Some(decoder) = ffmpeg::Decoder::open(codec) {
            return Ok(Self::Ffmpeg(decoder));
        }
        Err(Error::Unsupported)
    }

    /// Puts there the samples of a packet, for each ear in turn. Tells how many ears there
    /// are.
    fn decode(&mut self, packet: &Packet, into: &mut Vec<i16>) -> Result<usize, Fault> {
        match self {
            Self::Symphonia(decoder) => {
                let samples = decoder.decode(packet)?;
                into.resize(samples.samples_interleaved(), 0);
                samples.copy_to_slice_interleaved(into);
                Ok(samples.num_planes())
            }
            #[cfg(ffmpeg)]
            Self::Ffmpeg(decoder) => {
                let told = decoder.decode(&packet.data);
                let (samples, ears) = told.ok_or(Fault::DecodeError("damaged packet"))?;
                // What the encoder added before the sound and after it.
                let [before, after] =
                    [packet.trim_start, packet.trim_end].map(|added| added.get() as usize * ears);
                let end = samples.len().saturating_sub(after);
                into.clear();
                into.extend_from_slice(&samples[before.min(end)..end]);
                Ok(ears)
            }
        }
    }

    fn reset(&mut self) {
        match self {
            Self::Symphonia(decoder) => decoder.reset(),
            #[cfg(ffmpeg)]
            Self::Ffmpeg(decoder) => decoder.reset(),
        }
    }
}

/// A file of sound, from which samples come one packet after the other.
pub struct Decoder {
    source: Arc<dyn Source>,
    leave: Leave,
    format: Box<dyn FormatReader>,
    codec: Codec,
    track: u32,
    /// How long a unit of the time of its packets is.
    base: TimeBase,
    rate: u32,
    length: Option<Duration>,
    marks: Vec<Mark>,
    /// How a place is gone to: over all that is before it, unless its own is known.
    way: SeekMode,
    /// Where the next samples are.
    at: Duration,
    /// Those before this place are not wanted.
    from: Duration,
    /// Not known to go back from its end, which Symphonia does not in an MP4 file.
    is_over: bool,
    /// Those of a packet, as it has them.
    packet: Vec<i16>,
    /// The same, for two ears.
    pair: Vec<[i16; 2]>,
}

impl Decoder {
    pub fn open(path: &Path) -> Result<Self, Error> {
        Self::of(Arc::new(path.to_owned()), Leave::default())
    }

    /// Reads it until it is asked to leave.
    pub fn of(source: Arc<dyn Source>, leave: Leave) -> Result<Self, Error> {
        let mut file = source.open(&leave)?;
        let mut mp4 = mp4::read(&mut file)?;
        let marks = mem::take(&mut mp4.marks);
        let way = if mp3::is_constant(&mut file)? {
            SeekMode::Coarse
        } else {
            SeekMode::Accurate
        };
        let mut hint = Hint::new();
        if let Some(extension) = source.extension() {
            hint.with_extension(extension);
        }
        let sound = MediaSourceStream::new(Box::new(Sound::new(file, mp4)?), Default::default());
        let options = FormatOptions::default();
        let format = get_probe().probe(&hint, sound, options, MetadataOptions::default())?;
        // A format that Symphonia does not know is not told as one of sound.
        let track = format.default_track(TrackType::Audio);
        let track = track.ok_or(Error::Unsupported)?;
        let codec = track.codec_params.as_ref().and_then(|it| it.audio());
        let codec = codec.ok_or(Error::Unsupported)?;
        let nothing = || Error::Unreadable("it does not tell its rate".to_owned());
        let rate = codec.sample_rate.ok_or_else(nothing)?;
        let codec = Codec::of(codec)?;
        let base = track.time_base.or_else(|| TimeBase::try_from_recip(rate));
        let base = base.ok_or_else(nothing)?;
        let length = match (track.duration, track.num_frames) {
            (Some(length), _) => base.calc_duration(length).map(since_start),
            (None, Some(frames)) => Some(frames_last(frames, rate)),
            (None, None) => None,
        };
        let mut told = Vec::new();
        collect(format.chapters().map_or(&[], |all| &all.items), &mut told);
        Ok(Self {
            source,
            leave,
            track: track.id,
            base,
            rate,
            length,
            marks: if marks.is_empty() { told } else { marks },
            way,
            at: Duration::ZERO,
            from: Duration::ZERO,
            is_over: false,
            packet: Vec::new(),
            pair: Vec::new(),
            codec,
            format,
        })
    }

    /// How many samples there are in a second.
    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn length(&self) -> Option<Duration> {
        self.length
    }

    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    /// Where the next samples are.
    pub fn at(&self) -> Duration {
        self.at
    }

    pub fn tags(&mut self) -> Tags {
        let mut tags = Tags::default();
        let mut metadata = self.format.metadata();
        if let Some(told) = metadata.skip_to_latest() {
            tags.take(&told.media);
            let own = told.per_track.iter();
            let own = own.filter(|its| its.track_id == u64::from(self.track));
            own.for_each(|its| tags.take(&its.metadata));
        }
        tags
    }

    /// The next samples are those of this place, or the end if it is after it.
    pub fn seek(&mut self, to: Duration) -> Result<(), Error> {
        if mem::take(&mut self.is_over) {
            *self = Self::of(Arc::clone(&self.source), self.leave.clone())?;
        }
        if let Some(length) = self.length.filter(|length| to >= *length) {
            (self.at, self.is_over) = (length, true);
            return Ok(());
        }
        let time =
            Time::try_from_nanos_u128(to.saturating_sub(LEAD).as_nanos()).unwrap_or_default();
        let to_time = SeekTo::Time {
            time,
            track_id: Some(self.track),
        };
        self.format.seek(self.way, to_time)?;
        self.codec.reset();
        (self.at, self.from) = (to, to);
        Ok(())
    }

    /// The next samples, for the left ear and the right one. `None` once it is over.
    pub fn next_samples(&mut self) -> Result<Option<&[[i16; 2]]>, Error> {
        if self.is_over {
            return Ok(None);
        }
        let mut damaged = 0;
        loop {
            let packet = match self.format.next_packet() {
                Ok(Some(packet)) => packet,
                // Another recording may follow in the same file, which is not read.
                Ok(None) | Err(Fault::ResetRequired) => break,
                // One that was cut short is heard as far as it goes.
                Err(Fault::IoError(error)) if error.kind() == io::ErrorKind::UnexpectedEof => break,
                Err(fault) => return Err(fault.into()),
            };
            if packet.track_id != self.track {
                continue;
            }
            let start = self.place(packet.pts);
            let ears = match self.codec.decode(&packet, &mut self.packet) {
                Ok(ears) => ears,
                Err(Fault::DecodeError(why)) => {
                    damaged += 1;
                    if damaged == MOST_DAMAGED {
                        return Err(Error::Unreadable(why.to_owned()));
                    }
                    continue;
                }
                Err(fault) => return Err(fault.into()),
            };
            self.pair.clear();
            if ears > 0 {
                let both = self.packet.chunks_exact(ears);
                // The first two of more are the left and the right.
                self.pair
                    .extend(both.map(|all| [all[0], all[1.min(ears - 1)]]));
            }
            let end = start + frames_last(self.pair.len() as u64, self.rate);
            if end <= self.from {
                continue;
            }
            let early = self.from.saturating_sub(start).as_secs_f64() * f64::from(self.rate);
            let early = (early as usize).min(self.pair.len());
            self.at = end;
            return Ok(Some(&self.pair[early..]));
        }
        self.is_over = true;
        Ok(None)
    }

    fn place(&self, at: Timestamp) -> Duration {
        self.base.calc_time(at).map_or(self.at, since_start)
    }
}

impl Tags {
    /// What was told first stays.
    fn take(&mut self, told: &MetadataContainer) {
        for tag in told.tags.iter().filter_map(|tag| tag.std.as_ref()) {
            let (place, text) = match tag {
                StandardTag::TrackTitle(text) => (&mut self.title, text),
                StandardTag::Album(text) => (&mut self.album, text),
                StandardTag::Artist(text) => (&mut self.artist, text),
                StandardTag::AlbumArtist(text) => (&mut self.album_artist, text),
                StandardTag::TrackNumber(number) => {
                    self.number.get_or_insert(*number);
                    continue;
                }
                StandardTag::DiscNumber(number) => {
                    self.disc.get_or_insert(*number);
                    continue;
                }
                _ => continue,
            };
            if place.is_none() && !text.trim().is_empty() {
                *place = Some(text.trim().to_owned());
            }
        }
        if self.cover.is_none() {
            self.cover = told.visuals.first().map(|cover| cover.data.to_vec());
        }
    }
}

fn collect(told: &[ChapterGroupItem], marks: &mut Vec<Mark>) {
    for item in told {
        match item {
            ChapterGroupItem::Group(group) => collect(&group.items, marks),
            ChapterGroupItem::Chapter(chapter) => marks.push(Mark {
                title: title(chapter),
                start: since_start(chapter.start_time),
            }),
        }
    }
}

fn title(chapter: &Chapter) -> Option<String> {
    let mut tags = chapter.tags.iter();
    tags.find_map(|tag| match (&tag.std, &tag.raw.value) {
        (Some(StandardTag::ChapterTitle(title) | StandardTag::TrackTitle(title)), _) => {
            Some(title.trim().to_owned())
        }
        (None, RawValue::String(title)) if tag.raw.key == "TIT2" => Some(title.trim().to_owned()),
        _ => None,
    })
}

/// What comes before the first sample is not heard.
fn since_start(time: Time) -> Duration {
    let nanos = u64::try_from(time.as_nanos()).unwrap_or_default();
    Duration::from_nanos(nanos)
}

fn frames_last(frames: u64, rate: u32) -> Duration {
    Duration::from_secs_f64(frames as f64 / f64::from(rate.max(1)))
}
