//! What one run leaves for the next: read as far as it can be, and with
//! nothing in it twice or gone.

use serde_json::{Value, json};

use super::*;
use crate::agent::{Effort, Permission, SteerId};
use crate::model::field::Message as FieldMessage;
use crate::model::side_questions;

const TEXT: &str = "Do the long thing";

fn kept(model: &Model) -> Value {
    serde_json::to_value(model.work(0)).unwrap()
}

/// The next run, on what this one kept.
fn next(work: Value) -> Model {
    let work: Work = serde_json::from_value(work).unwrap();
    Model::new(model().settings, &work, 0, None)
}

/// A paste of many lines, folded in the message box of the thread.
fn paste(model: &mut Model, thread: ThreadId, before: &str) -> String {
    let long: String = (0..40).map(|line| format!("line {line}\n")).collect();
    let pasted = FieldMessage::Pasted(thread, long.clone());
    let effects = update(model, 1_000, Message::Field(pasted)).effects;
    let mark = effects.into_iter().find_map(|effect| match effect {
        Effect::Write(_, written) => Some(written.text),
        _ => None,
    });
    let text = format!("{before}{}", mark.unwrap());
    threads(model, ThreadMessage::DraftChanged(thread, text));
    format!("{before}{long}")
}

fn reads(model: &mut Model, thread: ThreadId, past: Vec<Past>) {
    threads(model, ThreadMessage::Shown(thread));
    report(model, thread, [Event::Remembered(Ok(past))]);
}

fn said(at: Millis, text: &str) -> Past {
    Past::Prompt {
        at,
        text: text.to_owned().into(),
    }
}

fn saves(outcome: &Outcome) -> bool {
    outcome.effects.contains(&Effect::SaveWork)
}

/// What a later version may have in the place of anything.
fn later() -> Value {
    json!({"later": [1]})
}

#[test]
fn what_a_later_version_wrote_takes_nothing_else_with_it() {
    // Without these it is another thread, and passed over.
    let needed = [
        "id",
        "title",
        "project",
        "profile",
        "model",
        "session",
        "changed_at",
        "agent",
        "limits",
    ];
    let saved = kept(&model());
    let thread = saved["threads"][0].as_object().unwrap();
    let fields = thread.keys().filter(|of| !needed.contains(&of.as_str()));
    let of_threads = fields.map(|field| ("threads", field.as_str()));
    for (list, field) in of_threads.chain([("projects", "command")]) {
        let mut work = saved.clone();
        work[list][0][field] = later();
        // And one more that is not known.
        work[list][0]["effort"] = json!("ultra");
        let next = next(work);
        assert_eq!(next.threads.len(), 12, "{list}.{field}");
        assert_eq!(next.projects.len(), 4, "{list}.{field}");
        let setup = &next.threads[&LOGIN].desk.setup;
        // The least there is, and none that was not chosen.
        assert_eq!(
            (setup.effort, setup.permission),
            (Effort::Medium, Permission::Ask)
        );
    }
}

#[test]
fn a_thread_of_an_agent_that_is_not_known_is_passed_over_and_not_lost() {
    for (field, value) in [
        ("agent", json!("claude")),
        // It would begin anew, or cost what it may not.
        ("session", json!({"cloud": "a"})),
        ("limits", json!({"stop": {"tokens": 5}})),
        ("title", later()),
    ] {
        let mut work = kept(&model());
        let threads = work["threads"].as_array_mut().unwrap();
        let mut other = threads.pop().unwrap();
        other["id"] = json!(70);
        other[field] = value;
        threads.push(other.clone());
        work["next_thread"] = json!(13);

        let mut next = next(work);
        assert_eq!(next.threads.len(), 11, "{field}");
        assert!(!next.threads.contains_key(&ThreadId(70)));
        next.start(0, MAIN, None, None);
        let begun = select::current(&next, MAIN).unwrap();
        assert!(begun.0 > 70, "its number is taken");
        let again = kept(&next);
        let mut threads = again["threads"].as_array().unwrap().iter();
        assert!(threads.any(|of| *of == other), "{field}");
    }
}

#[test]
fn a_folder_stays_while_a_thread_in_it_is_passed_over() {
    let mut work = kept(&model());
    let all = work["threads"].as_array_mut().unwrap();
    all.retain(|of| of["id"] == 1);
    all[0]["agent"] = json!("claude");
    let mut next = next(work);
    let folder = ProjectId(0);
    let removed = Message::Projects(ProjectMessage::Removed(folder));
    update(&mut next, 0, removed);
    assert!(next.project(folder).is_some());
}

