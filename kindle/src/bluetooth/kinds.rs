//! What each device is, as it tells the system, which keeps it with what it knows of
//! them. Unverified: the file of a real Kindle; one that reads otherwise tells no kind.

use std::fs;

use bathynomos_paper::device::{Address, Kind};

const FILE: &str = "/var/local/zbluetooth/bt_config.conf";

const LOW_ENERGY: &str = "2";
/// What only a device that was paired has, by Bluetooth and by Bluetooth Low Energy.
const KEYS: [&str; 2] = ["LinkKey", "LE_KEY_PENC"];

/// What the system keeps now.
pub struct Kinds(String);

impl Kinds {
    pub fn read() -> Self {
        // There is none before the first device.
        Self(fs::read_to_string(FILE).unwrap_or_default())
    }

    pub fn of(&self, address: &Address) -> Kind {
        let about = self.each().find(|it| it.is(address));
        about.map_or(Kind::Other, |it| it.kind())
    }

    /// Of those that were paired.
    pub fn paired(&self) -> Vec<Kind> {
        let paired = self
            .each()
            .filter(|it| KEYS.iter().any(|key| it.value(key).is_some()));
        paired.map(|it| it.kind()).collect()
    }

    /// A line has the address of a device, and those under it are about it.
    fn each(&self) -> impl Iterator<Item = About<'_>> {
        self.0.split("\n[").map(About)
    }
}

struct About<'a>(&'a str);

impl About<'_> {
    fn is(&self, address: &Address) -> bool {
        let name = self.0.lines().next().unwrap_or_default().trim();
        name.trim_matches(['[', ']'])
            .eq_ignore_ascii_case(&address.0)
    }

    fn value(&self, name: &str) -> Option<&str> {
        let mut values = self.0.lines().filter_map(|line| line.split_once('='));
        let (_, value) = values.find(|(it, _)| it.trim() == name)?;
        Some(value.trim())
    }

    /// The service only pairs what plays sounds, never by Bluetooth Low Energy alone: the
    /// others are the remotes that Paper found. Headphones may be heard that way as well.
    fn kind(&self) -> Kind {
        let class = self.value("DevClass").and_then(|it| it.parse().ok());
        let kind = class.map_or(Kind::Other, kind);
        let is_remote = self.value("DevType") == Some(LOW_ENERGY) && self.value(KEYS[0]).is_none();
        if kind == Kind::Other && is_remote {
            Kind::PageTurner
        } else {
            kind
        }
    }
}

/// From the numbers that Bluetooth gives to classes: bits 8 to 12, then 2 to 7.
fn kind(class: u32) -> Kind {
    const SOUND: u32 = 4;
    match (class >> 8 & 0x1f, class >> 2 & 0x3f) {
        (SOUND, 1 | 6) => Kind::Headphones,
        (SOUND, 5 | 7 | 10) => Kind::Speaker,
        (SOUND, 8) => Kind::Car,
        _ => Kind::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_device_has_its_own_kind() {
        let kinds = Kinds(
            "[Adapter]\nName = Kindle\n\n[aa:bb:cc:00:00:01]\nName = One\nDevClass = 2360344\n\n\
             [aa:bb:cc:00:00:02]\nName = Two\n\n[aa:bb:cc:00:00:03]\nDevClass = 2360340\nDevType = 2\n\
             [aa:bb:cc:00:00:04]\nDevClass = 2360352\n[aa:bb:cc:00:00:05]\nDevClass = 5898764\n\
             LinkKey = 00\n[aa:bb:cc:00:00:06]\nDevClass = 7936\nDevType = 2\nLE_KEY_PENC = 00\n"
                .to_owned(),
        );
        let of = |last: u8| kinds.of(&Address(format!("AA:BB:CC:00:00:0{last}")));
        let expected = [
            Kind::Headphones,
            Kind::Other,
            Kind::Speaker,
            Kind::Car,
            Kind::Other,
            Kind::PageTurner,
            Kind::Other,
        ];
        assert_eq!([1, 2, 3, 4, 5, 6, 7].map(of), expected);
        assert_eq!(kinds.paired(), [Kind::Other, Kind::PageTurner]);
    }
}
