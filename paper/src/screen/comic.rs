//! The pages of a comic, and what a touch in its middle shows over them.

use bathynomos_ink::canvas::{BLACK, Rect, WHITE};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::gallery::Subject;
use bathynomos_reader_core::reading::{Display, Reading};
use bathynomos_reader_core::spread::USUAL;

use super::Scene;
use super::parts::{end, label, reading_foot, reading_head, title_of, told, turns, way_back};
use crate::action::{Action, Side};
use crate::paint::{FADED, Painter, Pill, SIDE, Size};
use crate::pictures::{Fit, Seen, Wanted};
use crate::words::Words;

/// How much of the screen is new after a leap.
const LEAP: f64 = 0.86;

/// The height of what can be chosen of one thing, with its title.
const WAY: i32 = 226;

/// Where the reader is in pages that are one under the other.
#[derive(Debug, Clone, Default)]
pub struct Strip {
    /// The page at the top of the screen, and how much of it is over the screen.
    page: usize,
    above: i32,
}

fn height_of(reading: &Reading, page: usize) -> i32 {
    let size = reading
        .sizes()
        .get(page)
        .copied()
        .flatten()
        .unwrap_or(USUAL);
    let ratio = f64::from(size.height) / f64::from(size.width.max(1));
    (reading.strip_width() * ratio).round().max(1.0) as i32
}

impl Strip {
    pub fn go_to(&mut self, page: usize) {
        (self.page, self.above) = (page, 0);
    }

    /// Goes to the next page, or the one before, from one that is not there to be seen.
    pub fn pass(&mut self, reading: &mut Reading, down: bool) {
        let page = reading.page();
        let next = if down {
            Some(page + 1)
        } else {
            page.checked_sub(1)
        };
        match next {
            Some(next) if next < reading.page_count() => {
                self.go_to(next);
                reading.see(next);
            }
            Some(_) => reading.end(),
            None => {}
        }
    }

    /// The pages on a screen of this height, each with the place of its top.
    fn seen(&self, reading: &Reading, screen: i32) -> Vec<(usize, i32)> {
        let mut seen = Vec::new();
        let mut top = -self.above;
        for page in self.page..reading.page_count() {
            if top >= screen {
                break;
            }
            seen.push((page, top));
            top += height_of(reading, page);
        }
        seen
    }

    /// The top of the screen is on a page, and nothing is under the last one.
    fn settle(&mut self, reading: &Reading, screen: i32) {
        let last = reading.page_count().saturating_sub(1);
        let mut left = -self.above;
        for page in self.page..=last {
            left += height_of(reading, page);
            if left >= screen {
                break;
            }
        }
        self.above -= (screen - left).max(0);
        while self.above < 0 && self.page > 0 {
            self.page -= 1;
            self.above += height_of(reading, self.page);
        }
        self.above = self.above.max(0);
        while self.page < last && self.above >= height_of(reading, self.page) {
            self.above -= height_of(reading, self.page);
            self.page += 1;
        }
    }

    /// Goes down, or up, by most of a screen, and ends the book after its last page.
    pub fn leap(&mut self, reading: &mut Reading, down: bool, screen: i32) {
        let before = (self.page, self.above);
        let way = (f64::from(screen) * LEAP) as i32;
        self.above += if down { way } else { -way };
        self.settle(reading, screen);
        if before == (self.page, self.above) {
            if down {
                reading.end();
            }
            return;
        }
        let seen = self.seen(reading, screen);
        let is_over = |(_, top): &&(usize, i32)| *top <= screen / 2;
        let is_last = seen.last().is_some_and(|&(page, top)| {
            page + 1 == reading.page_count() && top + height_of(reading, page) <= screen
        });
        let middle = if is_last {
            seen.last()
        } else {
            seen.iter().rfind(is_over)
        };
        if let Some((page, _)) = middle {
            reading.see(*page);
        }
    }
}

