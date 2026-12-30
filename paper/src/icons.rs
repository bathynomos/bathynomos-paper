//! The Phosphor icons of the interface: those of BathynomOS, and those that its
//! applications add.

use bathynomos_design::icons;

/// The side of the square that the path data is drawn in.
pub const VIEW: f32 = icons::VIEW_BOX_SIZE as f32;

const BLUETOOTH: &str = include_str!("../assets/phosphor/bluetooth-bold.svg");
const BOOK_OPEN: &str = include_str!("../assets/phosphor/book-open-bold.svg");
const CARET_UP: &str = include_str!("../assets/phosphor/caret-up-bold.svg");
const CLOUD: &str = include_str!("../assets/phosphor/cloud-bold.svg");
const LIST_BULLETS: &str = include_str!("../assets/phosphor/list-bullets-bold.svg");
const MAGNIFYING_GLASS: &str = include_str!("../assets/phosphor/magnifying-glass-bold.svg");
const MINUS: &str = include_str!("../assets/phosphor/minus-bold.svg");
const SKIP_BACK: &str = include_str!("../assets/phosphor/skip-back-fill.svg");
const SKIP_FORWARD: &str = include_str!("../assets/phosphor/skip-forward-fill.svg");
const TEXT_AA: &str = include_str!("../assets/phosphor/text-aa-bold.svg");
const THERMOMETER: &str = include_str!("../assets/phosphor/thermometer-simple-fill.svg");

/// The path data of an icon; empty for a name without one.
pub fn path(name: &str) -> &'static str {
    match name {
        "bluetooth" => path_data(BLUETOOTH),
        "book-open" => path_data(BOOK_OPEN),
        "caret-up" => path_data(CARET_UP),
        "cloud" => path_data(CLOUD),
        "list-bullets" => path_data(LIST_BULLETS),
        "magnifying-glass" => path_data(MAGNIFYING_GLASS),
        "minus" => path_data(MINUS),
        "skip-back" => path_data(SKIP_BACK),
        "skip-forward" => path_data(SKIP_FORWARD),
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
            "bluetooth",
            "book-open",
            "download-simple",
            "gear-six",
            "magnifying-glass",
            "power",
            "thermometer",
        ] {
            assert!(path(name).starts_with('M'), "{name}");
        }
        assert_eq!(path("unknown"), "");
    }
}