#[test]
fn a_window_that_a_later_version_wrote_keeps_its_tabs() {
    let sidebar = json!({"shown": true, "share": 0.2});
    let layout = json!({"windows": [
        {"id": 0, "layout": "h(t(thread-1*,library),t(phone*))", "focus": "phone",
            "sidebar": sidebar, "page": "log"},
        {"id": 1, "layout": "h(t(settings*))", "focus": null, "sidebar": {"wide": 3}},
        {"id": 2, "layout": 4, "focus": null, "sidebar": sidebar},
    ]});
    let layout = serde_json::from_value(layout).unwrap();
    let model = crate::testing::restored(Some(&layout));
    assert_eq!(super::layout(&model, MAIN), "h(t(thread-1*))");
    assert_eq!(super::layout(&model, WindowId(1)), "h(t(settings*))");
    assert_eq!(model.windows.iter().count(), 2);
    assert_eq!(model.windows.get(MAIN).unwrap().page, Page::Files);
}

#[test]
fn a_steered_paste_that_the_agent_has_is_not_typed_again() {
    let mut model = model();
    model.threads.get_mut(&LOGIN).unwrap().session = Some("kept".into());
    // Two of them, whose marks are the same until they are typed again.
    let first = paste(&mut model, LOGIN, "First: ");
    threads(&mut model, ThreadMessage::Sent(LOGIN));
    let second = paste(&mut model, LOGIN, "Look at this: ");
    let sent = threads(&mut model, ThreadMessage::Sent(LOGIN));
    assert!(matches!(&orders(&sent)[..], [Command::Steer { text, .. }] if **text == *second));
    threads(&mut model, ThreadMessage::DraftChanged(LOGIN, "And".into()));

    let mut next = next(kept(&model));
    reads(&mut next, LOGIN, vec![said(1_010, &second)]);
    let draft = &next.desk(LOGIN).unwrap().draft;
    assert_eq!(draft.whole(), format!("{first}\n\nAnd"));
}

#[test]
fn a_question_on_the_side_is_kept_as_gone_once_it_went_out() {
    let mut model = model();
    threads(&mut model, ThreadMessage::AskOnSide(LOGIN));
    let id = side_questions::of(&model, LOGIN).unwrap();
    say(&mut model, id, "One");
    let typed = |model: &Model| kept(model)["threads"][0]["side_questions"][1].clone();
    assert_eq!(typed(&model), "One");
    let side = |event| [Event::Side(Box::new(event))];
    let went = report(&mut model, LOGIN, side(Event::Remembered(Ok(Vec::new()))));
    assert!(matches!(orders(&went)[..], [Command::Side(_)]));
    assert_eq!(typed(&model), "");
    assert!(saves(&went));
    let more = report(&mut model, LOGIN, side(Event::TextChunk("A".into())));
    assert!(!saves(&more));
    let ended = side(Event::TurnEnded(TurnOutcome::Finished));
    assert!(saves(&report(&mut model, LOGIN, ended)));
}

#[test]
fn what_goes_out_after_a_wait_or_is_taken_back_is_not_kept_as_waiting() {
    let mut model = model();
    model.settings.sending = Sending::Queue;
    say(&mut model, LOGIN, "One");
    let number = model.threads[&LOGIN].queue[0].id;
    let steered = threads(&mut model, ThreadMessage::QueuedSteered(LOGIN, number));
    assert!(saves(&steered));
    assert!(saves(&threads(
        &mut model,
        ThreadMessage::TakenBack(LOGIN, number)
    )));

    model.threads.get_mut(&RESTING).unwrap().enqueue(Draft {
        text: "Two".into(),
        ..Draft::default()
    });
    let went = threads(&mut model, ThreadMessage::GoOn(RESTING));
    assert!(matches!(orders(&went)[..], [Command::Prompt { .. }]) && saves(&went));
}

/// A thread in its first turn.
fn begun() -> (Model, ThreadId) {
    let mut model = model();
    model.start(0, MAIN, None, None);
    let id = select::current(&model, MAIN).unwrap();
    say(&mut model, id, TEXT);
    (model, id)
}

