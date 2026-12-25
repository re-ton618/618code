//! Finding words within a thread, and in what was said in all of them.

use std::sync::Arc;

use super::*;
use crate::agent::MadeRoom;
use crate::model::chrome::Message as ChromeMessage;
use crate::model::find::{Message as FindMessage, Part, marks, sent_to, told};
use crate::model::search::{self, Message as SearchMessage};
use crate::model::turns::{rows, unfolded};
use crate::search::Hit;

/// A thread with nothing said in it, in front, and with its strip open.
fn finding() -> Model {
    let mut model = model();
    let desk = model.threads[&LOGIN].desk.clone();
    let mut thread = Thread::new(LOGIN, desk, 0);
    thread.session = Some("s-1".into());
    model.threads.insert(LOGIN, thread);
    let opened = key(&mut model, MAIN, Action::Find);
    assert_eq!(opened, [Effect::FocusFind(LOGIN)]);
    model
}

fn find(model: &mut Model, message: FindMessage) -> Outcome {
    update(model, 3_000, Message::Find(message))
}

fn typed(model: &mut Model, text: &str) {
    find(model, FindMessage::Changed(LOGIN, text.to_owned()));
}

/// The number of the one that was gone to, and how many there are.
fn counted(model: &Model) -> (usize, usize) {
    let told = told(model, LOGIN).unwrap();
    (told.at.unwrap_or(0), told.count)
}

/// A turn that thinks, looks, says something in between and answers.
fn turn(model: &mut Model, asks: &str, between: &str, answer: &str) {
    say(model, LOGIN, asks);
    let call = CallId(1);
    let tool = command("rg token src");
    report(
        model,
        LOGIN,
        [
            Event::ThinkingChunk("Perhaps the lock is held.".into()),
            Event::TextEnded,
            Event::TextChunk(between.into()),
            Event::TextEnded,
            Event::ToolStarted { call, tool },
            Event::ToolOutput {
                call,
                output: "the answer is in here".into(),
            },
            Event::ToolEnded {
                call,
                succeeded: true,
            },
            Event::TextChunk(answer.into()),
            Event::TextEnded,
            Event::TurnEnded(TurnOutcome::Finished),
        ],
    );
}

fn entry(at: u32) -> EntryId {
    EntryId(at)
}

fn step(model: &mut Model, by: isize) -> EntryId {
    find(model, FindMessage::Stepped(LOGIN, by));
    sent_to(model, LOGIN).unwrap().0
}

#[test]
fn what_is_folded_away_is_found_and_unfolds_as_it_is_gone_to() {
    let mut model = finding();
    turn(
        &mut model,
        "Fix the login",
        "The **to**ken is old.",
        "Done.",
    );
    turn(&mut model, "And the token", "Nothing to see.", "It holds.");
    // 0 says, 1 thinks, 2 between, 3 tool, 4 answer, 5 end; 6 says …
    let folded = rows(&model, LOGIN).len();
    typed(&mut model, "TOKEN");
    // In two messages and in two commands. The last one is the nearest to
    // the end of the conversation, where the user is.
    assert_eq!(counted(&model), (4, 4));
    assert_eq!(sent_to(&model, LOGIN).unwrap().0, entry(9));
    assert!(!unfolded(&model, LOGIN, entry(1)) && unfolded(&model, LOGIN, entry(7)));

    // What was only unfolded for the one before folds again.
    assert_eq!(step(&mut model, -1), entry(6));
    assert!(!unfolded(&model, LOGIN, entry(7)));
    assert_eq!(rows(&model, LOGIN).len(), folded);
    assert_eq!(step(&mut model, -1), entry(3));
    assert_eq!(step(&mut model, -1), entry(2));
    assert!(unfolded(&model, LOGIN, entry(1)));
    let marked = |id, part| {
        let marks = marks(&model, LOGIN, id, part);
        let [range] = &marks.ranges[..] else {
            panic!("it is there once, not {marks:?}");
        };
        (range.clone(), marks.now)
    };
    assert_eq!(marked(entry(2), Part::Text(0)), (4..9, Some(0)));
    assert_eq!(marked(entry(3), Part::Target), (3..8, None));
    // Before the first comes the last.
    assert_eq!(step(&mut model, -1), entry(9));

    // A thought is folded within its turn.
    typed(&mut model, "lock");
    assert_eq!(counted(&model), (2, 2));
    assert!(chat::unfolded(&model, LOGIN, entry(7)));
    assert_eq!(step(&mut model, 1), entry(1));
    assert!(chat::unfolded(&model, LOGIN, entry(1)));
    assert!(!chat::unfolded(&model, LOGIN, entry(7)));

    // What a tool printed is not looked through.
    typed(&mut model, "the answer is in here");
    assert_eq!(counted(&model), (0, 0));
    assert_eq!(
        find(&mut model, FindMessage::Stepped(LOGIN, 1)).reach,
        Reach::Nothing
    );
    let closed = find(&mut model, FindMessage::Closed(LOGIN));
    assert_eq!(closed.effects, [Effect::FocusPane(MAIN, tab(LOGIN))]);
    assert_eq!(told(&model, LOGIN), None);
}

