//! Speaking a message: what comes of each press, and of the races between
//! the user, the microphone and what writes it down.

use super::*;
use crate::model::field::{Field, Message as FieldMessage};
use crate::model::terminals::Message as TerminalMessage;
use crate::model::voice::engines::{self, Ready};
use crate::model::voice::{
    self, MOST, Message as VoiceMessage, News, Order, Stage, Strip, listens_unseen, stage, strip,
};

fn voice(model: &mut Model, now: Millis, message: VoiceMessage) -> Outcome {
    update(model, now, Message::Voice(message))
}

fn press(model: &mut Model, thread: ThreadId) -> Vec<Order> {
    told(&voice(model, 0, VoiceMessage::Pressed(thread)).effects)
}

/// What the store is to have done with the microphone.
fn told(effects: &[Effect]) -> Vec<Order> {
    let orders = effects.iter().filter_map(|effect| match effect {
        Effect::Voice(order) => Some(order.clone()),
        _ => None,
    });
    orders.collect()
}

fn start(model: &Model, capture: u32) -> Order {
    Order::Start(capture, model.settings.voice.clone())
}

pub(super) fn hear(model: &mut Model, now: Millis, capture: u32, news: News) -> Outcome {
    let heard = voice(model, now, VoiceMessage::Heard(vec![(capture, news)]));
    unseen(model, heard)
}

pub(super) fn ended(words: &str, error: Option<&str>) -> News {
    News::Ended {
        words: words.to_owned(),
        error: error.map(str::to_owned),
    }
}

/// The thread is listened to as this capture.
pub(super) fn listen(model: &mut Model, thread: ThreadId, capture: u32) {
    let orders = press(model, thread);
    assert_eq!(orders.last(), Some(&start(model, capture)));
    hear(model, 0, capture, News::Recording);
    assert_eq!(stage(model, thread), Some(Stage::Recording));
}

fn write(model: &mut Model, thread: ThreadId, text: &str, caret: Option<u32>) {
    threads(model, ThreadMessage::DraftChanged(thread, text.to_owned()));
    if let Some(at) = caret {
        let field = Field {
            selected: Some((at, at)),
            ..Field::default()
        };
        update(
            model,
            0,
            Message::Field(FieldMessage::Changed(thread, field)),
        );
    }
}

fn draft(model: &Model, thread: ThreadId) -> &str {
    &model.desk(thread).unwrap().draft.text
}

#[test]
fn what_is_said_is_in_the_draft_once_it_is_whole_and_only_then() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    for news in [News::Level(0.2), News::Words("and so".to_owned())] {
        let outcome = hear(&mut model, 0, 1, news);
        assert_eq!(outcome.reach, Reach::Nothing);
        assert_eq!(draft(&model, LOGIN), "");
    }
    // Typed meanwhile, it stays.
    write(&mut model, LOGIN, "He said:", Some(8));
    assert_eq!(press(&mut model, LOGIN), [Order::Stop(1)]);
    assert_eq!(strip(&model, LOGIN), Some(Strip::Finishing));
    // A press too many changes nothing.
    assert_eq!(press(&mut model, LOGIN), []);
    let words = " And so, my fellow Americans.\n";
    hear(&mut model, 0, 1, ended(words, None));
    let whole = "He said: And so, my fellow Americans.";
    assert_eq!(draft(&model, LOGIN), whole);
    assert_eq!(strip(&model, LOGIN), None);
    // OMP tells the end twice, as a frame and as an answer.
    hear(&mut model, 0, 1, ended(words, None));
    assert_eq!(draft(&model, LOGIN), whole);
}

#[test]
fn the_words_go_where_the_caret_is_with_a_space_where_one_fits() {
    for (text, caret, whole) in [
        ("", None, "so it is"),
        ("Well", None, "Well so it is"),
        ("Well\n", None, "Well\nso it is"),
        ("Well then", Some(4), "Well so it is then"),
        ("Well, then", Some(5), "Well, so it is then"),
        ("Well.", Some(4), "Well so it is."),
        ("(then)", Some(1), "(so it is then)"),
        ("then", Some(0), "so it is then"),
        // It counts in UTF-16, and may be past the end of what is left.
        (
            "\u{1f642}\u{e9} then",
            Some(3),
            "\u{1f642}\u{e9} so it is then",
        ),
        ("Well", Some(40), "Well so it is"),
    ] {
        let mut model = model();
        listen(&mut model, LOGIN, 1);
        write(&mut model, LOGIN, text, caret);
        hear(&mut model, 0, 1, ended("so it is", None));
        assert_eq!(draft(&model, LOGIN), whole);
    }
}

