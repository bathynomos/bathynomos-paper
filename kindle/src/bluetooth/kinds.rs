//! What each device is, as it tells the system, which keeps it with what it knows of
//! them. Unverified: the file of a real Kindle; one that reads otherwise tells no kind.

use std::fs;

use bathynomos_paper::device::{Address, Kind};

const FILE: &str = "/var/local/zbluetooth/bt_config.conf";

/// What the system keeps now.
pub struct Kinds(String);

impl Kinds {
    pub fn read() -> Self {
        // There is none before the first device.
        Self(fs::read_to_string(FILE).unwrap_or_default())
    }

    /// A line has the address of a device, and those under it are about it.
    pub fn of(&self, address: &Address) -> Kind {
        let start = |line: &str| {
            let name = line.trim().strip_prefix('[')?.strip_suffix(']')?;
            Some(name.eq_ignore_ascii_case(&address.0))
        };
        let lines = self.0.lines().skip_while(|line| start(line) != Some(true));
        let lines = lines.skip(1).take_while(|line| start(line).is_none());
        let mut values = lines.filter_map(|line| line.split_once('='));
        let class = values.find(|(name, _)| name.trim() == "DevClass");
        let class = class.and_then(|(_, value)| value.trim().parse().ok());
        class.map_or(Kind::Other, kind)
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
             [aa:bb:cc:00:00:02]\nName = Two\n\n[aa:bb:cc:00:00:03]\nDevClass = 2360340\n\
             [aa:bb:cc:00:00:04]\nDevClass = 2360352\n[aa:bb:cc:00:00:05]\nDevClass = 5898764\n"
                .to_owned(),
        );
        let of = |last: u8| kinds.of(&Address(format!("AA:BB:CC:00:00:0{last}")));
        let expected = [
            Kind::Headphones,
            Kind::Other,
            Kind::Speaker,
            Kind::Car,
            Kind::Other,
            Kind::Other,
        ];
        assert_eq!([1, 2, 3, 4, 5, 6].map(of), expected);
    }
}
