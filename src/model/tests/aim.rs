//! Where what is typed or spoken goes: where it was meant from its first
//! letter on, or nowhere before the user was told.

use super::voice::{ended, hear, listen};
use super::*;
use crate::agent::SteerId;
use crate::model::{aim, commands, steering};

const FIRST: &str = "Which metal for the lamp?";
const SECOND: &str = "Delete the old branch too?";

fn asks(model: &mut Model, request: u32, text: &'static str) {
    let asked = Question {
        request: RequestId(request),
        text: text.into(),
        choices: vec!["Yes".into()],
        many: false,
    };
    report(model, LOGIN, [Event::QuestionAsked(asked)]);
}

fn withdrawn(model: &mut Model, request: u32) {
    report(model, LOGIN, [Event::Withdrawn(RequestId(request))]);
}

fn types(model: &mut Model, text: &str) {
    threads(model, ThreadMessage::DraftChanged(LOGIN, text.into()));
}

/// Presses Enter, at that second: what the agent is told, and in which way.
fn enters(model: &mut Model, second: Millis) -> Vec<String> {
    let sent = Message::Threads(ThreadMessage::Sent(LOGIN));
    let sent = update(model, second * 1_000, sent);
    told(&unseen(model, sent))
}

fn told(outcome: &Outcome) -> Vec<String> {
    let told = orders(outcome).into_iter().map(|order| match order {
        Command::Reply { request, text } => format!("answers {}: {text}", request.0),
        Command::Steer { text, .. } => format!("steers: {text}"),
        order => format!("{order:?}"),
    });
    told.collect()
}

const NOTHING: [&str; 0] = [];

#[test]
fn a_message_is_no_answer_to_a_question_that_came_as_it_was_typed() {
    let mut model = model();
    types(&mut model, "also rename the file");
    asks(&mut model, 1, FIRST);
    assert_eq!(enters(&mut model, 10), NOTHING);
    assert_eq!(
        model.threads[&LOGIN].desk.draft.text,
        "also rename the file"
    );
    // Now they know, and mean it.
    assert_eq!(enters(&mut model, 12), ["answers 1: also rename the file"]);
}

#[test]
fn an_answer_goes_to_no_other_question_as_its_own_is_gone() {
    let mut model = model();
    asks(&mut model, 1, FIRST);
    types(&mut model, "polished copper");
    asks(&mut model, 2, SECOND);
    withdrawn(&mut model, 1);
    assert_eq!(enters(&mut model, 10), NOTHING);
    assert_eq!(enters(&mut model, 12), ["answers 2: polished copper"]);
}

#[test]
fn an_answer_is_no_message_as_its_question_is_gone() {
    // It is withdrawn, or answered with its own cell.
    for by_cell in [false, true] {
        let mut model = model();
        asks(&mut model, 1, FIRST);
        types(&mut model, "sea green");
        if by_cell {
            let replied = ThreadMessage::Replied {
                thread: LOGIN,
                request: RequestId(1),
                text: "Yes".into(),
            };
            threads(&mut model, replied);
        } else {
            withdrawn(&mut model, 1);
        }
        assert_eq!(enters(&mut model, 10), NOTHING);
        assert_eq!(enters(&mut model, 12), ["steers: sea green"]);
    }
}

#[test]
fn a_spoken_message_is_no_answer_to_a_question_that_came_before_its_words() {
    // Enter is pressed before the question comes, or not at all.
    for sent in [true, false] {
        let mut model = model();
        listen(&mut model, LOGIN, 1);
        if sent {
            assert_eq!(enters(&mut model, 10), NOTHING);
        }
        asks(&mut model, 1, FIRST);
        let came = hear(&mut model, 20_000, 1, ended("also rename the file", None));
        assert_eq!(told(&came), NOTHING);
        // Told of already, or only now.
        if !sent {
            assert_eq!(enters(&mut model, 30), NOTHING);
        }
        assert!(aim::line(&model, LOGIN).unwrap().held_back);
        assert_eq!(enters(&mut model, 32), ["answers 1: also rename the file"]);
    }
}

#[test]
fn spoken_words_that_are_told_of_are_written_down_and_wait() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    asks(&mut model, 1, FIRST);
    // What is typed meanwhile is of the same message.
    types(&mut model, "and");
    assert_eq!(enters(&mut model, 10), NOTHING);
    let came = hear(&mut model, 11_000, 1, ended("rename it", None));
    assert_eq!(told(&came), NOTHING);
    assert_eq!(enters(&mut model, 12), ["answers 1: and rename it"]);
}

#[test]
fn an_enter_before_anyone_can_have_read_the_line_sends_nothing() {
    let mut model = model();
    types(&mut model, "also rename the file");
    asks(&mut model, 1, FIRST);
    let sent = || Message::Threads(ThreadMessage::Sent(LOGIN));
    for now in [10_000, 10_100, 10_300] {
        assert_eq!(told(&update(&mut model, now, sent())), NOTHING);
    }
    let sent = update(&mut model, 10_500, sent());
    assert_eq!(told(&sent), ["answers 1: also rename the file"]);
}