#[test]
fn what_is_given_up_leaves_nothing_even_where_it_is_told_of_late() {
    let mut model = model();
    // While the microphone opens, by the cell of the strip or the key.
    press(&mut model, LOGIN);
    let outcome = voice(&mut model, 0, VoiceMessage::Discarded(LOGIN));
    assert_eq!(told(&outcome.effects), [Order::Drop(1)]);
    press(&mut model, LOGIN);
    assert_eq!(press(&mut model, LOGIN), [Order::Drop(2)]);
    assert_eq!(strip(&model, LOGIN), None);

    listen(&mut model, LOGIN, 3);
    for (capture, news) in [
        (1, News::Recording),
        (1, ended("gone", None)),
        (2, ended("", Some("Cancelled"))),
        (2, News::Words("gone".to_owned())),
    ] {
        hear(&mut model, 0, capture, news);
    }
    assert_eq!(stage(&model, LOGIN), Some(Stage::Recording));
    voice(&mut model, 0, VoiceMessage::Discarded(LOGIN));
    hear(&mut model, 0, 3, ended("gone", None));
    assert_eq!(
        (draft(&model, LOGIN), strip(&model, LOGIN)),
        ("", None),
        "nothing is kept"
    );
}

#[test]
fn a_process_that_dies_keeps_what_was_made_out_and_says_why() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    hear(&mut model, 0, 1, News::Words("And so".to_owned()));
    hear(&mut model, 0, 1, ended("", Some("OMP stopped.")));
    assert_eq!(draft(&model, LOGIN), "And so");
    let failed = Strip::Failed("OMP stopped.".into());
    assert_eq!(strip(&model, LOGIN), Some(failed));
    // It is told until the user is done with it, or tries again.
    listen(&mut model, LOGIN, 2);
    hear(&mut model, 0, 2, ended("", Some("OMP stopped.")));
    voice(&mut model, 0, VoiceMessage::Discarded(LOGIN));
    assert_eq!(strip(&model, LOGIN), None);
}

#[test]
fn silence_is_said_quietly_for_a_moment() {
    let mut model = model();
    write(&mut model, LOGIN, "As it was", None);
    listen(&mut model, LOGIN, 1);
    press(&mut model, LOGIN);
    hear(&mut model, 1_000, 1, ended(" ", None));
    assert_eq!(draft(&model, LOGIN), "As it was");
    assert_eq!(strip(&model, LOGIN), Some(Strip::Silence));
    voice(&mut model, 6_000, VoiceMessage::Ticked);
    assert_eq!(strip(&model, LOGIN), None);
}

#[test]
fn another_threads_microphone_ends_the_first_whose_words_stay_its_own() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    let next = start(&model, 2);
    assert_eq!(press(&mut model, OPUS), [Order::Stop(1), next]);
    assert_eq!(stage(&model, LOGIN), Some(Stage::Finishing));
    assert_eq!(stage(&model, OPUS), Some(Stage::Starting));
    hear(&mut model, 0, 1, ended("for the login", None));
    hear(&mut model, 0, 2, News::Recording);
    hear(&mut model, 0, 2, ended("for the player", None));
    assert_eq!(draft(&model, LOGIN), "for the login");
    assert_eq!(draft(&model, OPUS), "for the player");
}

