//! The time zones, by the city that each is named after.

use crate::library::plain;
use crate::words::Language;

/// Those of the table `zone.tab` of the time zone database: its name there, and that of
/// its city in English and in French, by the Unicode CLDR project.
const CITIES: &str = include_str!("../assets/cldr/cities.tsv");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Region {
    Africa,
    America,
    Antarctica,
    Asia,
    Atlantic,
    Australia,
    Europe,
    Indian,
    Pacific,
}

impl Region {
    pub const ALL: [Self; 9] = [
        Self::Africa,
        Self::America,
        Self::Antarctica,
        Self::Asia,
        Self::Atlantic,
        Self::Australia,
        Self::Europe,
        Self::Indian,
        Self::Pacific,
    ];

    fn of(zone: &str) -> Option<Self> {
        let (region, _) = zone.split_once('/')?;
        Some(match region {
            "Africa" => Self::Africa,
            "America" => Self::America,
            "Antarctica" => Self::Antarctica,
            "Asia" => Self::Asia,
            "Atlantic" => Self::Atlantic,
            "Australia" => Self::Australia,
            // The only city of the other is in Norway.
            "Europe" | "Arctic" => Self::Europe,
            "Indian" => Self::Indian,
            "Pacific" => Self::Pacific,
            _ => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct City {
    /// Of its time zone, such as "Europe/Paris".
    pub zone: &'static str,
    pub name: &'static str,
}

fn all(language: Language) -> impl Iterator<Item = City> {
    CITIES.lines().filter_map(move |line| {
        let mut fields = line.split('\t');
        let zone = fields.next()?;
        let name = match language {
            Language::English => fields.next()?,
            Language::French => fields.nth(1)?,
        };
        Some(City { zone, name })
    })
}

/// In the order of their names.
pub fn cities(region: Region, language: Language) -> Vec<City> {
    let cities = all(language).filter(|it| Region::of(it.zone) == Some(region));
    let mut cities: Vec<_> = cities.collect();
    cities.sort_by_cached_key(|it| plain(it.name));
    cities
}

/// The city of a time zone, or its own name where it has none.
pub fn name(zone: &str, language: Language) -> &str {
    all(language)
        .find(|it| it.zone == zone)
        .map_or(zone, |it| it.name)
}

#[cfg(test)]
mod tests {
    use jiff::tz::TimeZone;

    use super::*;

    #[test]
    fn each_city_has_a_region_and_a_time() {
        assert_eq!(all(Language::English).count(), 418);
        for city in all(Language::French) {
            assert!(Region::of(city.zone).is_some(), "{}", city.zone);
            assert!(TimeZone::get(city.zone).is_ok(), "{}", city.zone);
        }
    }

    #[test]
    fn cities_are_told_in_the_language_of_the_reader() {
        assert_eq!(name("Europe/London", Language::French), "Londres");
        assert_eq!(name("UTC", Language::French), "UTC");
        let cities = cities(Region::Atlantic, Language::French);
        // Not after all the others for its accent.
        let faroe = cities.iter().position(|it| it.zone == "Atlantic/Faroe");
        assert!(faroe.is_some_and(|at| at + 1 < cities.len()));
    }
}
