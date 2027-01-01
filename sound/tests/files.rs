//! `files/` holds three seconds of a pure note, made with FFmpeg.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use bathynomos_sound::{Decoder, Error, Mark};

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn file(name: &str) -> PathBuf {
    Path::new("tests/files").join(name)
}

fn marks() -> [Mark; 2] {
    [("Un écueil fuyant", 0), ("Le pour et le contre", 1500)].map(|(title, start)| Mark {
        title: Some(title.to_owned()),
        start: Duration::from_millis(start),
    })
}

/// How many pairs of samples are left.
fn count(decoder: &mut Decoder) -> Result<usize> {
    let mut count = 0;
    while let Some(samples) = decoder.next_samples()? {
        count += samples.len();
    }
    Ok(count)
}

#[test]
fn a_book_tells_its_tags_and_its_chapters() -> Result {
    for name in ["book.m4b", "book.mp3"] {
        let mut book = Decoder::open(&file(name))?;
        assert_eq!(book.marks(), marks(), "{name}");
        let tags = book.tags();
        assert_eq!(
            tags.title.as_deref(),
            Some("Vingt mille lieues sous les mers")
        );
        assert_eq!(tags.artist.as_deref(), Some("Jules Verne"));
        assert_eq!(tags.album.as_deref(), Some("Voyages extraordinaires"));
        assert_eq!((tags.disc, tags.number), (Some(1), Some(2)), "{name}");
        let cover = tags.cover.ok_or("it has a cover")?;
        assert!(cover.starts_with(b"\x89PNG"), "{name}");
    }
    Ok(())
}

/// Each of the two places where they can be is enough.
#[test]
fn an_mp4_file_marks_its_chapters_in_either_way() -> Result {
    let whole = fs::read(file("book.m4b"))?;
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("book.m4b");
    for hidden in [b"chpl", b"chap"] {
        let mut book = whole.clone();
        let at = book.windows(4).rposition(|kind| kind == hidden);
        let at = at.ok_or("it has both")?;
        book[at..at + 4].copy_from_slice(b"free");
        fs::write(&path, &book)?;
        assert_eq!(Decoder::open(&path)?.marks(), marks());
    }
    Ok(())
}

#[test]
fn a_book_is_heard_to_its_end_from_any_place() -> Result {
    for name in ["book.m4b", "book.mp3"] {
        let mut book = Decoder::open(&file(name))?;
        let second = book.rate() as usize;
        assert_eq!(second, 22_050);
        // A codec adds silence at both ends.
        let more = second / 5;
        let length = book.length().ok_or("it tells its length")?;
        assert!(length.abs_diff(Duration::from_secs(3)) < Duration::from_millis(200));
        assert!(
            (3 * second..3 * second + more).contains(&count(&mut book)?),
            "{name}"
        );
        book.seek(Duration::from_secs(2))?;
        assert_eq!(book.at(), Duration::from_secs(2));
        assert!(
            (second..second + more).contains(&count(&mut book)?),
            "{name}"
        );
        // The cover and the last title are shorter than the sound.
        book.seek(length - Duration::from_millis(100))?;
        assert!((1..second / 2).contains(&count(&mut book)?), "{name}");
        book.seek(Duration::from_secs(60))?;
        assert_eq!(count(&mut book)?, 0, "{name}");
        book.seek(Duration::ZERO)?;
        assert!(count(&mut book)? >= 3 * second, "{name}");
    }
    Ok(())
}

/// Made with FFmpeg as well. Their note is all in front, where a film has its voices, but
/// that of Opus, which has a left and a right one.
#[cfg(ffmpeg)]
#[test]
fn what_symphonia_does_not_decode_is_heard_with_all_its_channels() -> Result {
    for name in ["book.opus", "aac.m4a", "ac3.m4a", "eac3.m4a", "opus.m4a"] {
        let mut book = Decoder::open(&file(name))?;
        let second = book.rate() as usize;
        let length = book.length().ok_or("it tells its length")?;
        assert!(length.abs_diff(Duration::from_secs(3)) < Duration::from_millis(100));
        let heard = count(&mut book)?;
        assert!(heard.abs_diff(3 * second) < second / 10, "{name}: {heard}");
        book.seek(Duration::ZERO)?;
        assert_eq!(count(&mut book)?, heard, "{name}");
        book.seek(Duration::from_secs(2))?;
        let samples = book.next_samples()?.ok_or("it is not over")?.to_vec();
        for ear in [0, 1] {
            let loudest = samples.iter().map(|pair| pair[ear].unsigned_abs()).max();
            assert!(loudest > Some(1_000), "{name}: {loudest:?}");
        }
        let left = count(&mut book)? + samples.len();
        assert!(left.abs_diff(second) < second / 10, "{name}: {left}");
    }
    Ok(())
}

#[test]
fn a_format_that_nothing_decodes_is_told_from_a_damaged_file() -> Result {
    let mut film = fs::read(file("ac3.m4a"))?;
    let at = film.windows(4).position(|kind| kind == b"ac-3");
    let at = at.ok_or("it tells its format")?;
    film[at..at + 4].copy_from_slice(b"ac-4");
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("film.m4a");
    fs::write(&path, film)?;
    assert!(matches!(Decoder::open(&path), Err(Error::Unsupported)));
    Ok(())
}

/// Two seconds where each sample is its place.
fn wav(ears: u16) -> Vec<u8> {
    let (rate, size) = (8_000_u32, u32::from(ears) * 2);
    let samples = 2 * rate * size;
    let mut file = b"RIFF".to_vec();
    file.extend((36 + samples).to_le_bytes());
    file.extend(b"WAVEfmt ");
    file.extend(16_u32.to_le_bytes());
    file.extend([1, ears].map(u16::to_le_bytes).concat());
    file.extend([rate, rate * size].map(u32::to_le_bytes).concat());
    file.extend([ears * 2, 16].map(u16::to_le_bytes).concat());
    file.extend(b"data");
    file.extend(samples.to_le_bytes());
    for place in 0..(2 * rate) as i16 {
        for ear in 0..ears as i16 {
            file.extend((place + ear).to_le_bytes());
        }
    }
    file
}

#[test]
fn the_samples_are_those_of_the_place_and_for_two_ears() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("places.wav");
    for ears in [1, 2] {
        fs::write(&path, wav(ears))?;
        let mut places = Decoder::open(&path)?;
        places.seek(Duration::from_millis(1250))?;
        let samples = places.next_samples()?.ok_or("it is not over")?.to_vec();
        assert_eq!(samples[0], [10_000, 10_000 + ears as i16 - 1]);
        let left = 6_000 - samples.len();
        assert_eq!(count(&mut places)?, left);
        assert_eq!(places.at(), Duration::from_secs(2));
    }
    Ok(())
}

#[test]
fn what_is_not_sound_is_refused_and_what_is_cut_short_is_heard() -> Result {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("file.mp3");
    fs::write(&path, "Longtemps, je me suis couché de bonne heure.")?;
    assert!(matches!(
        Decoder::open(&path),
        Err(Error::Unreadable(_) | Error::Io(_))
    ));
    let whole = fs::read(file("book.mp3"))?;
    fs::write(&path, &whole[..whole.len() / 2])?;
    assert!(count(&mut Decoder::open(&path)?)? > 0);
    // The end of an M4B may be what describes it.
    let whole = fs::read(file("book.m4b"))?;
    for end in (0..whole.len()).step_by(97) {
        fs::write(&path, &whole[..end])?;
        if let Ok(mut book) = Decoder::open(&path) {
            count(&mut book).ok();
        }
    }
    Ok(())
}