#[test]
fn a_microphone_closes_with_its_tab_and_not_behind_another() {
    // The second tab of the main window, so out of sight.
    let mut model = model();
    listen(&mut model, OPUS, 1);
    assert_eq!(listens_unseen(&model, MAIN, false), Some(OPUS));
    windows(&mut model, WindowMessage::Show(MAIN, tab(OPUS)));
    assert_eq!(listens_unseen(&model, MAIN, false), None);
    // In a window of its own, the others tell of it.
    windows(&mut model, WindowMessage::Moved(tab(OPUS), None));
    assert_eq!(stage(&model, OPUS), Some(Stage::Recording));
    assert_eq!(listens_unseen(&model, MAIN, false), Some(OPUS));

    let window = model.windows.window_of(tab(OPUS)).unwrap();
    let close = WindowMessage::Tabs(window, TabMessage::Close(tab(OPUS)));
    assert_eq!(told(&windows(&mut model, close).effects), [Order::Drop(1)]);
    assert_eq!(stage(&model, OPUS), None);

    listen(&mut model, LOGIN, 2);
    let archived = threads(&mut model, ThreadMessage::Archived(LOGIN));
    assert_eq!(told(&archived.effects), [Order::Drop(2)]);
    hear(&mut model, 0, 2, ended("gone", None));
    assert_eq!(draft(&model, LOGIN), "");
}

#[test]
fn a_split_pane_is_in_sight_unless_one_pane_shows_alone() {
    let mut model = model();
    let aside = WindowMessage::OpenAside {
        window: MAIN,
        kind: tab(OPUS),
        side: Placement::Right,
        area: area(),
    };
    windows(&mut model, aside);
    listen(&mut model, LOGIN, 1);
    assert_eq!(
        model.windows.get(MAIN).unwrap().tabs.focus(),
        Some(tab(OPUS))
    );
    assert_eq!(listens_unseen(&model, MAIN, false), None);
    assert_eq!(listens_unseen(&model, MAIN, true), Some(LOGIN));
    key(&mut model, MAIN, Action::Zoom);
    assert_eq!(listens_unseen(&model, MAIN, false), Some(LOGIN));
}

#[test]
fn a_composer_under_a_terminal_is_out_of_sight() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    assert_eq!(listens_unseen(&model, MAIN, false), None);
    let toggle = Message::Terminals(TerminalMessage::Toggled(MAIN));
    update(&mut model, 0, toggle.clone());
    assert_eq!(listens_unseen(&model, MAIN, false), Some(LOGIN));
    update(&mut model, 0, toggle);
    assert_eq!(listens_unseen(&model, MAIN, false), None);
}

#[test]
fn it_listens_for_five_minutes_at_the_most_and_keeps_the_words() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    let tick = |model: &mut Model, at| voice(model, at, VoiceMessage::Ticked);
    assert_eq!(tick(&mut model, MOST - 1).reach, Reach::Nothing);
    let late = tick(&mut model, MOST);
    assert_eq!(told(&late.effects), [Order::Stop(1)]);
    hear(&mut model, MOST, 1, ended("a long story", None));
    assert_eq!(draft(&model, LOGIN), "a long story");
    assert_eq!(strip(&model, LOGIN), Some(Strip::Long));
}

#[test]
fn a_message_sent_while_it_listens_goes_out_with_the_words() {
    let mut model = model();
    write(&mut model, RESTING, "Tell me:", None);
    windows(&mut model, WindowMessage::Show(MAIN, tab(RESTING)));
    listen(&mut model, RESTING, 1);
    let sent = threads(&mut model, ThreadMessage::Sent(RESTING));
    assert_eq!(told(&sent.effects), [Order::Stop(1)]);
    assert!(orders(&sent).is_empty(), "it waits for them");
    assert!(!voice::can_send(&model, RESTING));
    let outcome = hear(&mut model, 0, 1, ended("what is this?", None));
    let [Command::Prompt { text, .. }] = orders(&outcome)[..] else {
        panic!("{:?}", outcome.effects);
    };
    assert_eq!(text.as_str(), "Tell me: what is this?");
    assert_eq!(draft(&model, RESTING), "");

    // Before the microphone is open there are none to wait for.
    press(&mut model, OPUS);
    let nothing = threads(&mut model, ThreadMessage::Sent(OPUS));
    assert_eq!(told(&nothing.effects), [Order::Drop(2)]);
    assert!(model.threads[&OPUS].queue.is_empty());
    write(&mut model, OPUS, "Go on", None);
    press(&mut model, OPUS);
    threads(&mut model, ThreadMessage::Sent(OPUS));
    assert_eq!((stage(&model, OPUS), draft(&model, OPUS)), (None, ""));
}