#[test]
fn the_apps_own_commands_answer_nothing() {
    let begun = |model: &mut Model, text: &str| {
        asks(model, 1, FIRST);
        report(model, LOGIN, [approval(2)]);
        say_to(model, LOGIN, text)
    };
    let mut model = self::model();
    let threads = model.threads.len();
    assert_eq!(told(&begun(&mut model, "/new")), NOTHING);
    assert_eq!(model.threads.len(), threads + 1);

    let mut model = self::model();
    let stops = begun(&mut model, "/stop");
    assert!(matches!(orders(&stops)[..], [Command::Stop]), "{stops:?}");

    // One that can do nothing here says so, and stays.
    let mut model = self::model();
    assert_eq!(told(&begun(&mut model, "/stop it")), NOTHING);
    let why = commands::refused(&model, LOGIN).unwrap();
    assert_eq!(why, "/stop is a command of 618code, and no answer.");
    assert_eq!(model.threads[&LOGIN].desk.draft.text, "/stop it");

    // What only looks like one is an answer.
    types(&mut model, "");
    let sent = say_to(&mut model, LOGIN, "/etc/hosts");
    assert_eq!(told(&sent), ["answers 1: /etc/hosts"]);
}

#[test]
fn an_answer_that_a_message_comes_back_to_is_none_yet() {
    let mut model = model();
    say_to(&mut model, LOGIN, "And then push");
    let number = model.threads[&LOGIN].steered[0].message.id;
    asks(&mut model, 1, FIRST);
    types(&mut model, "Copper");
    threads(&mut model, ThreadMessage::Stopped(LOGIN));
    let stopped = Event::TurnEnded(TurnOutcome::Stopped);
    report(
        &mut model,
        LOGIN,
        [Event::NotSteered(SteerId(number)), stopped],
    );
    let typed = &model.threads[&LOGIN].desk.draft.text;
    assert_eq!(typed, "And then push\n\nCopper");
    assert_eq!(enters(&mut model, 10), NOTHING);
}

/// What a thread waits for, and what is typed in it, as this is to be.
#[derive(Clone, Default)]
struct Expected {
    questions: Vec<u32>,
    approvals: Vec<u32>,
    typed: String,
    /// The question that was open as the first letter was typed, or that the
    /// user was told of since; none for a message.
    meant: Option<u32>,
    /// They were told, and what is typed is the same since.
    told: bool,
}

impl Expected {
    /// It can go where it is meant to.
    fn fits(&self) -> bool {
        match self.meant {
            Some(meant) => self.questions.contains(&meant),
            None => self.questions.is_empty(),
        }
    }

