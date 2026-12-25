//! What a thread is called: its first line, until a model wrote a title.

use super::*;
use crate::agent::{Agent, News, SideOrder};
use crate::model::settings::Message as SettingsMessage;
use crate::model::{side_questions, subagents};

/// A thread in which the user said this first.
fn begun(model: &mut Model, text: &str) -> ThreadId {
    model.start(0, MAIN, None, None);
    let id = select::current(model, MAIN).unwrap();
    say(model, id, text);
    id
}

fn answers(model: &mut Model, id: ThreadId) -> Outcome {
    report(model, id, [Event::TextChunk("I will".into())])
}

fn ends(model: &mut Model, id: ThreadId) {
    report(model, id, [Event::TurnEnded(TurnOutcome::Finished)]);
}

fn asks(outcome: &Outcome) -> bool {
    orders(outcome).contains(&&Command::Title)
}

fn titled(model: &mut Model, id: ThreadId, title: &'static str) -> Outcome {
    report(model, id, [Event::Titled(title.into())])
}

fn title(model: &Model, id: ThreadId) -> &str {
    model.threads[&id].title.as_str()
}

/// The next run of the app, on what this one kept.
fn next(model: &Model) -> Model {
    let work = serde_json::to_string(&model.work(0)).unwrap();
    let work = serde_json::from_str(&work).unwrap();
    Model::new(model.settings.clone(), &work, 0, None)
}

#[test]
fn the_first_line_stands_until_there_is_a_title_which_is_asked_for_once() {
    let mut model = model();
    let id = begun(&mut model, "Look at the login\nand mend it");
    assert_eq!(title(&model, id), "Look at the login");
    assert!(asks(&answers(&mut model, id)));
    assert!(!asks(&answers(&mut model, id)), "it is on its way");
    // It may come after the turn.
    ends(&mut model, id);
    let told = titled(&mut model, id, "Fix login");
    assert_eq!(told.reach, Reach::Model);
    assert_eq!(told.effects, [Effect::SaveWork]);
    assert_eq!(title(&model, id), "Fix login");
    // Each process tells of it again, which is no news.
    assert_eq!(titled(&mut model, id, "Fix login"), Reach::Nothing.into());

    say(&mut model, id, "And the logout");
    assert!(!asks(&answers(&mut model, id)));
    report(&mut model, id, [Event::SessionNamed("s-1".into())]);
    ends(&mut model, id);
    let mut next = next(&model);
    assert_eq!(title(&next, id), "Fix login");
    say(&mut next, id, "Go on");
    assert!(!asks(&answers(&mut next, id)));
    // It got another in a terminal meanwhile.
    titled(&mut next, id, "Fix login and logout");
    assert_eq!(title(&next, id), "Fix login and logout");
}

#[test]
fn where_no_title_came_the_next_turn_asks_once_more() {
    let mut model = model();
    let id = begun(&mut model, "hi");
    assert!(asks(&answers(&mut model, id)));
    ends(&mut model, id);
    assert_eq!(title(&model, id), "hi");
    say(&mut model, id, "The build is red");
    // It may think or ask for something long before it says a word.
    assert!(asks(&report(&mut model, id, [approval(1)])));
    assert_eq!(title(&model, id), "hi");
}

#[test]
fn a_title_that_never_comes_is_asked_for_three_times_in_all() {
    for agent in Agent::ALL {
        let mut model = model();
        let id = begun(&mut model, "hi");
        model.threads.get_mut(&id).unwrap().desk.setup.agent = agent;
        let mut asked = 0;
        for turn in 0..6 {
            if turn > 0 {
                say(&mut model, id, "thanks");
            }
            let effects = answers(&mut model, id).effects;
            let of_title = |of: &&Effect| match of {
                Effect::WriteTitle(_) => true,
                Effect::Order(order) => order.command == Command::Title,
                _ => false,
            };
            asked += effects.iter().filter(of_title).count();
            ends(&mut model, id);
            // The count goes on in the next run.
            model = next(&model);
        }
        assert_eq!(asked, 3, "{agent:?}");
    }
}

#[test]
fn a_title_may_be_the_words_for_a_thread_without_one() {
    let mut model = model();
    let id = begun(&mut model, "What is a new thread?");
    titled(&mut model, id, UNTITLED);
    ends(&mut model, id);
    say(&mut model, id, "ok go on please");
    assert_eq!(title(&model, id), UNTITLED);
}

#[test]
fn none_is_asked_for_where_the_setting_is_off_but_one_that_is_there_shows() {
    let mut model = model();
    let off = Message::Settings(SettingsMessage::TitlesTurned(false));
    update(&mut model, 0, off);
    let id = begun(&mut model, "Look at the login");
    assert!(!asks(&answers(&mut model, id)));
    titled(&mut model, id, "Fix login");
    assert_eq!(title(&model, id), "Fix login");
}

#[test]
fn one_whose_agent_writes_none_has_another_write_it() {
    let mut model = model();
    let id = begun(&mut model, "hi");
    model.threads.get_mut(&id).unwrap().desk.setup.agent = Agent::Pi;
    let answered = answers(&mut model, id);
    assert!(!asks(&answered));
    assert!(answered.effects.contains(&Effect::WriteTitle(id)));
    ends(&mut model, id);
    for text in ["What is red?", "The build is red"] {
        say(&mut model, id, text);
        ends(&mut model, id);
    }
    let said = model.threads[&id].said_first_and_last();
    assert_eq!(said, ["hi", "The build is red"]);
}

#[test]
fn a_title_is_one_line_that_can_be_seen_and_not_endless() {
    let mut model = model();
    for (written, shows) in [
        ("Fix\u{1b}[2J the\n login\t", "Fix [2J the login"),
        ("Fix \u{202e}nigol\u{200b}", "Fix nigol"),
    ] {
        titled(&mut model, LOGIN, written);
        assert_eq!(title(&model, LOGIN), shows);
    }
    let long: &'static str = "word ".repeat(100).leak();
    titled(&mut model, LOGIN, long);
    assert!(title(&model, LOGIN).chars().count() <= 81);
    // Nothing is no title.
    titled(&mut model, LOGIN, "Fix login");
    titled(&mut model, LOGIN, " \u{200b}\n");
    assert_eq!(title(&model, LOGIN), "Fix login");
}

#[test]
fn what_works_for_a_thread_or_is_about_it_keeps_its_name() {
    let mut model = model();
    let name = "Panther";
    let news = News::Began;
    let began = Event::Subagent {
        name: name.into(),
        news,
    };
    report(&mut model, LOGIN, [began]);
    let subagent = subagents::of(&model, LOGIN)[0];
    threads(&mut model, ThreadMessage::AskOnSide(LOGIN));
    let side = side_questions::of(&model, LOGIN).unwrap();
    for id in [subagent, side] {
        let before = title(&model, id).to_owned();
        titled(&mut model, id, "Fix login");
        assert_eq!(title(&model, id), before);
    }
    let past = Event::Side(Box::new(Event::Remembered(Ok(Vec::new()))));
    report(&mut model, LOGIN, [past]);
    let asked = say(&mut model, side, "Why?");
    let asked = orders(&asked);
    assert!(matches!(asked[..], [Command::Side(SideOrder::Ask { .. })]));
    let told = Event::Side(Box::new(Event::TextChunk("As".into())));
    let told = report(&mut model, LOGIN, [told]);
    assert!(!asks(&told));
}
