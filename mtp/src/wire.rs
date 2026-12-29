//! How the values are written: little endian, and the text in UTF-16 with its length.

/// The length, the type, the code and the number of the transaction.
pub const HEADER: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Command = 1,
    Data = 2,
    Response = 3,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    /// With the header.
    pub length: u32,
    pub kind: u16,
    pub code: u16,
    pub transaction: u32,
}

impl Header {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let mut reader = Reader(bytes);
        let header = Self {
            length: reader.u32()?,
            kind: reader.u16()?,
            code: reader.u16()?,
            transaction: reader.u32()?,
        };
        (header.length as usize >= HEADER).then_some(header)
    }
}

/// Reads one value after the other, and `None` once there is not enough left.
pub struct Reader<'a>(pub &'a [u8]);

impl Reader<'_> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let (value, rest) = self.0.split_first_chunk()?;
        self.0 = rest;
        Some(*value)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take::<1>().map(|[it]| it)
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take().map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_le_bytes)
    }

    pub fn text(&mut self) -> Option<String> {
        let count = self.u8()?;
        let units: Option<Vec<u16>> = (0..count).map(|_| self.u16()).collect();
        let mut units = units?;
        // The length counts the zero at the end.
        units.pop_if(|last| *last == 0);
        String::from_utf16(&units).ok()
    }
}

#[derive(Debug, Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn header(&mut self, header: Header) {
        self.u32(header.length);
        self.u16(header.kind);
        self.u16(header.code);
        self.u32(header.transaction);
    }

    pub fn u8(&mut self, value: u8) {
        self.0.push(value);
    }

    pub fn u16(&mut self, value: u16) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn u32(&mut self, value: u32) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn u64(&mut self, value: u64) {
        self.0.extend(value.to_le_bytes());
    }

    pub fn u128(&mut self, value: u128) {
        self.0.extend(value.to_le_bytes());
    }

    /// Cut to the most that the length can tell.
    pub fn text(&mut self, text: &str) {
        let mut units: Vec<u16> = Vec::new();
        for letter in text.chars() {
            if units.len() + letter.len_utf16() >= usize::from(u8::MAX) {
                break;
            }
            units.extend_from_slice(letter.encode_utf16(&mut [0; 2]));
        }
        if units.is_empty() {
            return self.u8(0);
        }
        units.push(0);
        self.u8(units.len() as u8);
        units.into_iter().for_each(|unit| self.u16(unit));
    }

    pub fn u16s(&mut self, values: impl ExactSizeIterator<Item = u16>) {
        self.u32(values.len() as u32);
        values.for_each(|value| self.u16(value));
    }

    pub fn u32s(&mut self, values: &[u32]) {
        self.u32(values.len() as u32);
        values.iter().for_each(|value| self.u32(*value));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_read_as_it_was_written() {
        for text in ["", "Vingt mille lieues.epub", "漫画 🐚.cbz"] {
            let mut writer = Writer::default();
            writer.text(text);
            let mut reader = Reader(&writer.0);
            assert_eq!(reader.text().as_deref(), Some(text));
            assert!(reader.0.is_empty());
        }
    }

    #[test]
    fn a_long_text_is_cut_between_two_letters() {
        let mut writer = Writer::default();
        writer.text(&"🐚".repeat(200));
        let text = Reader(&writer.0).text().unwrap_or_default();
        assert_eq!(text, "🐚".repeat(127));
    }

    #[test]
    fn what_is_cut_short_is_refused() {
        assert_eq!(Reader(&[3, 65, 0, 66]).text(), None);
        assert_eq!(Header::read(&[12, 0, 0, 0, 1, 0]), None);
        assert_eq!(Header::read(&[4, 0, 0, 0, 1, 0, 1, 16, 0, 0, 0, 0]), None);
    }
}
