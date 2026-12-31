//! A question over the page.

use std::iter;

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::copies::Copy;
use bathynomos_reader_core::state::{Dialog, State, Unreadable};

use super::Scene;
use super::bluetooth::kind;
use super::parts::label;
use crate::action::{Action, Ask, Devices, Gauge, Networks};
use crate::device::{Kind, Link, Refusal};
use crate::paint::{BUTTON, FADED, ICON, Painter, Size};
use crate::status::{self, Measure};
use crate::words::Words;
use crate::zones;

struct Question {
    title: String,
    detail: &'static str,
    /// The first of a question changes nothing.
    answers: Vec<String>,
    /// Of the answers, or none.
    icons: &'static [&'static str],
    /// Of what it is about, beside the title.
    icon: Option<&'static str>,
    /// Over the answers.
    measure: Option<Measure>,
}

fn question(state: &State, dialog: Dialog, words: &Words) -> Option<Question> {
    let ask = |title: &str, detail, answers: &[&str]| Question {
        title: title.to_owned(),
        detail,
        answers: answers.iter().map(ToString::to_string).collect(),
        icons: &[],
        icon: None,
        measure: None,
    };
    let question = match dialog {
        Dialog::Quit => ask(words.original_question, "", &[words.cancel, words.go_back]),
        Dialog::EraseHistory => ask(words.erase_question, "", &[words.cancel, words.erase]),
        // It has a page of its own.
        Dialog::Server(_) => return None,
        Dialog::SignOut(server) | Dialog::Replace(server) => {
            let is_told = state.account(server)?.kind.is_told_places();
            let detail = if is_told {
                words.sign_out_detail
            } else {
                words.sign_out_detail_places
            };
            let name = state.server_name(server)?;
            let (title, answer) = match dialog {
                Dialog::SignOut(_) => (words.sign_out_of(&name), words.sign_out),
                _ => (words.change_account_of(&name), words.change_account),
            };
            ask(&title, detail, &[words.cancel, answer])
        }
        // Only asked where a system closes the drives to its applications.
        Dialog::Drives => return None,
        Dialog::Removal { of_series } => {
            let title = match state.book_with_focus() {
                Some(book) if !of_series => words.remove_download_of(&words.volume(&book.name)),
                _ => words.remove_downloads_of(state.whole_copies()),
            };
            ask(&title, "", &[words.cancel, words.remove])
        }
        Dialog::Book { on_server } => {
            let book = state.book_with_focus()?;
            let mark = if book.progress.finished {
                words.mark_unread
            } else {
                words.mark_read
            };
            let mut answers = vec![mark];
            if on_server {
                match state.copy(&book.key) {
                    None => answers.push(words.download),
                    Some(Copy::Whole) => answers.push(words.remove_download),
                    Some(Copy::Failed) => {
                        answers.extend([words.cancel_download, words.try_again]);
                    }
                    Some(_) => answers.push(words.cancel_download),
                }
            }
            ask(&words.volume(&book.name), "", &answers)
        }
        Dialog::Places => {
            let (book, here) = state.divided()?;
            let place = |progress| words.left_at(progress, book.is_novel);
            let answers = [
                words.cancel,
                &words.on_this_device(&place(here)),
                &words.on_another_device(&place(book.progress)),
            ];
            ask(words.places_question, "", &answers)
        }
        Dialog::Unreadable(why) => {
            let (title, detail) = match why {
                Unreadable::Damaged => (words.damaged, ""),
                Unreadable::Unsupported => (words.cannot_open, words.unsupported),
                Unreadable::Refused => (words.cannot_open, words.refused),
                Unreadable::Unreachable => (words.unreachable, words.check_server),
                Unreadable::Failed => (words.cannot_open, words.in_a_moment),
            };
            ask(title, detail, &[words.close])
        }
    };
    Some(question)
}

