//! The decoders of FFmpeg that Symphonia does not have. See `ffmpeg.c`.

#![allow(unsafe_code)]

use std::borrow::Cow;
use std::ffi::{CStr, c_char, c_int};
use std::ptr::{self, NonNull};
use std::slice;

use symphonia::core::codecs::audio::AudioCodecParameters;
use symphonia::core::codecs::audio::well_known::{
    CODEC_ID_AAC, CODEC_ID_AC3, CODEC_ID_EAC3, CODEC_ID_OPUS,
};

#[repr(C)]
struct Sound {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn bathynomos_sound_open(
        name: *const c_char,
        rate: c_int,
        about: *const u8,
        size: c_int,
    ) -> Option<NonNull<Sound>>;
    fn bathynomos_sound_decode(
        sound: NonNull<Sound>,
        data: *const u8,
        size: c_int,
        samples: *mut *const i16,
        ears: *mut c_int,
    ) -> c_int;
    fn bathynomos_sound_reset(sound: NonNull<Sound>);
    fn bathynomos_sound_close(sound: NonNull<Sound>);
}

/// What an Opus file tells of itself. An MP4 file, where it has the version 0, writes its
/// numbers the other way round.
fn opus_head(told: &[u8]) -> Cow<'_, [u8]> {
    if told.get(8) != Some(&0) || told.len() < 18 {
        return Cow::Borrowed(told);
    }
    let mut head = told.to_vec();
    head[8] = 1;
    // What to skip at the start, the rate of the recording and its gain.
    for number in [10..12, 12..16, 16..18] {
        head[number].reverse();
    }
    Cow::Owned(head)
}

pub struct Decoder(NonNull<Sound>);

// SAFETY: it is its own, and FFmpeg does not tie it to a thread.
unsafe impl Send for Decoder {}

impl Decoder {
    /// `None` if it does not decode it.
    pub fn open(codec: &AudioCodecParameters) -> Option<Self> {
        let name: &CStr = match codec.codec {
            CODEC_ID_AAC => c"aac",
            CODEC_ID_AC3 => c"ac3",
            CODEC_ID_EAC3 => c"eac3",
            CODEC_ID_OPUS => c"opus",
            _ => return None,
        };
        let rate = codec.sample_rate?.try_into().ok()?;
        let about = codec.extra_data.as_deref().unwrap_or_default();
        let about = match codec.codec {
            CODEC_ID_OPUS => opus_head(about),
            _ => Cow::Borrowed(about),
        };
        let size = about.len().try_into().ok()?;
        // SAFETY: the name ends, `about` has this size, and both are copied.
        unsafe { bathynomos_sound_open(name.as_ptr(), rate, about.as_ptr(), size) }.map(Self)
    }

    /// The samples of a packet, for each ear in turn, and how many ears there are. `None`
    /// if it is damaged.
    pub fn decode(&mut self, packet: &[u8]) -> Option<(&[i16], usize)> {
        let size = packet.len().try_into().ok()?;
        let (mut samples, mut ears) = (ptr::null(), 0);
        // SAFETY: the packet has this size, and is not kept.
        let count = unsafe {
            bathynomos_sound_decode(self.0, packet.as_ptr(), size, &mut samples, &mut ears)
        };
        let (count, ears) = (usize::try_from(count).ok()?, usize::try_from(ears).ok()?);
        if count == 0 {
            return Some((&[], ears));
        }
        // SAFETY: there are as many for each ear, until the next call, which needs `self`.
        Some((
            unsafe { slice::from_raw_parts(samples, count * ears) },
            ears,
        ))
    }

    pub fn reset(&mut self) {
        // SAFETY: it is open until it is dropped.
        unsafe { bathynomos_sound_reset(self.0) }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        // SAFETY: nothing uses it any more.
        unsafe { bathynomos_sound_close(self.0) }
    }
}
