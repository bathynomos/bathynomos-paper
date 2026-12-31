//! What Paper asks the reader to type for the device and for what is listened to, and
//! not for the books.

use bathynomos_design::text_entry::{Arrangement, Charset, Kind, Limit, Request, TextEntry};

use crate::{audio, tailscale};

/// The longest name of a network, in bytes.
const LONGEST_NAME: usize = 32;
/// The longest text that is looked for, in characters.
const LONGEST_SEARCH: usize = 100;
/// A password of a network has so many characters.
const PASSWORD: (usize, usize) = (8, 63);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Question {
    /// That of a network that does not tell it.
    Network,
    Password {
        network: String,
        /// It may have none, as nothing tells.
        is_hidden: bool,
    },
    /// That of the device on Tailscale, instead of this one.
    Name(String),
    /// What to look for among those of this kind.
    Search(audio::Kind),
}

pub struct Typing {
    pub question: Question,
    pub entry: TextEntry,
}

impl Typing {
    pub fn new(question: Question, arrangement: Arrangement) -> Self {
        let (kind, min_chars, max) = match &question {
            Question::Network => (Kind::Text, 1, Limit::Bytes(LONGEST_NAME)),
            Question::Name(_) => (Kind::Text, 1, Limit::Chars(tailscale::LONGEST_NAME)),
            Question::Search(_) => (Kind::Text, 1, Limit::Chars(LONGEST_SEARCH)),
            Question::Password { is_hidden, .. } => {
                let least = if *is_hidden { 0 } else { PASSWORD.0 };
                (Kind::Password, least, Limit::Chars(PASSWORD.1))
            }
        };
        let charset = match question {
            Question::Network | Question::Search(_) => Charset::Any,
            Question::Password { .. } | Question::Name(_) => Charset::PrintableAscii,
        };
        let text = match &question {
            Question::Name(name) => name.clone(),
            _ => String::new(),
        };
        let request = Request {
            text,
            kind,
            min_chars,
            max,
            charset,
        };
        Self {
            question,
            entry: TextEntry::new(request, arrangement),
        }
    }
}