/// False while a page is awaited.
pub fn draw(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>) -> bool {
    let Some(reading) = scene.state.reading() else {
        return true;
    };
    if reading.has_ended() {
        end(paint, scene, &reading.book.name);
        scene.settle(paint, true);
        return true;
    }
    let is_whole = if reading.display() == Display::Strip {
        strip(paint, scene, reading)
    } else {
        spread(paint, scene, reading)
    };
    scene.settle(paint, is_whole);
    match reading.control() {
        None => {
            turns(paint);
            let words = scene.words;
            if is_enlarged(reading) {
                way_back(paint, words.whole_page, Action::WholePage);
            } else if let Some(page) = reading.page_before_jump() {
                let page = words.number(page + 1);
                way_back(paint, &words.back_to(Some(&page)), Action::UndoJump);
            }
        }
        Some(_) => controls(paint, scene, reading),
    }
    is_whole
}

/// Alone on the page while its picture is awaited: the reader can go on, and knows where
/// they are.
pub fn number(paint: &mut Painter<'_, Action>, reading: &Reading) {
    let screen = paint.canvas.bounds();
    paint.canvas.fill(screen, WHITE);
    let line = paint.look(Size::Title, BLACK).line;
    let row = Rect::new(0, (screen.height - line) / 2, screen.width, line);
    let place = format!("{} / {}", reading.page() + 1, reading.page_count());
    paint.line(&place, Size::Title, BLACK, row, Align::Middle);
}

/// Whether only a part of the page is seen, larger than it is.
pub fn is_enlarged(reading: &Reading) -> bool {
    can_enlarge(reading) && reading.is_enlarged()
}

/// A strip is as wide as the screen already.
pub fn can_enlarge(reading: &Reading) -> bool {
    reading.display() != Display::Strip && !reading.has_ended()
}

fn spread(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, reading: &Reading) -> bool {
    let mut is_whole = true;
    let (zoom, corner) = (reading.zoom(), reading.corner());
    // An enlarged page is held whole: the reader goes over it without waiting.
    let mut get = |spread| {
        let placed = reading.placed(spread).into_iter();
        let seen = placed.map(|placed| {
            let at = placed.at;
            let [x, y, width, height] = [
                at.x * zoom - corner.0,
                at.y * zoom - corner.1,
                at.width * zoom,
                at.height * zoom,
            ]
            .map(|side| side.round() as i32);
            let rect = Rect::new(x, y, width.max(1), height.max(1));
            let seen = scene.pictures.get(Wanted {
                subject: Subject::Page(reading.book.key.clone(), placed.page),
                fit: Fit::Exact(rect.width as u32, rect.height as u32),
            });
            (rect, seen)
        });
        seen.collect::<Vec<_>>()
    };
    let seen = get(reading.spread());
    let is_there = |(_, seen): &(Rect, Seen)| !matches!(seen, Seen::Awaited | Seen::Away);
    // The next one is ready when the reader is, and does not hold this one up.
    if seen.iter().all(is_there) {
        get(reading.spread() + 1);
    }
    for (rect, seen) in seen {
        is_whole &= page(paint, scene, rect, &seen);
    }
    is_whole
}

fn strip(paint: &mut Painter<'_, Action>, scene: &mut Scene<'_>, reading: &Reading) -> bool {
    let screen = paint.canvas.bounds();
    scene.strip.settle(reading, screen.height);
    let width = reading.strip_width() as i32;
    let left = (screen.width - width) / 2;
    let mut is_whole = true;
    for (index, top) in scene.strip.seen(reading, screen.height) {
        let whole = Rect::new(left, top, width, height_of(reading, index));
        let rect = whole.within(screen);
        if rect.is_empty() {
            continue;
        }
        let fit = match reading.sizes().get(index).copied().flatten() {
            Some(own) => Fit::Rows {
                width: width as u32,
                rows: rows(own.width, width, (rect.y - top, rect.height)),
                size: (rect.width as u32, rect.height as u32),
            },
            // Its size comes with it.
            None => Fit::Within(width as u32, whole.height as u32),
        };
        let seen = scene.pictures.get(Wanted {
            subject: Subject::Page(reading.book.key.clone(), index),
            fit,
        });
        is_whole &= page(paint, scene, rect, &seen);
    }
    is_whole
}

