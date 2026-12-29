//! A question over the page.

use bathynomos_ink::canvas::{BLACK, Rect};
use bathynomos_ink::text::Align;
use bathynomos_reader_core::copies::Copy;
use bathynomos_reader_core::state::{Dialog, Notice, State, Unreadable};

use super::Scene;
use super::parts::label;
use crate::action::{Action, Networks};
use crate::paint::{BUTTON, FADED, Painter, Size};
use crate::words::Words;
use crate::zones;

struct Question {
    title: String,
    detail: &'static str,
    /// The first of a question changes nothing.
    answers: Vec<String>,
}

fn question(state: &State, dialog: Dialog, words: &Words) -> Option<Question> {
    let ask = |title: &str, detail, answers: &[&str]| Question {
        title: title.to_owned(),
        detail,
        answers: answers.iter().map(ToString::to_string).collect(),
    };
    let question = match dialog {
        Dialog::Quit => ask(
            words.quit_question,
            words.quit_detail,
            &[words.cancel, words.quit],
        ),
        Dialog::Server(server) => ask(
            &state.server_name(server)?,
            "",
            &[
                words.rename,
                match state.trouble(server) {
                    Some(Notice::SignInAgain) => words.reconnect,
                    _ => words.change_account,
                },
                words.sign_out,
            ],
        ),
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
            ask(&title, words.to_read_away, &[words.cancel, words.remove])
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
            ask(words.places_question, words.places_detail, &answers)
        }
        Dialog::Unreadable(why) => {
            let (title, detail) = match why {
                Unreadable::Damaged => (words.damaged, words.damaged_detail),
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
    if let Some(network) = scene.network {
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
        };
        ask(paint, words, &question, true, |at| {
            Action::Networks(answers[at].1)
        });
    } else if scene.is_zone_asked {
        let language = words.language();
        let likely = language.likely_zone();
        let likely = likely.map(|zone| (zones::name(zone, language), Action::Zone(zone)));
        let mut answers = vec![(words.not_now, Action::Dismiss)];
        answers.extend(likely);
        answers.push((words.choose_zone, Action::Zones));
        let question = Question {
            title: words.zone_question.to_owned(),
            detail: words.zone_detail,
            answers: answers.iter().map(|(it, _)| (*it).to_owned()).collect(),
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
    let width = screen.width - 2 * paint.px(100);
    let inside = width - 2 * padding;
    let (title, body) = (
        paint.look(Size::Heading, BLACK).line,
        paint.look(Size::Body, FADED).line,
    );
    let titles = paint.count_lines(&question.title, Size::Heading, inside, 3) * title;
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
    let between = paint.px(if details > 0 { 16 } else { 0 });
    let height = 2 * padding + titles + between + details + paint.px(40) + answers;
    let place = Rect::new(
        (screen.width - width) / 2,
        (screen.height - height) / 2,
        width,
        height,
    );
    paint.card(place);
    paint.answer(place, Action::Nothing);
    let mut row = Rect::new(place.x + padding, place.y + padding, inside, titles);
    paint.text(&question.title, Size::Heading, BLACK, row);
    row.y += titles + between;
    row.height = details;
    paint.text(question.detail, Size::Body, FADED, row);
    row.y += details + paint.px(40);
    if is_list {
        for (answer, action) in &lines {
            let rect = Rect::new(row.x, row.y, inside, button);
            paint.frame(rect, false);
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