#[test]
fn the_message_that_began_a_turn_is_there_again_if_the_agent_has_nothing_of_it() {
    // It had no session yet.
    let (model, id) = begun();
    let mut again = next(kept(&model));
    assert_eq!(select::draft(&again, id), TEXT);
    // It is the user's draft now, whatever was said before it.
    say(&mut again, id, TEXT);
    threads(&mut again, ThreadMessage::DraftChanged(id, TEXT.into()));
    report(&mut again, id, [Event::SessionNamed("new".into())]);
    report(&mut again, id, [Event::TurnEnded(TurnOutcome::Finished)]);
    let mut third = next(kept(&again));
    reads(&mut third, id, vec![said(1_000, TEXT)]);
    assert_eq!(select::draft(&third, id), TEXT);

    // It has one, but not that message.
    let (mut model, id) = begun();
    report(&mut model, id, [Event::SessionNamed("new".into())]);
    let mut again = next(kept(&model));
    reads(&mut again, id, Vec::new());
    assert_eq!(select::draft(&again, id), TEXT);
}

#[test]
fn the_message_that_began_a_turn_is_not_typed_again_where_the_agent_has_it() {
    let (mut model, id) = begun();
    report(&mut model, id, [Event::SessionNamed("new".into())]);
    threads(&mut model, ThreadMessage::DraftChanged(id, "Next".into()));
    let mut again = next(kept(&model));
    assert_eq!(select::draft(&again, id), format!("{TEXT}\n\nNext"));
    reads(&mut again, id, vec![said(1_005, TEXT)]);
    assert_eq!(select::draft(&again, id), "Next");

    // One that went to the model in other words.
    let (mut model, id) = begun();
    report(&mut model, id, [Event::SessionNamed("new".into())]);
    let reworded = report(&mut model, id, [Event::Reworded { at: 1_005 }]);
    assert!(saves(&reworded));
    let mut again = next(kept(&model));
    reads(&mut again, id, vec![said(1_005, "In other words")]);
    assert_eq!(select::draft(&again, id), "");
}

#[test]
fn the_message_that_began_a_turn_is_kept_until_that_is_over() {
    let typed = |events: Vec<Event>| {
        let (mut model, id) = begun();
        report(&mut model, id, events);
        select::draft(&next(kept(&model)), id)
    };
    for over in [TurnOutcome::Finished, TurnOutcome::Stopped] {
        assert_eq!(typed(vec![Event::TurnEnded(over)]), "");
    }
    // The agent may have been ended before the app, with nothing written.
    let failed = || Event::TurnEnded(TurnOutcome::Failed("It ended".into()));
    assert_eq!(typed(vec![failed()]), TEXT);
    // It says that it has nothing of it: once is enough.
    assert_eq!(typed(vec![Event::NotTaken, failed()]), TEXT);
}

/// The next run of one whose session is known, its tab in front.
fn again(model: &Model, id: ThreadId, epoch: Millis) -> Model {
    let mut work = serde_json::to_value(model.work(epoch)).unwrap();
    let mut threads = work["threads"].as_array_mut().unwrap().iter_mut();
    threads.find(|of| of["id"] == id.0).unwrap()["session"] = json!("kept");
    let mut next = next(work);
    threads_shown(&mut next, id);
    next
}

fn threads_shown(model: &mut Model, id: ThreadId) {
    threads(model, ThreadMessage::Shown(id));
}

fn remembers(model: &mut Model, id: ThreadId, past: Vec<Past>) -> Outcome {
    report(model, id, [Event::Remembered(Ok(past))])
}

#[test]
fn a_message_that_is_sent_while_the_past_is_read_does_not_go_out_twice() {
    let cut = || {
        let stopped = Event::TurnEnded(TurnOutcome::Stopped);
        vec![
            said(1_000, TEXT),
            Past::Event {
                at: 1_500,
                event: stopped,
            },
        ]
    };
    let (model, id) = begun();
    let mut next = again(&model, id, 0);
    threads(&mut next, ThreadMessage::Sent(id));
    let read = remembers(&mut next, id, cut());
    assert!(orders(&read).is_empty(), "{:?}", orders(&read));
    assert!(next.threads[&id].queue.is_empty());

    // What was typed since goes out.
    let mut next = again(&model, id, 0);
    threads(
        &mut next,
        ThreadMessage::DraftChanged(id, format!("{TEXT}\n\nAnd this")),
    );
    threads(&mut next, ThreadMessage::Sent(id));
    let read = remembers(&mut next, id, cut());
    assert!(matches!(&orders(&read)[..], [Command::Prompt { text, .. }] if **text == *"And this"));
}

