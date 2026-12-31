//! The Phosphor icons of the interface: those of BathynomOS, and those that its
//! applications add.

use bathynomos_design::icons;

/// The side of the square that the path data is drawn in.
pub const VIEW: f32 = icons::VIEW_BOX_SIZE as f32;

const ARROW_BACK: &str = include_str!("../assets/phosphor/arrow-counter-clockwise-bold.svg");
const ARROWS: &str = include_str!("../assets/phosphor/arrows-left-right-bold.svg");
const BATTERY_EMPTY: &str = include_str!("../assets/phosphor/battery-empty-fill.svg");
const BATTERY_HIGH: &str = include_str!("../assets/phosphor/battery-high-fill.svg");
const BATTERY_MEDIUM: &str = include_str!("../assets/phosphor/battery-medium-fill.svg");
const BLUETOOTH: &str = include_str!("../assets/phosphor/bluetooth-bold.svg");
const BOOK_OPEN: &str = include_str!("../assets/phosphor/book-open-bold.svg");
const CAR: &str = include_str!("../assets/phosphor/car-profile-bold.svg");
const CARET_UP: &str = include_str!("../assets/phosphor/caret-up-bold.svg");
const CLOUD: &str = include_str!("../assets/phosphor/cloud-bold.svg");
const DEVICE: &str = include_str!("../assets/phosphor/device-tablet-bold.svg");
const FUNNEL: &str = include_str!("../assets/phosphor/funnel-bold.svg");
const HEADPHONES: &str = include_str!("../assets/phosphor/headphones-bold.svg");
const LIST_BULLETS: &str = include_str!("../assets/phosphor/list-bullets-bold.svg");
const MAGNIFYING_GLASS: &str = include_str!("../assets/phosphor/magnifying-glass-bold.svg");
const MAGNIFYING_GLASS_PLUS: &str =
    include_str!("../assets/phosphor/magnifying-glass-plus-bold.svg");
const MINUS: &str = include_str!("../assets/phosphor/minus-bold.svg");
const MUSIC_NOTES: &str = include_str!("../assets/phosphor/music-notes-bold.svg");
const SHUFFLE: &str = include_str!("../assets/phosphor/shuffle-bold.svg");
const SKIP_BACK: &str = include_str!("../assets/phosphor/skip-back-fill.svg");
const SKIP_FORWARD: &str = include_str!("../assets/phosphor/skip-forward-fill.svg");
const SPEAKER: &str = include_str!("../assets/phosphor/speaker-hifi-bold.svg");
const TEXT_AA: &str = include_str!("../assets/phosphor/text-aa-bold.svg");
const THERMOMETER: &str = include_str!("../assets/phosphor/thermometer-simple-fill.svg");
const VOLUME: &str = include_str!("../assets/phosphor/speaker-high-bold.svg");

/// The path data of an icon; empty for a name without one.
pub fn path(name: &str) -> &'static str {
    match name {
        "arrow-counter-clockwise" => path_data(ARROW_BACK),
        "arrows-left-right" => path_data(ARROWS),
        "battery-empty" => path_data(BATTERY_EMPTY),
        "battery-high" => path_data(BATTERY_HIGH),
        "battery-medium" => path_data(BATTERY_MEDIUM),
        "bluetooth" => path_data(BLUETOOTH),
        "book-open" => path_data(BOOK_OPEN),
        "car-profile" => path_data(CAR),
        "caret-up" => path_data(CARET_UP),
        "cloud" => path_data(CLOUD),
        "device-tablet" => path_data(DEVICE),
        "funnel" => path_data(FUNNEL),
        "headphones" => path_data(HEADPHONES),
        "list-bullets" => path_data(LIST_BULLETS),
        "magnifying-glass" => path_data(MAGNIFYING_GLASS),
        "magnifying-glass-plus" => path_data(MAGNIFYING_GLASS_PLUS),
        "minus" => path_data(MINUS),
        "music-notes" => path_data(MUSIC_NOTES),
        "shuffle" => path_data(SHUFFLE),
        "skip-back" => path_data(SKIP_BACK),
        "skip-forward" => path_data(SKIP_FORWARD),
        "speaker-hifi" => path_data(SPEAKER),
        "speaker-high" => path_data(VOLUME),
        "text-aa" => path_data(TEXT_AA),
        "thermometer" => path_data(THERMOMETER),
        _ => icons::path(name).unwrap_or_default(),
    }
}

fn path_data(svg: &'static str) -> &'static str {
    svg.split_once(" d=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(path, _)| path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icons_of_the_screens_have_a_path() {
        for name in [
            "arrows-left-right",
            "battery-charging",
            "battery-empty",
            "battery-full",
            "battery-high",
            "battery-low",
            "battery-medium",
            "bluetooth",
            "book-open",
            "car-profile",
            "download-simple",
            "funnel",
            "gear-six",
            "headphones",
            "magnifying-glass",
            "magnifying-glass-plus",
            "music-notes",
            "power",
            "shuffle",
            "speaker-hifi",
            "speaker-high",
            "thermometer",
        ] {
            assert!(path(name).starts_with('M'), "{name}");
        }
        assert_eq!(path("unknown"), "");
    }
}