/// The first row of a page and how many there are, from those of the screen: a page
/// that is narrower than the screen has fewer.
fn rows(own_width: u32, width: i32, (top, height): (i32, i32)) -> (u32, u32) {
    let ratio = (f64::from(own_width) / f64::from(width)).min(1.0);
    let first = (f64::from(top) * ratio).floor();
    let end = (f64::from(top + height) * ratio).ceil();
    (first as u32, (end - first) as u32)
}

fn page(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, rect: Rect, seen: &Seen) -> bool {
    match seen {
        Seen::Awaited => return false,
        Seen::There(picture) => {
            let place = Rect::new(rect.x, rect.y, picture.width as i32, picture.height as i32);
            paint.canvas.picture(place, &picture.pixels);
        }
        Seen::Away => told(paint, scene.words.unreachable, rect),
        Seen::Missing => told(paint, scene.words.page_missing, rect),
    }
    true
}

fn controls(paint: &mut Painter<'_, Action>, scene: &Scene<'_>, reading: &Reading) {
    let words = scene.words;
    let screen = paint.canvas.bounds();
    // A touch on the page takes away what is over it.
    paint.answer(screen, Action::Controls);
    reading_head(paint, scene);
    let zoom = Pill {
        icon: Some("magnifying-glass-plus"),
        is_off: !can_enlarge(reading),
        ..label(words.zoom, is_enlarged(reading))
    };
    let displays = Pill {
        icon: Some("book-open"),
        ..label(words.view, scene.are_displays_open)
    };
    let enlarge = if zoom.is_off {
        Action::Nothing
    } else {
        Action::Zoom
    };
    let buttons = [(zoom, enlarge), (displays, Action::Displays)];
    let title = title_of(&reading.book, words);
    let place = words.place(reading.page() + 1, reading.page_count());
    let row = reading_foot(paint, (&title, &place), None, &buttons);
    let last = reading.spread_count().saturating_sub(1).max(1);
    let share = reading.spread() as f64 / last as f64;
    let from = if reading.goes_left() {
        Side::Right
    } else {
        Side::Left
    };
    paint.slider((row.x, row.y), row.width, (share, from), Action::Seek);
    if scene.are_displays_open {
        ways(paint, reading, row.bottom(), words);
    }
}

/// How the pages can be shown, on a card that ends here. It grows by its top: what it
/// always has stays where it is.
fn ways(paint: &mut Painter<'_, Action>, reading: &Reading, bottom: i32, words: &Words) {
    let display = reading.display();
    let is_strip = display == Display::Strip;
    let from_right = reading.is_right_to_left();
    let pages = [
        (words.one_page, Display::One),
        (words.two_pages, Display::Two),
        (words.strip, Display::Strip),
    ]
    .map(|(name, it)| (label(name, display == it), Action::Display(it)));
    let directions =
        [(words.left_to_right, false), (words.right_to_left, true)].map(|(name, it)| {
            let pill = Pill {
                is_off: is_strip,
                ..label(name, !is_strip && from_right == it)
            };
            let action = if is_strip {
                Action::Nothing
            } else {
                Action::FromRight(it)
            };
            (pill, action)
        });
    let shift = [(label(words.shift, reading.is_shifted()), Action::Shift)];
    let pairs = (words.pairs, &shift[..]);
    let pairs = (display == Display::Two).then_some(pairs);
    let groups = [(words.pages, &pages[..]), (words.direction, &directions)];
    let groups: Vec<_> = pairs.into_iter().chain(groups).collect();

    paint.answer(paint.canvas.bounds(), Action::Displays);
    let (side, step) = (paint.px(SIDE), paint.px(WAY));
    let height = groups.len() as i32 * step + paint.px(48);
    let width = paint.canvas.bounds().width - 2 * side;
    let card = Rect::new(side, bottom - height, width, height);
    paint.card(card);
    paint.answer(card, Action::Nothing);
    let mut top = card.y + paint.px(36);
    let line = paint.look(Size::Caption, FADED).line;
    for (title, pills) in groups {
        let row = Rect::new(card.x + paint.px(44), top, width, line);
        paint.line(title, Size::Caption, FADED, row, Align::Left);
        let mut left = card.x + paint.px(40);
        for &(pill, action) in pills {
            let place = (left, top + paint.px(62));
            left = paint.pill(place, pill, action).right() + paint.px(12);
        }
        top += step;
    }
}