#[test]
fn what_the_user_unfolded_stays_so_as_it_is_left() {
    let mut model = finding();
    turn(&mut model, "One", "Between.", "Done.");
    let flipped = ChatMessage::TurnFlipped(LOGIN, entry(1));
    update(&mut model, 0, Message::Chat(flipped));
    typed(&mut model, "between");
    typed(&mut model, "done");
    assert_eq!(counted(&model), (1, 1));
    assert!(unfolded(&model, LOGIN, entry(1)));
}

#[test]
fn more_letters_stay_with_what_is_near_and_a_summary_is_found() {
    let mut model = finding();
    turn(&mut model, "The port", "x", "The post is a pole.");
    let room = MadeRoom {
        before: 1,
        after: None,
        summary: "## Goal\n\nThe pole".into(),
    };
    say(&mut model, LOGIN, "/compact");
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    report(&mut model, LOGIN, [Event::MadeRoom(room), ended]);
    let scroll = Scroll::At {
        row: Row::Entry(entry(0)),
        offset: 0.0,
    };
    let scrolled = ChatMessage::Scrolled(LOGIN, scroll);
    update(&mut model, 0, Message::Chat(scrolled));
    typed(&mut model, "po");
    assert_eq!(counted(&model), (1, 4), "from the top of the view on");
    typed(&mut model, "pos");
    assert_eq!(sent_to(&model, LOGIN).unwrap().0, entry(4));
    typed(&mut model, "po");
    assert_eq!(counted(&model), (2, 4), "where it was before");
    typed(&mut model, "pole");
    assert_eq!(counted(&model), (1, 2));
    let summary = step(&mut model, 1);
    assert_eq!(summary, entry(7));
    assert!(chat::unfolded(&model, LOGIN, summary));
}

#[test]
fn text_that_streams_in_is_news_only_where_it_is_looked_for() {
    let mut model = finding();
    say(&mut model, LOGIN, "Go on");
    report(&mut model, LOGIN, [Event::TextChunk("One ".into())]);
    typed(&mut model, "two");
    model.take_touched();
    let mut chunk = |text: &str| {
        let came = report(&mut model, LOGIN, [Event::TextChunk(text.into())]).reach;
        model.take_touched();
        let rested = find(&mut model, FindMessage::Rested(LOGIN)).reach;
        let reach = if came == Reach::Model { came } else { rested };
        (reach, told(&model, LOGIN).unwrap().count)
    };
    assert_eq!(chunk("and "), (Reach::Entries, 0));
    assert_eq!(chunk("tw"), (Reach::Entries, 0));
    assert_eq!(chunk("o"), (Reach::Model, 1));
    assert_eq!(chunk(" and"), (Reach::Entries, 1));
    assert_eq!(sent_to(&model, LOGIN), None, "nobody asked to go there");

    // The turn ends, and what the user went to does not fold away.
    let call = CallId(7);
    let tool = command("make");
    report(&mut model, LOGIN, [Event::ToolStarted { call, tool }]);
    assert_eq!(step(&mut model, 1), entry(1));
    let end = [
        Event::TextChunk("Done.".into()),
        Event::TurnEnded(TurnOutcome::Finished),
    ];
    report(&mut model, LOGIN, end);
    assert!(unfolded(&model, LOGIN, entry(1)));
}

/// How many entries were read since this was last asked.
fn read() -> usize {
    crate::model::find::READ.with(|read| read.replace(0))
}

/// A thread that streams, with "sink" looked for in it.
fn streaming() -> Model {
    let mut model = finding();
    // No title is asked for as it answers.
    model.threads.get_mut(&LOGIN).unwrap().title_written = true;
    say(&mut model, LOGIN, "Go on");
    typed(&mut model, "sink");
    model.take_touched();
    read();
    model
}

fn chunk(model: &mut Model, text: &str) -> Vec<Effect> {
    let effects = report(model, LOGIN, [Event::TextChunk(text.into())]).effects;
    model.take_touched();
    effects
}

