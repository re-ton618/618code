use super::*;
use crate::agent::{Agent, Event, News, Report, Slash, Slashes};
use crate::model::field::{Field, Message as FieldMessage};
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
    };
    let project = model.desk(THREAD).unwrap().project;
    model.commands.know(project, Agent::Omp, slashes);
    model
}

fn send(model: &mut Model, message: Message) -> Outcome {
    update_model(model, 0, super::super::Message::Hints(message))
}

/// The caret of the thread's field is there; none without the keyboard.
fn caret_at(model: &mut Model, thread: ThreadId, at: Option<u32>) -> Outcome {
    let field = Field {
        selected: at.map(|at| (at, at)),
        focused: at.is_some(),
        composing: false,
    };
    let changed = FieldMessage::Changed(thread, field);
    update_model(model, 0, super::super::Message::Field(changed))
}

/// Types the text in the field, as the system tells of it, up to its `|`.
fn write(model: &mut Model, text: &str) -> Vec<Effect> {
    let at = text.find('|').expect("a caret");
    let text = text.replacen('|', "", 1);
    let caret = units(&text[..at]);
    let changed = ThreadMessage::DraftChanged(THREAD, text);
    let mut effects = update_model(model, 0, super::super::Message::Threads(changed)).effects;
    effects.extend(caret_at(model, THREAD, Some(caret)).effects);
    effects.retain(|effect| !matches!(effect, Effect::SaveWork | Effect::CheckPath(..)));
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
    (
        written.over.clone().unwrap(),
        written.text.clone(),
        written.caret.unwrap(),
    )
}

#[test]
fn the_menu_opens_as_one_types_and_not_as_the_caret_comes_by() {
    let mut model = world();
    write(&mut model, "/|");
    assert!(!keys(&model).is_empty());
    // Another tab of the same window has its own field.
    assert!(rows(&model, ThreadId(2)).is_empty());
    caret_at(&mut model, THREAD, Some(0));
    assert!(keys(&model).is_empty());
    caret_at(&mut model, THREAD, Some(1));
    assert!(keys(&model).is_empty());

    // It goes as the field is left, or sends.
    write(&mut model, "/c|");
    assert!(!keys(&model).is_empty());
    caret_at(&mut model, THREAD, None);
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
    let caret = |model: &mut Model| caret_at(model, THREAD, Some(2)).effects;
    assert_eq!(caret(&mut model), [again]);
    // Once at a time.
    model.look_at(project);
    assert_eq!(caret(&mut model), []);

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
        assert_eq!(enter_takes(&model, THREAD), Some(takes), "{text}");
    }
}

#[test]
fn enter_waits_until_it_is_known_what_there_is() {
    for (there, sends) in [(There::File, true), (There::Nothing, false)] {
        let mut model = world();
        write(&mut model, "@.env|");
        list(&mut model, &listed(&[".env.example"]));
        find(&mut model);
        let entered = send(&mut model, Message::Entered(THREAD));
        assert_eq!(entered.effects, []);
        // What there is at another path is no answer.
        send(&mut model, Message::Checked(".en".to_owned(), There::File));
        assert!(!model.desk(THREAD).unwrap().draft.text.is_empty());
        let answer = Message::Checked(".env".to_owned(), there);
        let effects = send(&mut model, answer).effects;
        let took = effects.iter().any(|of| matches!(of, Effect::Write(..)));
        assert_eq!(took, !sends);
        assert_eq!(model.desk(THREAD).unwrap().draft.text.is_empty(), sends);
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
        caret_at(&mut model, handed, Some(1));
        model.hints.listing.is_some()
    };
    assert!(!write("/"));
    assert!(write("@"));
    write("/");
    assert!(rows(&model, handed).is_empty());
}

#[test]
fn all_of_the_word_goes_and_not_only_what_is_before_the_caret() {
    let mut model = world();
    write(&mut model, "Fix @src/mai|n.rs please");
    list(&mut model, &listed(&["src/main.rs", "a b.md"]));
    find(&mut model);
    let written = "@src/main.rs ".to_owned();
    assert_eq!(taken(&mut model), (4..17, written, 17));
    write(&mut model, "Fix @\"a| b.md\", please");
    find(&mut model);
    assert_eq!(taken(&mut model), (4..13, "@\"a b.md\" ".to_owned(), 14));

    write(&mut model, "/ne|w");
    send(&mut model, Message::Taken(None));
    assert_eq!(model.desk(THREAD).unwrap().draft.text, "");
}

#[test]
fn what_is_typed_after_the_caret_opens_nothing_as_an_arrow_comes_by() {
    let changed = |model: &mut Model, text: &str| {
        let changed = ThreadMessage::DraftChanged(THREAD, text.to_owned());
        update_model(model, 0, super::super::Message::Threads(changed));
    };
    let is_open = |model: &Model| model.hints.open.is_some();

    // Deleted forward, the text changes and the caret does not.
    let mut model = world();
    write(&mut model, "x @ma |ab");
    changed(&mut model, "x @ma b");
    caret_at(&mut model, THREAD, Some(5));
    assert!(!is_open(&model));

    // A Mac tells of the caret first.
    let mut model = world();
    for (at, text) in [(1, "@"), (2, "@m"), (3, "@ma"), (4, "@ma ")] {
        caret_at(&mut model, THREAD, Some(at));
        changed(&mut model, text);
        assert_eq!(is_open(&model), at < 4, "{text}");
    }
    caret_at(&mut model, THREAD, Some(3));
    assert!(!is_open(&model));
}

#[test]
fn what_is_there_goes_along_to_the_new_thread_that_is_picked() {
    let mut model = world();
    let file = SharedString::from("/tmp/a.log");
    let attached = ThreadMessage::Attached(THREAD, vec![file.clone()]);
    update_model(&mut model, 0, super::super::Message::Threads(attached));
    write(&mut model, "/ne| look at the tests");
    send(&mut model, Message::Taken(None));
    let new = super::super::select::current(&model, super::super::WindowId::MAIN).unwrap();
    assert_ne!(new, THREAD);
    let draft = &model.desk(new).unwrap().draft;
    assert_eq!(
        (draft.text.as_str(), &draft.files[..]),
        ("look at the tests", &[file][..])
    );
    assert!(!model.threads[&new].begun());
    assert!(model.desk(THREAD).unwrap().draft.is_empty());
}

#[test]
fn a_field_that_goes_away_takes_its_menu_along() {
    let mut model = world();
    write(&mut model, "/|");
    assert!(!keys(&model).is_empty());
    let gone = FieldMessage::Gone(THREAD);
    update_model(&mut model, 0, super::super::Message::Field(gone));
    assert!(model.hints.open.is_none() && model.field.caret().is_none());
}