#[test]
fn what_broke_down_is_not_sent() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    let outcome = hear(&mut model, 0, 1, ended("half of", Some("No network")));
    assert!(orders(&outcome).is_empty());
    assert_eq!(draft(&model, LOGIN), "half of");
}

#[test]
fn a_tap_of_the_key_goes_on_listening_and_a_hold_does_not() {
    let dictate = |model: &mut Model, now| {
        let message = Message::Key {
            window: MAIN,
            action: Action::Dictate,
            area: area(),
        };
        told(&update(model, now, message).effects)
    };
    let release = |model: &mut Model, now| told(&voice(model, now, VoiceMessage::Released).effects);
    let mut model = model();
    update(
        &mut model,
        0,
        Message::Windows(WindowMessage::Focused(MAIN)),
    );

    assert_eq!(dictate(&mut model, 0), [start(&model, 1)]);
    assert_eq!(release(&mut model, 200), []);
    hear(&mut model, 300, 1, News::Recording);
    assert_eq!(dictate(&mut model, 5_000), [Order::Stop(1)]);
    assert_eq!(release(&mut model, 9_000), []);
    hear(&mut model, 9_000, 1, ended("", None));

    dictate(&mut model, 10_000);
    hear(&mut model, 10_100, 2, News::Recording);
    assert_eq!(release(&mut model, 12_000), [Order::Stop(2)]);
    hear(&mut model, 12_100, 2, ended("held", None));
    assert_eq!(draft(&model, LOGIN), "held");

    // Of a window that is left, the key is never told to come up.
    dictate(&mut model, 20_000);
    hear(&mut model, 20_100, 3, News::Recording);
    let left = Message::Windows(WindowMessage::Blurred(MAIN));
    assert_eq!(
        told(&update(&mut model, 22_000, left).effects),
        [Order::Stop(3)]
    );
}

#[test]
fn nothing_is_heard_before_there_is_an_engine_nor_once_there_is_unless_asked() {
    let mut model = model();
    for ready in [
        Ready::Missing(800),
        Ready::NeedsKey,
        Ready::Downloading(None),
    ] {
        engines::stand_in(&mut model, ready);
        assert_eq!(press(&mut model, LOGIN), []);
        assert_eq!(strip(&model, LOGIN), Some(Strip::Setup));
    }
    engines::stand_in(&mut model, Ready::Yes);
    assert_eq!(stage(&model, LOGIN), None);
    listen(&mut model, LOGIN, 1);

    // Turned off, it does not go on.
    model.settings.voice.on = false;
    let outcome = voice(&mut model, 0, VoiceMessage::Ticked);
    assert_eq!(told(&outcome.effects), [Order::Drop(1)]);
    assert_eq!(press(&mut model, LOGIN), []);
}

#[test]
fn a_stop_takes_back_a_message_that_waits_for_its_words() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    threads(&mut model, ThreadMessage::Stopped(LOGIN));
    let outcome = hear(&mut model, 0, 1, ended("and then this", None));
    assert!(orders(&outcome).is_empty(), "{:?}", outcome.effects);
    assert_eq!(draft(&model, LOGIN), "and then this");
}

#[test]
fn words_answer_only_the_question_that_was_open_as_they_were_sent() {
    let asks = |model: &mut Model, request| {
        let question = Question {
            request: RequestId(request),
            text: "Delete the database?".into(),
            choices: Vec::new(),
            many: false,
        };
        report(model, LOGIN, [Event::QuestionAsked(question)]);
    };
    // It comes after they were sent: they were for the queue.
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    asks(&mut model, 7);
    let outcome = hear(&mut model, 0, 1, ended("yes, and update the readme", None));
    assert!(orders(&outcome).is_empty(), "{:?}", outcome.effects);
    assert_eq!(draft(&model, LOGIN), "yes, and update the readme");

    // It was there: they are its answer.
    write(&mut model, LOGIN, "", None);
    listen(&mut model, LOGIN, 2);
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    let outcome = hear(&mut model, 0, 2, ended("No.", None));
    assert!(matches!(orders(&outcome)[..], [Command::Reply { .. }]));

    // Another took its place.
    asks(&mut model, 8);
    listen(&mut model, LOGIN, 3);
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    let given = ThreadMessage::Replied {
        thread: LOGIN,
        request: RequestId(8),
        text: "Go".into(),
    };
    threads(&mut model, given);
    asks(&mut model, 9);
    let outcome = hear(&mut model, 0, 3, ended("Yes.", None));
    assert!(orders(&outcome).is_empty(), "{:?}", outcome.effects);
}