#[test]
fn text_that_streams_in_is_read_again_only_after_a_rest_and_once_it_is_whole() {
    let mut model = streaming();
    let rests = [Effect::RestFind(LOGIN)];
    let mut asked = 0;
    for _ in 0..10 {
        for _ in 0..15 {
            let effects = chunk(&mut model, "Into the sink. ");
            assert!(effects.is_empty() || effects == rests);
            asked += effects.len();
        }
        let rested = find(&mut model, FindMessage::Rested(LOGIN));
        assert_eq!(rested.reach, Reach::Model, "it found more");
        assert_eq!(rested.effects, rests, "and rests again");
    }
    assert_eq!(asked, 1, "one rest at a time");
    // As it began, and after each rest: not 150 times.
    assert_eq!(read(), 11);
    assert_eq!(counted(&model), (0, 150));

    // Gone to the next one, there are all that came by now.
    chunk(&mut model, "The sink.");
    step(&mut model, -1);
    assert_eq!((counted(&model), read()), ((151, 151), 1));

    // As it ends, without waiting.
    chunk(&mut model, " A sink");
    assert_eq!(counted(&model).1, 151);
    report(&mut model, LOGIN, [Event::TextEnded]);
    model.take_touched();
    assert_eq!((counted(&model).1, read()), (152, 1));
    let rested = find(&mut model, FindMessage::Rested(LOGIN));
    assert_eq!((rested.effects, read()), (Vec::new(), 0), "it is over");
}

#[test]
fn a_thread_out_of_sight_is_looked_through_as_it_comes_in_front() {
    let mut model = streaming();
    chunk(&mut model, "A sink. ");
    assert_eq!(read(), 1);
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    model.take_touched();
    let rested = find(&mut model, FindMessage::Rested(LOGIN));
    assert_eq!(rested.effects, []);
    for _ in 0..20 {
        assert_eq!(chunk(&mut model, "A sink. "), []);
    }
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    report(&mut model, LOGIN, [Event::TextEnded, ended]);
    model.take_touched();
    assert_eq!((counted(&model).1, read()), (1, 0));

    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    assert_eq!(counted(&model).1, 21);
    // The answer and the end of the turn, once each.
    assert_eq!(read(), 2);
}

#[test]
fn the_key_searches_all_threads_where_there_is_none_to_look_in() {
    let mut model = model();
    key(&mut model, MAIN, Action::NewThread);
    let searches = [Effect::FocusSearch(MAIN)];
    assert_eq!(key(&mut model, MAIN, Action::Find), searches);
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    assert_eq!(key(&mut model, MAIN, Action::Find), searches);
    assert_eq!(key(&mut model, MAIN, Action::Search), searches);
}

fn hit(thread: ThreadId, at: Millis, text: &str, words: &str) -> Hit {
    let start = text.find(words).unwrap();
    Hit {
        thread,
        number: 0,
        at,
        users: false,
        line: text.to_owned().into(),
        mark: start..start + words.len(),
        words: words.to_owned().into(),
        text: Arc::from(text),
    }
}

#[test]
fn a_message_that_was_found_is_gone_to_once_the_thread_is_read() {
    let mut model = model();
    let thread = model.threads.get_mut(&RESTING).unwrap();
    *thread = Thread::new(RESTING, thread.desk.clone(), 0);
    thread.session = Some("s-8".into());
    thread.known = Known::Unread;
    threads(&mut model, ThreadMessage::Archived(RESTING));
    assert!(!model.recent.contains(&RESTING));

    let found = hit(RESTING, 20, "The pole is up.", "pole");
    let opened = SearchMessage::Opened(MAIN, found);
    let outcome = update(&mut model, 0, Message::Search(opened));
    assert!(outcome.effects.contains(&Effect::FocusFind(RESTING)));
    assert!(
        !model.threads[&RESTING].archived,
        "it is in the lists again"
    );
    assert_eq!(select::focused(&model, MAIN), Some(tab(RESTING)));
    assert_eq!(sent_to(&model, RESTING), None);

    threads(&mut model, ThreadMessage::Shown(RESTING));
    let says = |at, text: &str| Past::Event {
        at,
        event: Event::TextChunk(text.into()),
    };
    let whole = |at| Past::Event {
        at,
        event: Event::TextEnded,
    };
    let past = vec![
        Past::Prompt {
            at: 1,
            text: "Is the pole up?".into(),
        },
        says(10, "The **pole** is up."),
        whole(10),
        says(20, "The `pole` is up."),
        whole(20),
        Past::Event {
            at: 30,
            event: Event::TurnEnded(TurnOutcome::Finished),
        },
    ];
    report(&mut model, RESTING, [Event::Remembered(Ok(past))]);
    assert_eq!(sent_to(&model, RESTING).unwrap().0, entry(2));
    let told = told(&model, RESTING).unwrap();
    assert_eq!((told.at, told.count), (Some(3), 3));
}