pub fn draw(paint: &mut Painter<'_, Action>, scene: &Scene<'_>) {
    let words = scene.words;
    if let Some(asked) = scene.asked {
        let agreed = |answer| vec![(words.cancel, Action::Dismiss), (answer, Action::Agree)];
        let is_power = asked == Ask::Power;
        let copies;
        let (title, answers) = match asked {
            Ask::Power => (
                words.power,
                vec![
                    (words.sleep, Action::Sleep),
                    (words.restart, Action::Ask(Ask::Restart)),
                    (words.turn_off, Action::Ask(Ask::TurnOff)),
                ],
            ),
            Ask::Restart => (words.restart_question, agreed(words.restart)),
            Ask::TurnOff => (words.turn_off_question, agreed(words.turn_off)),
            Ask::Start => (words.start_question, agreed(words.enable)),
            Ask::NoStart(_) => (words.no_start, vec![(words.close, Action::Dismiss)]),
            Ask::Removal => (words.uninstall_question, agreed(words.uninstall)),
            Ask::Copies => {
                let title = scene.audio.page().map(|(_, it)| it.title.clone());
                copies = words.remove_download_of(&title.unwrap_or_default());
                (&*copies, agreed(words.remove))
            }
            Ask::Wifi => (words.wifi_question, agreed(words.turn_on)),
            Ask::Joining => (words.connecting, vec![(words.cancel, Action::Dismiss)]),
            Ask::NoWifi => (words.no_wifi, agreed(words.choose_network)),
        };
        let detail = match asked {
            Ask::Start => words.start_detail,
            Ask::NoStart(Refusal::Battery) => words.needs_charge,
            Ask::NoStart(Refusal::Room) => words.needs_room,
            Ask::NoStart(Refusal::System) => words.system_refuses,
            Ask::Removal => words.uninstall_detail,
            _ => "",
        };
        let question = Question {
            title: title.to_owned(),
            detail,
            answers: answers.iter().map(|(it, _)| (*it).to_owned()).collect(),
            icons: if is_power {
                &["moon", "arrow-clockwise", "power"]
            } else {
                &[]
            },
            icon: None,
            measure: None,
        };
        ask(paint, words, &question, is_power, |at| answers[at].1);
    } else if let Some(network) = scene.network {
        let forget = (words.forget, Networks::Forget);
        let is_joined = scene.now.status.network_name.as_ref() == Some(&network.name);
        let answers = if is_joined {
            vec![forget]
        } else {
            vec![(words.join, Networks::Join), forget]
        };
        let question = Question {
            title: network.name.clone(),
            detail: "",
            answers: answers.iter().map(|(it, _)| (*it).to_owned()).collect(),
            icons: &[],
            icon: None,
            measure: None,
        };
        ask(paint, words, &question, true, |at| {
            Action::Networks(answers[at].1)
        });
    } else if let Some(nearby) = scene.nearby {
        let forget = (words.forget, Devices::Forget);
        let is_connected = nearby.link == Link::Connected;
        let has_sounds = is_connected && nearby.kind != Kind::PageTurner;
        let answers = if has_sounds {
            vec![
                (words.test_sound, Devices::PlaySound),
                (words.disconnect, Devices::Disconnect),
                forget,
            ]
        } else if is_connected {
            vec![(words.disconnect, Devices::Disconnect), forget]
        } else {
            vec![(words.join, Devices::Connect), forget]
        };
        let question = Question {
            title: nearby.name.clone(),
            detail: "",
            answers: answers.iter().map(|(it, _)| (*it).to_owned()).collect(),
            icons: &[],
            icon: Some(kind(nearby.kind)),
            measure: scene.now.measure(Gauge::Volume).filter(|_| has_sounds),
        };
        ask(paint, words, &question, true, |at| {
            Action::Devices(answers[at].1)
        });
    } else if scene.is_zone_asked {
        let language = words.language();
        let likely = language.likely_zone();
        let likely = likely.map(|zone| (zones::name(zone, language), Action::Zone(zone)));
        let mut answers = vec![(words.not_now, Action::NoZone)];
        answers.extend(likely);
        answers.push((words.choose_zone, Action::Zones));
        let question = Question {
            title: words.zone_question.to_owned(),
            detail: "",
            answers: answers.iter().map(|(it, _)| (*it).to_owned()).collect(),
            icons: &[],
            icon: None,
            measure: None,
        };
        ask(paint, words, &question, false, |at| answers[at].1);
    } else if let Some((dialog, _)) = scene.state.dialog()
        && let Some(question) = question(scene.state, dialog, words)
    {
        let choose = |at| Action::Choose(0, at);
        ask(paint, words, &question, dialog.is_options(), choose);
    }
}

