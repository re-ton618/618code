use super::*;
use crate::agent::{Event, News, Report, Slash, Slashes};
use crate::model::subagents;
use crate::model::threads::Message as ThreadMessage;

const THREAD: ThreadId = ThreadId(1);

/// The test world, with an agent that knows a command and a skill.
fn world() -> Model {
    let mut model = crate::testing::world();
    let slash = |name: &'static str, takes: &'static str, skill| Slash {
        name: name.into(),
        about: "What it does".into(),
        takes: takes.into(),
        skill,
    };
    let slashes = Slashes {
        offered: vec![
            slash("compact", "[focus]", false),
            slash("skill:omarchy", "", true),
        ],
        refused: Vec::new(),
    };
    let project = model.desk(THREAD).unwrap().project;
    model.commands.know(project, slashes);
    model
}

fn send(model: &mut Model, message: Message) -> Outcome {
    update_model(model, 0, super::super::Message::Hints(message))
}

/// Types the text in the field, as the system tells of it, up to its `|`.
fn write(model: &mut Model, text: &str) -> Vec<Effect> {
    let at = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let caret = token::unit_at(&text, at);
    let changed = ThreadMessage::DraftChanged(THREAD, text);
    let mut effects = update_model(model, 0, super::super::Message::Threads(changed)).effects;
    effects.extend(send(model, Message::Caret(THREAD, Some(caret))).effects);
    effects.retain(|effect| *effect != Effect::SaveWork);
    effects
}

fn keys(model: &Model) -> Vec<String> {
    let rows = rows(model, THREAD);
    rows.iter().map(|row| row.key.to_string()).collect()
}

fn listed(paths: &[&str]) -> Arc<Names> {
    let paths = paths.iter().map(|&path| path.to_owned());
    Arc::new(Names::new(paths.collect()))
}

/// The folder of the thread's project has these.
fn list(model: &mut Model, names: &Arc<Names>) {
    let project = model.desk(THREAD).unwrap().project;
    let folder = model.project(project).unwrap().folder.clone();
    let told = send(model, Message::Listed(project, folder, names.clone()));
    assert_eq!(told.effects, [Effect::FindNames]);
    send(model, Message::ListEnded(project));
}

/// What is wanted is looked for, and found.
fn find(model: &mut Model) {
    let (names, query) = wanted(model).unwrap();
    let hits = names.find(&query);
    send(model, Message::Found { names, query, hits });
}

/// What is written for the chosen row, over what, and what is before the
/// caret then.
fn taken(model: &mut Model) -> (Range<u32>, String, u32) {
    let effects = send(model, Message::Taken(None)).effects;
    let [Effect::Write(THREAD, written)] = &effects[..] else {
        panic!("{effects:?}");
    };
    (written.over.clone(), written.text.clone(), written.caret)
}

#[test]
fn the_menu_opens_as_one_types_and_not_as_the_caret_comes_by() {
    let mut model = world();
    write(&mut model, "/|");
    assert!(!keys(&model).is_empty());
    // Another tab of the same window has its own field.
    assert!(rows(&model, ThreadId(2)).is_empty());
    send(&mut model, Message::Caret(THREAD, Some(0)));
    assert!(keys(&model).is_empty());
    send(&mut model, Message::Caret(THREAD, Some(1)));
    assert!(keys(&model).is_empty());

    // It goes as the field is left, or sends.
    write(&mut model, "/c|");
    assert!(!keys(&model).is_empty());
    send(&mut model, Message::Caret(THREAD, None));
    assert!(keys(&model).is_empty());
    write(&mut model, "/c|");
    let sent = super::super::Message::Threads(ThreadMessage::Sent(THREAD));
    update_model(&mut model, 0, sent);
    assert!(keys(&model).is_empty());
}

#[test]
fn escape_closes_it_for_what_is_being_typed() {
    let mut model = world();
    write(&mut model, "/|");
    send(&mut model, Message::Closed);
    write(&mut model, "/c|");
    assert!(keys(&model).is_empty());
    // Begun again, it is another.
    write(&mut model, "|");
    write(&mut model, "/|");
    assert!(!keys(&model).is_empty());
}

#[test]
fn the_folder_is_listed_as_it_opens_and_again_as_it_changes() {
    let mut model = world();
    let project = model.desk(THREAD).unwrap().project;
    let effects = write(&mut model, "@|");
    assert_eq!(effects, [Effect::ListNames(project, Again::No)]);
    list(&mut model, &listed(&["src/main.rs", "a.txt"]));
    find(&mut model);
    assert_eq!(keys(&model), ["src", "a.txt", "src/main.rs"]);
    assert_eq!(write(&mut model, "@m|"), [Effect::FindNames]);

    model.look_at(project);
    let again = Effect::ListNames(project, Again::InAWhile);
    let caret = || Message::Caret(THREAD, Some(2));
    assert_eq!(send(&mut model, caret()).effects, [again]);
    // Once at a time.
    model.look_at(project);
    assert_eq!(send(&mut model, caret()).effects, []);

    write(&mut model, "@m |");
    model.hints.listing = None;
    let effects = write(&mut model, "@m @|");
    let now = Effect::ListNames(project, Again::Now);
    assert_eq!(effects, [now, Effect::FindNames]);
}