#[test]
fn what_is_looked_for_everywhere_goes_with_each_letter() {
    let mut model = model();
    for (id, archived) in [(LOGIN, false), (OPUS, true)] {
        let thread = model.threads.get_mut(&id).unwrap();
        thread.session = Some(format!("s-{}", id.0).into());
        if archived {
            threads(&mut model, ThreadMessage::Archived(id));
        }
    }
    let typed = |model: &mut Model, text: &str| {
        let changed = ChromeMessage::SearchChanged(MAIN, text.to_owned());
        update(model, 0, Message::Chrome(changed)).effects
    };
    let looks = [Effect::LookForWords(MAIN)];
    // One letter is in all of them.
    assert_eq!(typed(&mut model, "p"), []);
    assert_eq!(typed(&mut model, "po"), looks);
    let wanted = search::wanted(&model, MAIN).unwrap();
    let places: Vec<_> = wanted.places.iter().map(|place| place.thread).collect();
    assert_eq!(places, [LOGIN, OPUS], "what is archived comes last");

    let found = vec![
        hit(LOGIN, 1, "The pole", "po"),
        hit(OPUS, 1, "The port", "po"),
    ];
    let tell = |model: &mut Model, message| {
        update(model, 0, Message::Search(message));
    };
    tell(&mut model, SearchMessage::Found(MAIN, found));
    tell(&mut model, SearchMessage::Ended(MAIN, Vec::new()));
    assert!(!search::looks(&model, MAIN));
    let listed = |model: &Model| -> Vec<String> {
        let hits = search::hits(model, MAIN);
        hits.iter()
            .map(|hit| hit.line[hit.mark.clone()].to_owned())
            .collect()
    };
    // What does not fit any more goes at once, the rest stays until the
    // threads were looked through again.
    assert_eq!(typed(&mut model, "pol"), looks);
    assert!(search::looks(&model, MAIN));
    assert_eq!(listed(&model), ["pol"]);
    assert_eq!(typed(&mut model, "pol "), []);
    let found = vec![hit(LOGIN, 9, "A policy", "pol")];
    tell(&mut model, SearchMessage::Found(MAIN, found));
    tell(
        &mut model,
        SearchMessage::Found(MAIN, vec![hit(LOGIN, 1, "The pole", "pol")]),
    );
    assert_eq!(listed(&model).len(), 2);
    assert_eq!(typed(&mut model, ""), looks, "what goes on is given up");
    assert!(listed(&model).is_empty() && search::wanted(&model, MAIN).is_none());
}

/// The app opens a thread at a message that was found in what OMP kept of it,
/// which is this answer to a question, or this text.
fn opened(past: Vec<Past>, words: &str, text: &str) -> Model {
    let mut model = model();
    let thread = model.threads.get_mut(&RESTING).unwrap();
    *thread = Thread::new(RESTING, thread.desk.clone(), 0);
    thread.session = Some("s-8".into());
    thread.known = Known::Unread;
    let found = Hit {
        mark: 0..0,
        words: words.to_owned().into(),
        ..hit(RESTING, 20, text, "")
    };
    let opened = SearchMessage::Opened(MAIN, found);
    update(&mut model, 0, Message::Search(opened));
    threads(&mut model, ThreadMessage::Shown(RESTING));
    let mut told = vec![Past::Prompt {
        at: 1,
        text: "Go".into(),
    }];
    told.extend(past);
    told.extend(
        [Event::TextEnded, Event::TurnEnded(TurnOutcome::Finished)]
            .map(|event| Past::Event { at: 30, event }),
    );
    report(&mut model, RESTING, [Event::Remembered(Ok(told))]);
    model
}

#[test]
fn a_message_is_gone_to_though_nothing_of_it_is_marked() {
    let says = |at, text: &str| Past::Event {
        at,
        event: Event::TextChunk(text.into()),
    };
    let past = vec![
        says(20, "The pole."),
        says(25, ""),
        Past::Event {
            at: 25,
            event: Event::ToolStarted {
                call: CallId(1),
                tool: command("make"),
            },
        },
        says(28, "Done."),
    ];
    let model = opened(past, "nowhere", "The pole.");
    assert_eq!(told(&model, RESTING).unwrap().count, 0);
    assert_eq!(sent_to(&model, RESTING).unwrap().0, entry(1));
    assert!(unfolded(&model, RESTING, entry(1)), "it is in folded work");
}