#[test]
fn a_clock_that_is_set_in_a_turn_has_nothing_typed_again() {
    let hour = 3_600_000;
    for by in [hour, -hour] {
        let (mut model, id) = begun();
        threads(&mut model, ThreadMessage::DraftChanged(id, "More".into()));
        let sent = threads(&mut model, ThreadMessage::Sent(id));
        assert!(matches!(orders(&sent)[..], [Command::Steer { .. }]));
        update(&mut model, 5_000, Message::ClockSet(by));
        let mut next = again(&model, id, by);
        // The agent wrote them by the clock as it was.
        remembers(&mut next, id, vec![said(1_000, TEXT), said(1_010, "More")]);
        assert_eq!(select::draft(&next, id), "", "{by}");

        // It is still said when it was, among what is said here.
        let steered = Event::Steered(SteerId(model.threads[&id].steered[0].message.id));
        report(&mut model, id, [steered]);
        let last = model.threads[&id].conversation.last().unwrap().1.at;
        assert_eq!(last, 1_000);
    }
}

#[test]
fn one_file_goes_with_a_message_the_agent_has_and_not_all_of_the_same_name() {
    // One of files alone too.
    for (text, came) in [
        (TEXT, "Do the long thing\n\nAttached files:\n- /a.txt"),
        ("", "Attached files:\n- /a.txt"),
    ] {
        let (mut model, id) = (model(), RESTING);
        let draft = Draft {
            text: text.into(),
            files: vec!["/a.txt".into()],
            ..Draft::default()
        };
        threads(&mut model, ThreadMessage::Prompted(id, draft));
        threads(
            &mut model,
            ThreadMessage::DraftChanged(id, "And this".into()),
        );
        let file = vec!["/a.txt".into()];
        threads(&mut model, ThreadMessage::Attached(id, file));
        let mut next = again(&model, id, 0);
        assert_eq!(next.desk(id).unwrap().draft.files.len(), 2);
        remembers(&mut next, id, vec![said(1_000, came)]);
        let draft = &next.desk(id).unwrap().draft;
        assert_eq!((&*draft.text, draft.files.len()), ("And this", 1));
    }
}

#[test]
fn a_command_that_failed_is_not_typed_again() {
    let (mut model, id) = (model(), RESTING);
    say(&mut model, id, "/compact");
    let failed = Event::TurnEnded(TurnOutcome::Failed("Nothing to compact".into()));
    report(&mut model, id, [failed]);
    let next = again(&model, id, 0);
    assert_eq!(select::draft(&next, id), "");
}

#[test]
fn what_is_passed_over_keeps_its_place_and_its_tabs() {
    let mut work = kept(&model());
    for thread in work["threads"].as_array_mut().unwrap() {
        thread["session"] = json!("kept");
    }
    work["projects"][1]["folder"] = json!({"host": "far", "path": "/x"});
    let thread = &mut work["threads"][2];
    thread["agent"] = json!("claude");
    thread["title"] = json!("Later");
    thread["side_questions"] = json!([40, ""]);
    let sidebar = json!({"shown": true, "share": 0.2});
    let window = |id: u32, layout: &str, focus: &str| {
        json!({"id": id, "layout": layout, "focus": focus, "sidebar": sidebar,
            "folder": sidebar, "page": "files", "since": "commit"})
    };
    let layout = json!({"windows": [
        window(0, "h(t(thread-1,thread-3*):400,t(agents*):400)", "thread-3"),
        window(1, "h(t(thread-40*))", "thread-40"),
    ]});
    let saved: Work = serde_json::from_value(work.clone()).unwrap();
    let windows = serde_json::from_value(layout.clone()).unwrap();
    let mut next = Model::new(model().settings, &saved, 0, Some(&windows));
    // Whatever is done meanwhile.
    threads(&mut next, ThreadMessage::Muted(LOGIN, false));
    key(&mut next, MAIN, Action::NextWaiting);
    windows_focus(&mut next, 3);
    assert!(!next.recent.contains(&ThreadId(3)));
    assert_eq!(select::current(&next, MAIN), Some(LOGIN));
    assert_eq!(select::tab_title(&next, tab(ThreadId(3))).as_str(), "Later");

    let ids = |of: &Value, list: &str| {
        let all = of[list].as_array().unwrap().iter();
        all.map(|of| of["id"].clone()).collect::<Vec<_>>()
    };
    let out = kept(&next);
    for list in ["projects", "threads"] {
        assert_eq!(ids(&out, list), ids(&work, list), "{list}");
    }
    assert_eq!(out["threads"][2], work["threads"][2]);
    let text = serde_json::to_string(&next.layout()).unwrap();
    let out: Value = serde_json::from_str(&text).unwrap();
    for (now, was) in [0, 1].map(|at| (&out["windows"][at], &layout["windows"][at])) {
        assert_eq!(
            (&now["layout"], &now["focus"]),
            (&was["layout"], &was["focus"])
        );
    }
}