#[cfg(test)]
mod tests {
    use bathynomos_reader_core::naming::Name;
    use bathynomos_reader_core::reading::Habit;
    use bathynomos_reader_core::shelf::{Book, Flow, Key, Pages, Progress, Size};

    use super::*;

    const SCREEN: (f64, f64) = (1236.0, 1648.0);

    /// Pages that are each two screens high, or a half.
    fn webtoon(heights: &[u32]) -> Reading {
        let key = Key {
            shelf: 0,
            id: "book".to_owned(),
        };
        let book = Book {
            series: key.clone(),
            key,
            series_title: String::new(),
            name: Name::default(),
            is_novel: false,
            pages: heights.len(),
            progress: Progress::default(),
            mark: None,
            left_here: None,
            series_read: None,
        };
        let size = |height: &u32| {
            Some(Size {
                width: 1236,
                height: *height,
            })
        };
        let pages = Pages {
            sizes: heights.iter().map(size).collect(),
            flow: Some(Flow::Down),
            version: None,
            in_order: false,
        };
        Reading::new(book, pages, None, Habit::default(), false, SCREEN)
    }

    #[test]
    fn leaps_show_all_of_a_strip_and_end_with_its_last_row() {
        let mut reading = webtoon(&[3296, 824, 3296]);
        let mut strip = Strip::default();
        let mut reached = 1648;
        let mut leaps = 0;
        while !reading.has_ended() {
            strip.leap(&mut reading, true, 1648);
            let above: i32 = [3296, 824].iter().take(strip.page).sum();
            let bottom = above + strip.above + 1648;
            assert!(bottom - reached < 1648, "nothing is passed over");
            reached = bottom;
            leaps += 1;
            assert!(leaps < 10);
        }
        assert_eq!(reached, 3296 + 824 + 3296);
        assert_eq!(reading.page(), 2);
        assert!(reading.book.progress.finished);
    }

    #[test]
    fn a_strip_goes_from_page_to_page_while_they_are_awaited() {
        let mut reading = webtoon(&[3296, 824, 3296]);
        let mut strip = Strip::default();
        let mut go = |down| {
            strip.pass(&mut reading, down);
            (strip.page, reading.page(), reading.has_ended())
        };
        assert_eq!(go(true), (1, 1, false));
        assert_eq!(go(false), (0, 0, false));
        assert_eq!(go(false), (0, 0, false));
        assert_eq!([go(true), go(true)], [(1, 1, false), (2, 2, false)]);
        assert_eq!(go(true), (2, 2, true));
    }

    #[test]
    fn a_narrow_page_has_fewer_rows_than_the_screen() {
        assert_eq!(rows(618, 1236, (1000, 501)), (500, 251));
        assert_eq!(rows(2472, 1236, (1000, 501)), (1000, 501));
    }

    #[test]
    fn a_strip_goes_back_to_its_start() {
        let mut reading = webtoon(&[3296, 824, 3296]);
        let mut strip = Strip::default();
        strip.go_to(2);
        for _ in 0..8 {
            strip.leap(&mut reading, false, 1648);
        }
        assert_eq!((strip.page, strip.above), (0, 0));
        assert_eq!(reading.page(), 0);
    }

    #[test]
    fn a_strip_that_is_shorter_than_the_screen_starts_at_its_top() {
        let mut reading = webtoon(&[1300, 100]);
        let mut strip = Strip::default();
        strip.settle(&reading, 1648);
        assert_eq!((strip.page, strip.above), (0, 0));
        strip.leap(&mut reading, true, 1648);
        assert!(reading.has_ended());
    }
}