#[test]
fn words_that_took_the_whole_time_are_sent_where_that_was_asked() {
    let mut model = model();
    windows(&mut model, WindowMessage::Show(MAIN, tab(RESTING)));
    listen(&mut model, RESTING, 1);
    voice(&mut model, MOST, VoiceMessage::Ticked);
    threads(&mut model, ThreadMessage::Sent(RESTING));
    let outcome = hear(&mut model, MOST, 1, ended("a long story", None));
    assert!(matches!(orders(&outcome)[..], [Command::Prompt { .. }]));
    assert_eq!(strip(&model, RESTING), None);
}

#[test]
fn where_nothing_was_heard_nothing_is_sent() {
    let mut model = model();
    windows(&mut model, WindowMessage::Show(MAIN, tab(RESTING)));
    write(&mut model, RESTING, "Review this:", None);
    listen(&mut model, RESTING, 1);
    threads(&mut model, ThreadMessage::Sent(RESTING));
    let outcome = hear(&mut model, 0, 1, ended("", None));
    assert!(orders(&outcome).is_empty(), "{:?}", outcome.effects);
    assert_eq!(draft(&model, RESTING), "Review this:");
    assert_eq!(strip(&model, RESTING), Some(Strip::Silence));
}

#[test]
fn a_key_let_go_before_the_microphone_is_open_says_why_nothing_came() {
    let mut model = model();
    update(
        &mut model,
        0,
        Message::Windows(WindowMessage::Focused(MAIN)),
    );
    let dictate = Message::Key {
        window: MAIN,
        action: Action::Dictate,
        area: area(),
    };
    update(&mut model, 0, dictate);
    voice(&mut model, 5_000, VoiceMessage::Released);
    assert_eq!(stage(&model, LOGIN), None);
    assert!(strip(&model, LOGIN).is_some());
    voice(&mut model, 10_000, VoiceMessage::Ticked);
    assert_eq!(strip(&model, LOGIN), None);
}

#[test]
fn the_apps_own_commands_do_not_wait_for_words_nor_lose_them() {
    let mut model = model();
    listen(&mut model, LOGIN, 1);
    let sent = say_to(&mut model, LOGIN, "/effort high");
    assert!(told(&sent.effects).is_empty());
    assert_eq!(
        model.desk(LOGIN).unwrap().setup.effort,
        crate::agent::Effort::High
    );
    assert_eq!(stage(&model, LOGIN), Some(Stage::Recording));

    // It goes on in the thread that takes the place of this one.
    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    assert!(told(&say_to(&mut model, LOGIN, "/new").effects).is_empty());
    let new = select::current(&model, MAIN).unwrap();
    assert_ne!(new, LOGIN);
    assert_eq!(stage(&model, new), Some(Stage::Recording));
    hear(&mut model, 0, 1, ended("all I said", None));
    assert_eq!(draft(&model, new), "all I said");
    assert_eq!(draft(&model, LOGIN), "");

    // With a message for that one, the words are the end of it.
    listen(&mut model, new, 2);
    let sent = say_to(&mut model, new, "/new Look at this:");
    assert_eq!(told(&sent.effects), [Order::Stop(2)]);
    let outcome = hear(&mut model, 0, 2, ended("the tests", None));
    let [Command::Prompt { text, .. }] = orders(&outcome)[..] else {
        panic!("{:?}", outcome.effects);
    };
    assert_eq!(text.as_str(), "Look at this: the tests");
}
