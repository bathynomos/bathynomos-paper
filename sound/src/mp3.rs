//! What an MP3 file tells before its sound, which Symphonia does not.

use std::io::{self, Read, Seek, SeekFrom};

/// Where the mark of the encoder may be, at the latest.
const REACH: usize = 64;

/// Whether all its frames are as long as each other, as the mark that encoders put in the
/// first one tells: a place in the sound is then one in the file. Leaves the file at its
/// start.
pub fn is_constant(file: &mut (impl Read + Seek)) -> io::Result<bool> {
    let mut head = [0; 10];
    let mut start = 0;
    if fills(file, &mut head)? && head.starts_with(b"ID3") {
        // Of seven bits each, for none to look like a frame.
        let size = head[6..].iter();
        start = size.fold(0, |size, byte| (size << 7) | u64::from(byte & 0x7f)) + 10;
    }
    file.seek(SeekFrom::Start(start))?;
    let mut frame = [0; REACH];
    let is_frame = fills(file, &mut frame)? && frame[0] == 0xff && frame[1] & 0xe0 == 0xe0;
    file.rewind()?;
    Ok(is_frame && frame.windows(4).any(|it| it == b"Info"))
}

/// False where the file is shorter.
fn fills(file: &mut impl Read, bytes: &mut [u8]) -> io::Result<bool> {
    match file.read_exact(bytes) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(false),
        read => read.map(|()| true),
    }
}

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn the_mark_of_the_encoder_is_found_after_the_tags() -> io::Result<()> {
        let frame = |mark: &[u8]| {
            let mut frame = vec![0xff, 0xfb, 0x50, 0xc4];
            frame.resize(36, 0);
            frame.extend(mark);
            frame.resize(200, 0);
            frame
        };
        let mut tagged = b"ID3\x04\0\0\0\0\x01\x02".to_vec();
        tagged.resize(tagged.len() + 130, 7);
        tagged.extend(frame(b"Info"));
        for (bytes, expected) in [
            (tagged, true),
            (frame(b"Info"), true),
            (frame(b"Xing"), false),
            (b"RIFF".to_vec(), false),
        ] {
            assert_eq!(is_constant(&mut Cursor::new(bytes))?, expected);
        }
        Ok(())
    }
}
