//! The servers that only have something to listen to, for the shelves to link them as they
//! link those of the books.

use std::path::Path;
use std::sync::Arc;

use bathynomos_audio_core::server::account::{self, Account, Found, Password};
use bathynomos_audio_core::server::keys::Keyring;
use bathynomos_audio_core::server::{self as audio, audiobookshelf};
use bathynomos_kit::http;
use bathynomos_reader_core::server::{Error, Guest, Result};
use serde_json::Value;
use ureq::Agent;

/// The keys of the servers of audio, which change all the time: whoever asks these shares
/// them.
pub fn keys(kept: &Path) -> Keyring {
    Keyring::new(kept.join("keys"))
}

/// Speaks to an Audiobookshelf.
pub struct Audiobookshelf {
    keys: Keyring,
}

impl Audiobookshelf {
    pub fn new(keys: Keyring) -> Self {
        Self { keys }
    }
}

/// The account that a server without books was linked with.
pub fn account_of(key: &Value) -> Option<Account> {
    serde_json::from_value(key.clone()).ok()
}

fn error(error: audio::Error) -> Error {
    match error {
        audio::Error::Http(error) => error.into(),
        // It leaves its listeners to another service.
        audio::Error::NoTokens => Error::Refused,
        error => Error::Failed(ureq::Error::Other(Box::new(error))),
    }
}

impl Guest for Audiobookshelf {
    fn answers(&self, address: &str, agent: &Agent) -> Result<Option<String>> {
        match audiobookshelf::at(address, agent) {
            Ok(found) => Ok(Some(found.address)),
            Err(http::Error::AnotherServer | http::Error::Missing) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn sign_in(&self, address: &str, name: &str, password: &str, agent: &Agent) -> Result<Value> {
        let found = Found::Audiobookshelf(audiobookshelf::at(address, agent)?);
        let password = Password(password.to_owned());
        let account = account::sign_in(&found, name, &password, agent).map_err(error)?;
        account.adopt(&self.keys);
        serde_json::to_value(account).map_err(|error| Error::Failed(ureq::Error::Json(error)))
    }

    fn greet(&self, key: &Value, agent: &Agent) -> Result<()> {
        let account = account_of(key).ok_or(Error::Refused)?;
        let agent = agent.clone();
        let keys = self.keys.clone().through(Arc::new(move |_| agent.clone()));
        account.open(&keys).stops().map_err(error)?;
        Ok(())
    }
}