#[test]
fn what_was_found_is_narrowed_until_the_answer_and_a_late_one_is_dropped() {
    let mut model = world();
    write(&mut model, "@m|");
    list(&mut model, &listed(&["map.rs", "main.rs", "src/mail.rs"]));
    let (names, query) = wanted(&model).unwrap();
    find(&mut model);
    write(&mut model, "@ma|");
    write(&mut model, "@mai|");
    assert_eq!(keys(&model), ["main.rs", "src/mail.rs"]);
    let hits = names.find(&query);
    send(&mut model, Message::Found { names, query, hits });
    assert_eq!(keys(&model), ["main.rs", "src/mail.rs"]);
    write(&mut model, "@maix|");
    assert!(keys(&model).is_empty());
}

#[test]
fn the_arrows_go_around_and_what_they_chose_stays_chosen() {
    let mut model = world();
    write(&mut model, "@|");
    list(&mut model, &listed(&["a", "b", "c"]));
    find(&mut model);
    send(&mut model, Message::Moved(-1));
    assert_eq!(chosen(&model, THREAD), 2);
    send(&mut model, Message::Moved(1));
    send(&mut model, Message::Moved(1));
    assert_eq!(chosen(&model, THREAD), 1);
    // It was another place in the list.
    let project = model.desk(THREAD).unwrap().project;
    model.hints.listing = Some(project);
    list(&mut model, &listed(&["a", "a2", "b"]));
    find(&mut model);
    assert_eq!(chosen(&model, THREAD), 2);
    write(&mut model, "@a|");
    assert_eq!(chosen(&model, THREAD), 0);
}

#[test]
fn a_file_goes_in_for_what_was_typed_of_it() {
    let mut model = world();
    write(&mut model, "\u{1f980}\u{65e5} @ma| and so on");
    list(
        &mut model,
        &listed(&["src/main.rs", "my notes/\u{e4} b.md"]),
    );
    find(&mut model);
    // Past the space that is there.
    assert_eq!(taken(&mut model), (4..8, "@src/main.rs ".to_owned(), 17));
    write(&mut model, "@ma|\nand");
    find(&mut model);
    assert_eq!(taken(&mut model), (0..3, "@src/main.rs ".to_owned(), 13));

    // In a folder one goes on, in its quotes if it needs them.
    write(&mut model, "@src|");
    find(&mut model);
    assert_eq!(taken(&mut model), (0..4, "@src/".to_owned(), 5));
    write(&mut model, "@my|");
    find(&mut model);
    assert_eq!(taken(&mut model), (0..3, "@\"my notes/\"".to_owned(), 11));
    write(&mut model, "@\"my notes/|\"");
    find(&mut model);
    let written = "@\"my notes/\u{e4} b.md\" ".to_owned();
    assert_eq!(taken(&mut model), (0..12, written, 19));
}

#[test]
fn a_command_of_the_apps_runs_and_the_rest_are_written() {
    let mut model = world();
    let draft = |model: &Model| model.desk(THREAD).unwrap().draft.text.clone();
    write(&mut model, "/ne|");
    let effects = send(&mut model, Message::Taken(None)).effects;
    assert!(
        !effects
            .iter()
            .any(|effect| matches!(effect, Effect::Write(..)))
    );
    assert_eq!(draft(&model), "");

    // One that takes something is run with that.
    write(&mut model, "/eff|");
    assert_eq!(taken(&mut model).1, "/effort ");
    write(&mut model, "/effort hi| and then this");
    send(&mut model, Message::Taken(None));
    assert_eq!(draft(&model), "and then this");
    write(&mut model, "/compa|");
    assert_eq!(taken(&mut model), (0..6, "/compact ".to_owned(), 9));
}

#[test]
fn enter_sends_what_is_whole_and_takes_what_is_not() {
    let mut model = world();
    for (text, takes) in [
        ("/compac|", true),
        ("/compact|", false),
        ("/skill:omarchy|", false),
        ("/effort|", true),
        ("/effort high|", true),
        ("/nothing-like-it|", false),
    ] {
        write(&mut model, text);
        assert_eq!(enter_takes(&model, THREAD), takes, "{text}");
    }
}

#[test]
fn one_that_works_for_another_is_told_of_files_and_given_no_commands() {
    let mut model = world();
    let event = Event::Subagent {
        name: "Reader".into(),
        news: News::Began,
    };
    let report = Report {
        thread: THREAD,
        at: 0,
        event,
    };
    update_model(&mut model, 0, super::super::Message::Agents(vec![report]));
    let handed = subagents::of(&model, THREAD)[0];
    let mut write = |text: &str| {
        let changed = ThreadMessage::DraftChanged(handed, text.to_owned());
        update_model(&mut model, 0, super::super::Message::Threads(changed));
        send(&mut model, Message::Caret(handed, Some(1)));
        model.hints.listing.is_some()
    };
    assert!(!write("/"));
    assert!(write("@"));
    write("/");
    assert!(rows(&model, handed).is_empty());
}