fn windows_focus(model: &mut Model, thread: u32) {
    let focus = TabMessage::Focus(tab(ThreadId(thread)));
    windows(model, WindowMessage::Tabs(MAIN, focus));
}

type Sent = (&'static str, &'static [&'static str]);

/// The messages `sent` into one turn, ten seconds apart, the first at one, and
/// the turn cut off.
fn cut(sent: &[Sent]) -> Model {
    let mut model = model();
    model.threads.get_mut(&RESTING).unwrap().session = Some("kept".into());
    for (&(text, files), at) in sent.iter().zip((1_000..).step_by(10_000)) {
        let draft = Draft {
            text: text.into(),
            files: files.iter().map(|&file| file.into()).collect(),
            ..Draft::default()
        };
        let message = ThreadMessage::Prompted(RESTING, draft);
        update(&mut model, at, Message::Threads(message));
    }
    model
}

/// What is in the box once the next run read that the agent took `past`.
fn left(model: &Model, past: &[(Millis, &str)]) -> (String, usize) {
    let mut next = again(model, RESTING, 0);
    let past = past.iter().map(|(at, text)| said(*at, text));
    remembers(&mut next, RESTING, past.collect());
    let draft = &next.desk(RESTING).unwrap().draft;
    (draft.text.clone(), draft.files.len())
}

const FIRST: Sent = ("Fix it", &[]);
/// The first as the agent has it.
const FIX: (Millis, &str) = (1_000, "Fix it");

#[test]
fn a_message_of_the_past_answers_for_one_that_was_kept() {
    let twins = cut(&[FIRST, ("go on", &[]), ("go on", &[])]);
    let one = [FIX, (25_000, "go on")];
    assert_eq!(left(&twins, &one), ("go on".into(), 0));
    let both = [FIX, (25_000, "go on"), (25_000, "go on")];
    assert_eq!(left(&twins, &both), (String::new(), 0));
    let again = cut(&[("go on", &[]), ("go on", &[])]);
    assert_eq!(left(&again, &[(1_000, "go on")]), ("go on".into(), 0));
}

#[test]
fn files_alone_are_no_other_message() {
    let docs = (25_000, "And the docs");
    let steered = ("And the docs", &[][..]);
    let model = cut(&[FIRST, steered, ("", &["/a.png"])]);
    assert_eq!(left(&model, &[FIX, docs]), (String::new(), 1));
    let image = (26_000, "(an image)");
    assert_eq!(left(&model, &[FIX, docs, image]), (String::new(), 0));
}

#[test]
fn a_message_with_a_file_is_no_other_that_begins_like_it() {
    let model = cut(&[FIRST, ("Look at the tests", &[]), ("Look", &["/a.png"])]);
    let tests = (25_000, "Look at the tests");
    assert_eq!(left(&model, &[FIX, tests]), ("Look".into(), 1));
    let look = (26_000, "Look");
    assert_eq!(left(&model, &[FIX, tests, look]), (String::new(), 0));
}

#[test]
fn one_message_goes_from_what_was_sent_since_and_its_twin_stays() {
    let mut next = again(&cut(&[("go on", &[]), ("go on", &[])]), RESTING, 0);
    threads(&mut next, ThreadMessage::Sent(RESTING));
    let ended = Past::Event {
        at: 15_500,
        event: Event::TurnEnded(TurnOutcome::Stopped),
    };
    let read = remembers(&mut next, RESTING, vec![said(15_000, "go on"), ended]);
    assert!(matches!(&orders(&read)[..], [Command::Prompt { text, .. }] if **text == *"go on"));
}

#[test]
fn a_message_the_app_saw_taken_does_not_answer_for_its_twin() {
    // The agent took the first of them after the second was sent.
    let mut model = cut(&[("Fix it", &[]), ("go on", &[]), ("go on", &[])]);
    let number = model.threads[&RESTING].steered[0].message.id;
    let taken = Report {
        thread: RESTING,
        at: 25_050,
        event: Event::Steered(SteerId(number)),
    };
    update(&mut model, 25_050, Message::Agents(vec![taken]));
    let first = [(1_000, "Fix it"), (25_000, "go on")];
    assert_eq!(left(&model, &first), ("go on".into(), 0));
    let both = [first[0], first[1], (25_100, "go on")];
    assert_eq!(left(&model, &both), (String::new(), 0));
}