fn ask(
    paint: &mut Painter<'_, Action>,
    words: &Words,
    question: &Question,
    is_options: bool,
    choose: impl Fn(usize) -> Action,
) {
    let screen = paint.canvas.bounds();
    // The page does not answer until the question does.
    paint.answer(screen, Action::Dismiss);
    let padding = paint.px(56);
    let edge = match question.measure {
        Some(_) => 168,
        None if is_options => 270,
        None => 100,
    };
    let width = screen.width - 2 * paint.px(edge);
    let inside = width - 2 * padding;
    let icon = paint.px(ICON);
    // What the icon takes of the title.
    let aside = question.icon.map_or(0, |_| icon + paint.px(24));
    let (title, body) = (
        paint.look(Size::Heading, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let titles = paint.count_lines(&question.title, Size::Heading, inside - aside, 3) * title;
    let details = paint.count_lines(question.detail, Size::Body, inside, 6) * body;
    let is_list = is_options || question.answers.len() > 2;
    // What closes it is the last under the finger.
    let answers = question.answers.iter().enumerate();
    let mut lines: Vec<(&str, Action)> = answers
        .map(|(at, answer)| (&**answer, choose(at)))
        .collect();
    if is_options {
        lines.push((words.close, Action::Dismiss));
    } else {
        lines.rotate_left(1);
    }
    let button = paint.px(BUTTON);
    let gap = paint.px(18);
    let answers = if is_list {
        (button + gap) * lines.len() as i32 - gap
    } else {
        button
    };
    let measured = question.measure.map_or(0, |_| button + gap);
    let between = paint.px(if details > 0 { 16 } else { 0 });
    let height = 2 * padding + titles + between + details + paint.px(40) + measured + answers;
    let place = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    paint.card(place);
    paint.answer(place, Action::Nothing);
    let mut row = Rect::new(place.x + padding, place.y + padding, inside, titles);
    if let Some(name) = question.icon {
        paint.icon(name, icon, BLACK, Rect::new(row.x, row.y, icon, title));
    }
    let named = Rect::new(row.x + aside, row.y, inside - aside, titles);
    paint.text(&question.title, Size::Heading, BLACK, named);
    row.y += titles + between;
    row.height = details;
    paint.text(question.detail, Size::Body, FADED, row);
    row.y += details + paint.px(40);
    if let Some(measure) = question.measure {
        status::gauge(paint, measure, (row.x, row.y, inside), words);
        row.y += measured;
    }
    if is_list {
        let icons = question.icons.iter().copied().map(Some);
        for ((answer, action), name) in lines.iter().zip(icons.chain(iter::repeat(None))) {
            let rect = Rect::new(row.x, row.y, inside, button);
            paint.frame(rect, false);
            if let Some(name) = name {
                let place = Rect::new(rect.x + paint.px(36), rect.y, icon, button);
                paint.icon(name, icon, BLACK, place);
            }
            let line = Rect::new(rect.x, rect.y + (button - body) / 2, inside, body);
            paint.line(answer, Size::Body, BLACK, line, Align::Middle);
            paint.answer(rect, *action);
            row.y += button + gap;
        }
        return;
    }
    let mut left = row.x;
    let last = question.answers.len() - 1;
    for (at, answer) in question.answers.iter().enumerate() {
        let pill = label(answer, at == last);
        left = paint.pill((left, row.y), pill, choose(at)).right() + gap;
    }
}