    /// What the line over the box is to say.
    fn line(&self) -> Option<String> {
        let last = self.questions.last();
        let named = |of: u32| format!("\u{201c}Which {of}?\u{201d}");
        let gone = "Written for a question that is gone";
        Some(match (self.meant, last) {
            _ if self.typed.is_empty() => return None,
            (Some(of), _) if self.fits() && self.told => {
                format!("Not sent yet: Enter now answers {}", named(of))
            }
            (Some(of), _) if self.fits() => format!("Answers {}", named(of)),
            (Some(_), Some(&last)) => format!("{gone}, not for {}", named(last)),
            (Some(_), None) => gone.to_owned(),
            (None, Some(&last)) => {
                format!("Written as a message, not to answer {}", named(last))
            }
            (None, None) if self.told => {
                "Not sent yet: Enter now sends it to Claude as a message".to_owned()
            }
            (None, None) => return None,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Step {
    Question,
    Approval,
    /// The first or the last of those that are open is answered by its cells,
    /// or not waited for any more.
    Chosen {
        first: bool,
    },
    Allowed {
        first: bool,
    },
    Withdrawn {
        question: bool,
    },
    Typed,
    Emptied,
    Sent,
}

/// Does it, if it can be done, and checks what came of it.
fn does(model: &mut Model, is: &mut Expected, step: Step, id: u32) -> bool {
    let one = |of: &mut Vec<u32>, first: bool| {
        // The last of one is the first.
        let at = if first { 0 } else { 1 };
        (at < of.len()).then(|| RequestId(of.remove(at)))
    };
    match step {
        Step::Question if is.questions.len() < 2 => {
            let asked = Question {
                request: RequestId(id),
                text: format!("Which {id}?").into(),
                choices: vec!["This".into()],
                many: false,
            };
            report(model, LOGIN, [Event::QuestionAsked(asked)]);
            is.questions.push(id);
        }
        Step::Approval if is.approvals.len() < 2 => {
            report(model, LOGIN, [approval(id)]);
            is.approvals.push(id);
        }
        Step::Question | Step::Approval => return false,
        Step::Chosen { first } => {
            let Some(request) = one(&mut is.questions, first) else {
                return false;
            };
            let replied = ThreadMessage::Replied {
                thread: LOGIN,
                request,
                text: "This".into(),
            };
            threads(model, replied);
        }
        Step::Allowed { first } => {
            let Some(request) = one(&mut is.approvals, first) else {
                return false;
            };
            let decided = ThreadMessage::Decided {
                thread: LOGIN,
                request,
                decision: Decision::AllowOnce,
            };
            threads(model, decided);
        }
        Step::Withdrawn { question } => {
            let of = if question {
                &mut is.questions
            } else {
                &mut is.approvals
            };
            let Some(request) = one(of, true) else {
                return false;
            };
            report(model, LOGIN, [Event::Withdrawn(request)]);
        }
        Step::Typed => {
            if is.typed.is_empty() {
                is.meant = is.questions.last().copied();
            }
            is.typed.push('a');
            threads(model, ThreadMessage::DraftChanged(LOGIN, is.typed.clone()));
        }
        Step::Emptied | Step::Sent if is.typed.is_empty() => return false,
        Step::Emptied => {
            *is = Expected {
                typed: String::new(),
                meant: None,
                told: false,
                ..is.clone()
            };
            threads(model, ThreadMessage::DraftChanged(LOGIN, String::new()));
        }
        Step::Sent => {
            let steered = model.threads[&LOGIN].steered.len();
            // Each step is a second after the last one.
            let now = Millis::from(id) * 1_000;
            let sent = update(model, now, Message::Threads(ThreadMessage::Sent(LOGIN)));
            let sent = &orders(&sent)[..];
            if is.fits() {
                match (is.meant, sent) {
                    (Some(asked), [Command::Reply { request, text }]) => {
                        assert_eq!((request.0, text.as_str()), (asked, is.typed.as_str()));
                        assert_eq!(model.threads[&LOGIN].steered.len(), steered);
                        is.questions.retain(|of| *of != asked);
                    }
                    (None, [Command::Steer { text, .. }]) => assert_eq!(text.as_str(), is.typed),
                    (_, sent) => panic!("{sent:?}"),
                }
                assert_eq!(model.threads[&LOGIN].desk.draft, Draft::default());
                is.typed.clear();
                (is.meant, is.told) = (None, false);
            } else {
                assert!(sent.is_empty(), "{sent:?}");
                (is.meant, is.told) = (is.questions.last().copied(), true);
            }
        }
    }
    // The line says what comes of it, and all else is as it was.
    let line = aim::line(model, LOGIN);
    assert_eq!(line.as_ref().map(|line| line.says.to_string()), is.line());
    let held_back = line.is_some_and(|line| line.held_back);
    assert_eq!(held_back, is.told && is.fits());
    let thread = &model.threads[&LOGIN];
    let asks = thread.asks().map(|asked| asked.request.0);
    assert_eq!(asks, is.questions.last().copied());
    let waits = is.questions.len() + is.approvals.len();
    assert_eq!(thread.status.awaits_user(), waits > 0);
    assert_eq!(steering::ways(model, LOGIN).is_empty(), asks.is_some());
    assert_eq!(model.can_send(LOGIN), !is.typed.is_empty());
    assert_eq!(thread.desk.draft.text, is.typed);
    assert_eq!(thread.queue.len(), 1);
    let open = thread
        .conversation
        .iter()
        .filter_map(|(_, of)| match &of.kind {
            EntryKind::Approval { asked, answer } if *answer == Answer::Awaited => {
                Some(asked.request.0)
            }
            _ => None,
        });
    assert!(open.eq(is.approvals.iter().copied()));
    true
}

#[test]
fn it_goes_where_it_was_meant_or_the_user_is_told_first_in_whatever_order_things_come() {
    const STEPS: [Step; 11] = [
        Step::Question,
        Step::Approval,
        Step::Typed,
        Step::Emptied,
        Step::Sent,
        Step::Chosen { first: true },
        Step::Chosen { first: false },
        Step::Allowed { first: true },
        Step::Allowed { first: false },
        Step::Withdrawn { question: true },
        Step::Withdrawn { question: false },
    ];
    /// Enough for a question to come and go under what is typed, another to
    /// take its place, and Enter twice.
    const LONGEST: usize = 6;

    // Each order of them, a message waiting in the queue all along.
    let mut model = model();
    let mut order = Vec::new();
    let mut orders_seen = 0;
    let mut next = Some(0);
    while let Some(first) = next {
        let mut at = first;
        // The steps before this one were done already in another order.
        order.push(at);
        model.threads.insert(LOGIN, {
            let desk = model.threads[&LOGIN].desk.clone();
            let mut thread = Thread::new(LOGIN, desk, 0);
            thread.desk.draft = Draft::default();
            thread.prompted(0, "Go on".into(), Vec::new());
            thread.enqueue(Draft {
                text: "And then".into(),
                ..Draft::default()
            });
            thread
        });
        let mut is = Expected::default();
        let done = order
            .iter()
            .zip(1..)
            .all(|(&at, id)| does(&mut model, &mut is, STEPS[at], id));
        orders_seen += usize::from(done);
        if done && order.len() < LONGEST {
            next = Some(0);
            continue;
        }
        // The next one that is not a longer one of this.
        next = loop {
            let Some(last) = order.pop() else {
                break None;
            };
            at = last + 1;
            if at < STEPS.len() {
                break Some(at);
            }
        };
    }
    assert!(orders_seen > 10_000, "{orders_seen}");
}
