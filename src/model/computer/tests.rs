//! A phone's model, told by a computer that the tests are.

use serde_json::{Value, json};

use super::*;
use crate::agent::{Agent, Decision, Event, Permission, Report, RequestId, TurnOutcome};
use crate::model::phones::{self, tells::Telling};
use crate::model::projects::ProjectId;
use crate::model::saved::Work;
use crate::model::settings::Settings;
use crate::model::tabs::Kind;
use crate::model::thread::Status;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{chat, update};
use crate::remote::pairing::Phone;
use crate::remote::wire::{Act, Grew, Said};
use crate::testing::document as is;

const MAIN: WindowId = WindowId::MAIN;
/// When the phone's app started. All that the computer tells is of before.
const EPOCH: Millis = 1_800_000_000_000;
const NOW: Millis = 5_000;
const LOGIN: ThreadId = ThreadId(1);
const OPUS: ThreadId = ThreadId(2);
const LIMITS: ThreadId = ThreadId(4);

fn setup() -> Value {
    json!({"profile": 3, "agent": "omp", "model": "a/opus", "effort": "medium",
        "permission": "ask"})
}

fn thread(title: &str, status: &str, more: Value) -> Value {
    let mut told = json!({"project": 0, "title": title, "setup": setup(), "status": status,
        "begun": true, "changed_at": EPOCH - 60_000, "says": "As it was."});
    let of = told.as_object_mut().unwrap();
    of.extend(more.as_object().unwrap().clone());
    told
}

/// All that a computer with two threads tells as the line is there.
fn all() -> Vec<ToPhone> {
    vec![
        ToPhone::Hello {
            app: "0.1.0".into(),
            name: "Desk".into(),
            speaks: 1,
            run: 7,
            clock: Some(EPOCH + NOW),
        },
        is(
            "app",
            json!({"default_profile": 3, "profiles": [{"name": "Claude", "setup": setup()}]}),
        ),
        is("project/0", json!({"folder": "/home/a/harbor"})),
        is("thread/1", thread("Fix login", "idle", json!({}))),
        is(
            "thread/2",
            thread(
                "Gapless playback",
                "awaits_approval",
                json!({"doing": "Wants to run cargo test", "changed_at": EPOCH - 1_000,
                    "end": {"from": 80, "entries": [asks()]}}),
            ),
        ),
        ToPhone::Whole,
    ]
}

fn asks() -> Value {
    json!({"at": EPOCH - 1_000, "kind": {"approval": {
        "asked": {"request": 9, "tool": {"command": "cargo test"}, "reason": "", "always": true},
        "answer": "awaited"}}})
}

fn entry(kind: Value) -> Entry {
    serde_json::from_value(json!({"at": EPOCH - 50_000, "kind": kind})).unwrap()
}

fn user(text: &str) -> Entry {
    entry(json!({"user": {"text": text}}))
}

fn agent(text: &str, streaming: bool) -> Entry {
    entry(json!({"assistant": {"text": text, "streaming": streaming}}))
}

fn end() -> Entry {
    entry(json!({"turn_end": {"outcome": "finished", "took": 5, "spent": {}}}))
}

/// What there is of the first thread.
fn login() -> Said {
    Said {
        thread: 1,
        from: 0,
        length: 3,
        changes: 3,
        anew: true,
        entries: (0..)
            .zip([user("Fix it."), agent("Done.", false), end()])
            .collect(),
        grew: Vec::new(),
    }
}

fn new() -> Model {
    Model::new(Settings::default(), &Work::default(), EPOCH, None)
}

fn paired() -> Model {
    let mut model = new();
    model.restore_computer(Kept::default(), Docs::default(), EPOCH);
    model
}

/// The app after it was ended, on what it kept.
fn again(model: &Model) -> Model {
    let kept = serde_json::to_string(&model.kept_of_computer()).unwrap();
    let docs = serde_json::to_string(&model.copy_of_computer()).unwrap();
    let work = serde_json::to_string(&model.work(EPOCH)).unwrap();
    let work: Work = serde_json::from_str(&work).unwrap();
    let mut model = Model::new(Settings::default(), &work, EPOCH, None);
    let kept = serde_json::from_str(&kept).unwrap();
    model.restore_computer(kept, serde_json::from_str(&docs).unwrap(), EPOCH);
    model
}

fn orders(outcome: Outcome) -> Vec<Order> {
    let orders = outcome.effects.into_iter().filter_map(|of| match of {
        Effect::Computer(Order::Keep | Order::KeepCopy | Order::TakeBack(_)) => None,
        Effect::Computer(order) => Some(order),
        _ => None,
    });
    orders.collect()
}

fn hear(model: &mut Model, heard: impl IntoIterator<Item = Heard>) -> Vec<Order> {
    let heard = Message::Heard(heard.into_iter().collect());
    orders(update(model, NOW, crate::model::Message::Computer(heard)))
}

fn told(model: &mut Model, told: impl IntoIterator<Item = ToPhone>) -> Vec<Order> {
    hear(model, told.into_iter().map(Heard::Told))
}

fn does(model: &mut Model, message: ThreadMessage) -> Vec<Order> {
    orders(update(model, NOW, crate::model::Message::Threads(message)))
}

/// Paired, and the line is there with all told.
fn there() -> Model {
    let mut model = paired();
    hear(&mut model, [Heard::Came]);
    told(&mut model, all());
    model
}

fn show(model: &mut Model, id: ThreadId) -> Vec<Order> {
    let show = WindowMessage::Show(MAIN, Kind::Thread(id));
    let mut told = orders(update(model, NOW, crate::model::Message::Windows(show)));
    told.extend(does(model, ThreadMessage::Shown(id)));
    told
}

fn send(model: &mut Model, id: ThreadId, text: &str) -> Vec<Order> {
    let draft = ThreadMessage::DraftChanged(id, text.to_owned());
    does(model, draft);
    does(model, ThreadMessage::Sent(id))
}

/// The acts among what was told, by their numbers.
fn acts(orders: Vec<Order>) -> Vec<(u64, Act)> {
    let acts = orders.into_iter().filter_map(|order| match order {
        Order::Tell(ToComputer::Do { number, what, .. }) => Some((number, what)),
        _ => None,
    });
    acts.collect()
}

fn one_act(orders: Vec<Order>) -> (u64, Act) {
    let mut acts = acts(orders);
    assert_eq!(acts.len(), 1, "{acts:?}");
    acts.remove(0)
}

fn says(model: &Model, id: ThreadId) -> Vec<String> {
    let entries = model.threads[&id].conversation.iter();
    let texts = entries.filter_map(|(_, entry)| match &entry.kind {
        EntryKind::User { text, .. } => Some(text.to_string()),
        EntryKind::Assistant { text, .. } => Some(text.clone()),
        _ => None,
    });
    texts.collect()
}

fn typed(model: &Model, id: ThreadId) -> &str {
    &model.threads[&id].desk.draft.text
}

/// Whether what shows is of before the line that is there.
fn is_old(model: &Model) -> bool {
    model.computer.as_ref().is_some_and(|of| !of.is_told)
}

#[test]
fn the_list_is_the_computers_and_is_there_at_the_next_start_before_that_is() {
    let mut model = paired();
    let greeting = hear(&mut model, [Heard::Came]);
    assert_eq!(greeting[0], Order::Greet);
    assert!(is_old(&model));
    // Nothing shows before all of it is there.
    let mut parts = all();
    let whole = parts.pop().unwrap();
    told(&mut model, parts);
    assert!(model.threads.is_empty());
    told(&mut model, [whole]);
    assert!(!is_old(&model));
    let line = select::line(&model, OPUS);
    assert_eq!(
        (&*line.title, &*line.project),
        ("Gapless playback", "harbor")
    );
    assert_eq!(line.status, Status::AwaitsApproval);
    assert_eq!(model.recent, [OPUS, LOGIN]);
    assert_eq!(select::last_line(&model, LOGIN), "As it was.");
    assert_eq!(model.threads[&LOGIN].changed_at, -60_000);
    assert_eq!(model.settings.default_profile().name, "Claude");

    let mut model = again(&model);
    assert!(is_old(&model));
    assert_eq!(select::line(&model, OPUS).status, Status::AwaitsApproval);
    assert_eq!(model.recent, [OPUS, LOGIN]);
    // One went meanwhile, and only what changed is told from then on.
    hear(&mut model, [Heard::Came]);
    let mut parts = all();
    parts.remove(3);
    told(&mut model, parts);
    assert_eq!(model.threads.keys().collect::<Vec<_>>(), [&OPUS]);
    let set = is("thread/2", json!({"title": "Gapless"}));
    told(&mut model, [set]);
    let line = select::line(&model, OPUS);
    assert_eq!(
        (&*line.title, line.status),
        ("Gapless", Status::AwaitsApproval)
    );
}

#[test]
fn a_thread_is_opened_and_what_streams_into_it_touches_its_own_entry_alone() {
    let mut model = there();
    let opens = show(&mut model, LOGIN);
    let open = |has| Order::Tell(ToComputer::Open { thread: 1, has });
    assert!(opens.contains(&open(None)), "{opens:?}");
    assert_eq!(model.threads[&LOGIN].known, Known::Reading);
    told(&mut model, [ToPhone::Said(login())]);
    assert_eq!(model.threads[&LOGIN].known, Known::Whole);
    assert_eq!(says(&model, LOGIN), ["Fix it.", "Done."]);
    assert_eq!(model.threads[&LOGIN].conversation.turns().len(), 1);

    let more = |changes, entries, grew| {
        ToPhone::Said(Said {
            thread: 1,
            length: 5,
            changes,
            entries,
            grew,
            ..Said::default()
        })
    };
    let two = vec![(3, user("More.")), (4, agent("Y", true))];
    told(&mut model, [more(5, two, Vec::new())]);
    model.take_touched();
    let grew = |at, more: &str| {
        vec![Grew {
            entry: 4,
            at,
            more: more.into(),
        }]
    };
    let grows = Message::Heard(vec![Heard::Told(more(6, Vec::new(), grew(1, "es.")))]);
    let outcome = update(&mut model, NOW, crate::model::Message::Computer(grows));
    assert_eq!(outcome.reach, Reach::Entries);
    assert_eq!(model.take_touched(), [(LOGIN, EntryId(4))]);
    assert_eq!(says(&model, LOGIN).last().unwrap(), "Yes.");

    // It comes back to the page, and is told what it lacks.
    let blurred = crate::model::Message::Windows(WindowMessage::Blurred(MAIN));
    let left = orders(update(&mut model, NOW, blurred));
    let looks = |at, in_front| Order::Tell(ToComputer::Looks { at, in_front });
    assert_eq!(left, [looks(Some(1), false)]);
    let focused = crate::model::Message::Windows(WindowMessage::Focused(MAIN));
    let back = orders(update(&mut model, NOW, focused));
    let has = Has {
        run: 7,
        from: 0,
        changes: 6,
    };
    assert_eq!(back, [looks(Some(1), true), open(Some(has))]);
    // Something is missing: all is told anew.
    let missed = told(&mut model, [more(8, Vec::new(), grew(9, "?"))]);
    assert_eq!(missed, [open(None)]);
}

#[test]
fn an_approval_is_given_from_the_list_and_asked_again_where_that_was_refused() {
    let mut model = there();
    let decide = ThreadMessage::Decided {
        thread: OPUS,
        request: RequestId(9),
        decision: Decision::AllowOnce,
    };
    let (number, act) = one_act(does(&mut model, decide.clone()));
    let decided = Act::Decide {
        thread: 2,
        request: 9,
        decision: Decision::AllowOnce,
    };
    assert_eq!(act, decided);
    assert_eq!(model.threads[&OPUS].status, Status::Running);
    // Once is enough.
    assert_eq!(does(&mut model, decide), []);
    // What is told meanwhile does not undo it.
    told(&mut model, [is("thread/2", json!({"context_used": 5}))]);
    assert_eq!(model.threads[&OPUS].status, Status::Running);
    let came = Err("Look again.".to_owned());
    told(&mut model, [ToPhone::Done { number, came }]);
    assert_eq!(refused(&model, OPUS).unwrap(), "Look again.");
    assert_eq!(model.threads[&OPUS].status, Status::AwaitsApproval);
    assert!(model.threads[&OPUS].awaited().is_some());
    assert_eq!(on_its_way(&model), 0);
}

#[test]
fn a_message_written_without_a_line_outlives_the_app_and_is_there_once() {
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    hear(&mut model, [Heard::Left("No network.".into())]);
    assert_eq!(send(&mut model, LOGIN, "And now?"), []);
    assert_eq!(says(&model, LOGIN).last().unwrap(), "And now?");
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    assert_eq!(typed(&model, LOGIN), "");
    let way = waiting(&model, LOGIN);
    assert_eq!((way.len(), way[0].entry), (1, Some(EntryId(3))));

    let mut model = again(&model);
    assert_eq!(typed(&model, LOGIN), "");
    assert_eq!(waiting(&model, LOGIN)[0].says, "And now?");
    show(&mut model, LOGIN);
    let (number, act) = one_act(hear(&mut model, [Heard::Came]));
    let text = "And now?".to_owned();
    let sent = Act::Send {
        thread: 1,
        text,
        files: Vec::new(),
        other_way: false,
    };
    assert_eq!((number, act), (way[0].number, sent));
    // The line went before the answer, though it was done: it is told once more.
    hear(&mut model, [Heard::Left("Gone.".into())]);
    assert_eq!(one_act(hear(&mut model, [Heard::Came])).0, number);
    told(&mut model, all());
    let mut said = login();
    said.entries.push((3, user("And now?")));
    said.length = 4;
    let runs = is("thread/1", json!({"status": "running"}));
    let came = Ok(None);
    told(
        &mut model,
        [runs, ToPhone::Said(said), ToPhone::Done { number, came }],
    );
    assert_eq!(says(&model, LOGIN), ["Fix it.", "Done.", "And now?"]);
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    assert_eq!((on_its_way(&model), waiting(&model, LOGIN).len()), (0, 0));
}

#[test]
fn a_refused_message_is_in_the_box_again_before_what_was_typed_since() {
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    let (number, _) = one_act(send(&mut model, LOGIN, "One"));
    does(&mut model, ThreadMessage::DraftChanged(LOGIN, "Two".into()));
    let came = Err("It is archived.".to_owned());
    let anew = told(&mut model, [ToPhone::Done { number, came }]);
    assert!(matches!(
        anew[..],
        [Order::Tell(ToComputer::Open { has: None, .. })]
    ));
    assert_eq!(typed(&model, LOGIN), "One\n\nTwo");
    assert_eq!(says(&model, LOGIN), ["Fix it.", "Done."]);
    assert_eq!(model.threads[&LOGIN].status, Status::Idle);
    let read = crate::model::Message::Computer(Message::RefusalRead(LOGIN));
    assert!(refused(&model, LOGIN).is_some());
    update(&mut model, NOW, read);
    assert!(refused(&model, LOGIN).is_none());
}

#[test]
fn a_thread_that_begins_here_gets_the_computers_number_with_all_said_in_it_since() {
    let mut model = there();
    let start = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: Some(ProjectId(0)),
    };
    does(&mut model, start);
    let own = select::current(&model, MAIN).unwrap();
    assert!(own.0 >= OWN_THREADS);
    let (number, act) = one_act(send(&mut model, own, "Begin."));
    assert!(matches!(act, Act::Start { project: 0, ref text, .. } if text == "Begin."));
    // Its thread has no number there yet.
    assert_eq!(send(&mut model, own, "Go on."), []);
    does(&mut model, ThreadMessage::DraftChanged(own, "And".into()));
    let mut model = again(&model);
    assert_eq!(typed(&model, own), "And");
    let show = WindowMessage::Show(MAIN, Kind::Thread(own));
    update(&mut model, NOW, crate::model::Message::Windows(show));
    assert_eq!(one_act(hear(&mut model, [Heard::Came])).0, number);

    told(&mut model, all());
    let begun = is("thread/40", thread("Begin.", "running", json!({})));
    let came = Ok(Some(40));
    let then = told(&mut model, [begun, ToPhone::Done { number, came }]);
    let id = ThreadId(40);
    assert!(!model.threads.contains_key(&own));
    assert_eq!(select::focused(&model, MAIN), Some(Kind::Thread(id)));
    assert_eq!(
        (says(&model, id), typed(&model, id)),
        (vec!["Begin.".into()], "And")
    );
    let opens = Order::Tell(ToComputer::Open {
        thread: 40,
        has: None,
    });
    assert!(then.contains(&opens), "{then:?}");
    let (_, act) = one_act(then);
    assert!(matches!(act, Act::Send { thread: 40, ref text, .. } if text == "Go on."));
}

#[test]
fn a_thread_begins_there_with_the_agent_whose_model_was_taken_here() {
    let mut model = there();
    let start = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: Some(ProjectId(0)),
    };
    does(&mut model, start);
    let own = select::current(&model, MAIN).unwrap();
    let taken = ThreadMessage::AgentChosen(own, Agent::Pi, "acme/one".into());
    // The computer has no such thread to set up.
    assert!(acts(does(&mut model, taken)).is_empty());
    let (_, act) = one_act(send(&mut model, own, "Begin."));
    let Act::Start { setup, .. } = act else {
        panic!("it does not begin: {act:?}");
    };
    assert_eq!((setup.agent, &*setup.model), (Agent::Pi, "acme/one"));
    assert_eq!(setup.permission, Permission::Full);
}

#[test]
fn the_files_of_a_message_go_first_and_it_can_be_taken_back_until_then() {
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    let files = vec!["/phone/a.png".into(), "/phone/b.png".into()];
    does(&mut model, ThreadMessage::Attached(LOGIN, files.clone()));
    let puts = send(&mut model, LOGIN, "Look.");
    let [Order::Put(first, file)] = &puts[..] else {
        panic!("{puts:?}");
    };
    assert_eq!(file, "/phone/a.png");
    // What is told meanwhile leaves it where it is, once.
    told(&mut model, [is("thread/1", json!({"context_used": 9}))]);
    assert_eq!(says(&model, LOGIN), ["Fix it.", "Done.", "Look."]);
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
    let put = |number: u64, path: &str| Heard::IsPut(number, Ok(path.to_owned()));
    let next = hear(&mut model, [put(*first, "/desk/a.png")]);
    let [Order::Put(second, _)] = next[..] else {
        panic!("{next:?}");
    };

    let mut stopped = again(&model);
    let taken_back = does(&mut stopped, ThreadMessage::Stopped(LOGIN));
    assert_eq!(taken_back, []);
    let draft = &stopped.threads[&LOGIN].desk.draft;
    assert_eq!((&*draft.text, &draft.files), ("Look.", &files));
    assert_eq!(on_its_way(&stopped), 0);
    assert_eq!(stopped.threads[&LOGIN].status, Status::Idle);

    let (_, act) = one_act(hear(&mut model, [put(second, "/desk/b.png")]));
    let Act::Send { files, .. } = act else {
        panic!("{act:?}");
    };
    assert_eq!(files, ["/desk/a.png", "/desk/b.png"]);
}

#[test]
fn a_file_goes_on_its_way_though_a_message_in_another_thread_is_taken_back() {
    let mut model = there();
    told(&mut model, [is("thread/2", json!({"status": "running"}))]);
    let mut sends = |id, file: &str| {
        let attached = ThreadMessage::Attached(id, vec![file.to_owned().into()]);
        does(&mut model, attached);
        send(&mut model, id, "Look.")
    };
    assert!(matches!(sends(LOGIN, "/phone/a.png")[..], [Order::Put(..)]));
    assert_eq!(sends(OPUS, "/phone/b.png"), []);
    let message = waiting(&model, OPUS)[0].queued.unwrap();
    let back = ThreadMessage::TakenBack(OPUS, message);
    assert_eq!(does(&mut model, back), []);
    assert_eq!(on_its_way(&model), 1);
}

#[test]
fn a_message_on_its_way_stays_of_now_as_the_clock_is_set() {
    const LATER: Millis = 3 * 3_600_000;
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    hear(&mut model, [Heard::Left("No network.".into())]);
    let draft = ThreadMessage::DraftChanged(LOGIN, "And now?".into());
    for message in [draft, ThreadMessage::Sent(LOGIN)] {
        update(&mut model, LATER, crate::model::Message::Threads(message));
    }
    let set = crate::model::Message::ClockSet(60_000);
    update(&mut model, LATER, set);
    let thread = &model.threads[&LOGIN];
    let (_, said) = thread.conversation.last().unwrap();
    assert_eq!((thread.turn_began, said.at), (Some(LATER), LATER));
}

#[test]
fn a_message_with_files_of_the_computers_is_sent_once_more_as_it_is() {
    let mut model = there();
    show(&mut model, LOGIN);
    let mut said = login();
    said.entries[0].1 = entry(json!({"user": {"text": "Fix it.", "files": ["/desk/a.png"]}}));
    let failed = json!({"turn_end": {"outcome": {"failed": "Busy."}, "took": 5, "spent": {}}});
    said.entries[2].1 = entry(failed);
    let set = is("thread/1", json!({"status": {"failed": {"seen": true}}}));
    told(&mut model, [set, ToPhone::Said(said)]);
    let retry = chat::retry(&model, LOGIN, EntryId(2)).unwrap();
    let (_, act) = one_act(does(&mut model, ThreadMessage::Prompted(LOGIN, retry)));
    assert!(matches!(act, Act::Send { files, .. } if files == ["/desk/a.png"]));
}

#[test]
fn what_was_left_out_is_asked_for_as_it_is_unfolded_and_takes_its_place() {
    let mut model = there();
    show(&mut model, LOGIN);
    let ran = |output: &str| {
        entry(json!({"tool": {"tool": {"command": "ls"}, "output": output,
            "state": {"ended": {"succeeded": true, "took": 1}}}}))
    };
    let mut said = login();
    let mut light = ran("");
    light.left_out = 900;
    said.entries[1].1 = light;
    told(&mut model, [ToPhone::Said(said.clone())]);
    let one = EntryId(1);
    let left = |model: &Model| left_out(model, LOGIN, one).map(|of| (of.letters, of.asked));
    assert_eq!(left(&model), Some((900, false)));
    let flip = crate::model::Message::Chat(chat::Message::Flipped(LOGIN, one));
    let asked = orders(update(&mut model, NOW, flip));
    assert_eq!(asked, [Order::AskEntry(LOGIN, one)]);
    assert_eq!(left(&model), Some((900, true)));
    let output = |model: &Model| match &model.threads[&LOGIN].conversation.get(one).unwrap().kind {
        EntryKind::Tool(call) => call.output.clone(),
        kind => panic!("{kind:?}"),
    };
    hear(
        &mut model,
        [Heard::Whole(LOGIN, one, Ok(Box::new(ran("a\nb"))))],
    );
    assert_eq!((output(&model), left(&model)), ("a\nb".to_owned(), None));
    // Told light once more, it stays unfolded with all it had.
    let again = told(&mut model, [ToPhone::Said(said)]);
    assert_eq!(output(&model), "a\nb");
    assert_eq!(again, [Order::AskEntry(LOGIN, one)]);
}

#[test]
fn a_choice_goes_there_whole_and_a_phone_asks_no_agent_for_anything() {
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    hear(&mut model, [Heard::Left("No network.".into())]);
    for effort in [crate::agent::Effort::Low, crate::agent::Effort::High] {
        does(&mut model, ThreadMessage::EffortChosen(LOGIN, effort));
    }
    does(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "/btw why?".into()),
    );
    let why = crate::model::commands::refused(&model, LOGIN).unwrap();
    assert!(why.contains("at the computer"), "{why}");
    let (_, act) = one_act(hear(&mut model, [Heard::Came]));
    let Act::SetUp { setup, .. } = act else {
        panic!("{act:?}");
    };
    assert_eq!(setup.effort, crate::agent::Effort::High);
}

#[test]
fn a_link_pairs_only_as_the_user_says_so_and_leaves_the_computer_there_is_only_then() {
    let mut model = there();
    let desk = Computer {
        key: Key([1; 32]),
        ..crate::testing::desk()
    };
    hear(&mut model, [Heard::Paired(desk.clone()), Heard::Came]);
    told(&mut model, all());
    let code = Code {
        computer: Computer {
            name: "Else".into(),
            ..crate::testing::desk()
        },
        secret: crate::remote::pairing::Secret([1; 16]),
    };
    let does = |model: &mut Model, message| {
        orders(update(model, NOW, crate::model::Message::Computer(message)))
    };
    let link = || Message::LinkFollowed(code.to_string());
    let of = |model: &Model| {
        let of = model.computer.as_ref().unwrap();
        (
            of.paired.clone().unwrap(),
            of.is_there(),
            of.pairing.clone(),
        )
    };

    assert_eq!(does(&mut model, link()), []);
    let asked = Pairing::Asked(Box::new(code.clone()));
    assert_eq!(of(&model), (desk.clone(), true, asked));
    assert_eq!(does(&mut model, Message::LinkAnswered(false)), []);
    assert_eq!(of(&model), (desk.clone(), true, Pairing::None));
    // The question is answered once.
    assert_eq!(does(&mut model, Message::LinkAnswered(true)), []);

    does(&mut model, link());
    let pairs = [Order::Pair(Box::new(code.clone()))];
    assert_eq!(does(&mut model, Message::LinkAnswered(true)), pairs);
    // The line is with the other one meanwhile, and another link waits.
    assert_eq!(of(&model), (desk.clone(), false, Pairing::Trying));
    assert_eq!(does(&mut model, link()), []);
    assert!(is_pairing(&model));
    hear(&mut model, [Heard::NotPaired("Too old.".into())]);
    let failed = Pairing::Failed("Too old.".into());
    assert_eq!(of(&model), (desk, false, failed));
    assert_eq!(model.threads.len(), 2);

    does(&mut model, link());
    does(&mut model, Message::LinkAnswered(true));
    let left = hear(&mut model, [Heard::Paired(code.computer.clone())]);
    assert_eq!(left, [Order::Forget]);
    assert_eq!(of(&model), (code.computer, false, Pairing::None));
    assert!(model.threads.is_empty());
}

#[test]
fn a_phone_that_forgets_its_computer_has_nothing_of_it() {
    let mut model = there();
    show(&mut model, LOGIN);
    does(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "Mine".into()),
    );
    let forgets = crate::model::Message::Computer(Message::Forgotten);
    let forgotten = orders(update(&mut model, NOW, forgets));
    assert_eq!(forgotten, [Order::Forget]);
    assert!(model.threads.is_empty() && model.projects.is_empty());
    assert_eq!(select::focused(&model, MAIN), Some(Kind::Agents));
}

/// The computer's side, as its store runs it, with a phone on it.
struct Desk {
    model: Model,
    telling: Telling,
    phone: Model,
}

const KEY: Key = Key([7; 32]);
/// The computer's app started a minute before the phone's.
const THERE: Millis = EPOCH - 60_000;

impl Desk {
    fn new() -> Self {
        let mut desk = Self {
            model: crate::testing::world(),
            telling: Telling::new(7),
            phone: paired(),
        };
        let phone = Phone {
            key: KEY,
            name: "Pocket".into(),
            since: THERE,
            last_seen: THERE,
        };
        desk.does(phones::Message::Paired(phone));
        desk.comes();
        desk
    }

    fn does(&mut self, message: phones::Message) -> Vec<ToPhone> {
        let message = crate::model::Message::Phones(message);
        let done = update(&mut self.model, NOW + 60_000, message);
        let answers = done.effects.into_iter().filter_map(|effect| match effect {
            Effect::Phones(phones::Order::Answer { number, came, .. }) => {
                Some(ToPhone::Done { number, came })
            }
            _ => None,
        });
        answers.collect()
    }

    fn comes(&mut self) {
        let all = self
            .telling
            .came(KEY, "Desk".into(), &self.model, THERE, EPOCH + NOW);
        self.does(phones::Message::Came(KEY, THERE));
        let mut orders = hear(&mut self.phone, [Heard::Came]);
        // That was on its way before the computer heard the phone.
        orders.extend(told(&mut self.phone, all));
        self.hears(orders);
    }

    /// The computer hears what the phone has to say, and the phone what comes of
    /// it, until neither has anything more.
    fn hears(&mut self, orders: Vec<Order>) {
        let mut orders = orders;
        while !orders.is_empty() {
            let mut answers = Vec::new();
            for order in orders {
                let Order::Tell(told) = order else {
                    continue;
                };
                let told = serde_json::to_string(&told).unwrap();
                match serde_json::from_str(&told).unwrap() {
                    ToComputer::Looks { at, in_front } => {
                        let at = at.map(ThreadId);
                        answers.extend(self.does(phones::Message::Looks {
                            phone: KEY,
                            at,
                            in_front,
                        }));
                    }
                    ToComputer::Open { thread, has } => {
                        let id = ThreadId(thread);
                        self.telling.open(KEY, &self.model, id, has);
                    }
                    ToComputer::Earlier { thread } => {
                        let id = ThreadId(thread);
                        answers.extend(self.telling.earlier(KEY, &self.model, id, THERE));
                    }
                    ToComputer::Do { number, run, what } => {
                        answers.extend(self.does(phones::Message::Did {
                            phone: KEY,
                            number,
                            of_this_run: run == 7,
                            act: what,
                        }));
                    }
                    ToComputer::Hello { .. } => {}
                }
            }
            orders = self.tells(answers);
        }
    }

    /// The phone is told what is new, and then this.
    fn tells(&mut self, then: Vec<ToPhone>) -> Vec<Order> {
        let acted = then.iter().any(|of| matches!(of, ToPhone::Done { .. }));
        let mut all = self.telling.tell(KEY, &self.model, THERE, acted);
        all.extend(then);
        let line = serde_json::to_string(&all).unwrap();
        let all: Vec<ToPhone> = serde_json::from_str(&line).unwrap();
        told(&mut self.phone, all)
    }

    /// The agent of the thread says something.
    fn says(&mut self, thread: ThreadId, event: Event) {
        let report = Report {
            thread,
            at: NOW + 60_000,
            event,
        };
        let reports = crate::model::Message::Agents(vec![report]);
        update(&mut self.model, NOW + 60_000, reports);
        let orders = self.tells(Vec::new());
        self.hears(orders);
    }

    fn does_there(&mut self, message: ThreadMessage) {
        let orders = does(&mut self.phone, message);
        self.hears(orders);
    }

    /// The phone's list is the computer's, and so is what was said in `open`, as
    /// far as it has that.
    fn is_same(&self, open: Option<ThreadId>) {
        assert_eq!(on_its_way(&self.phone), 0);
        assert!(refused(&self.phone, open.unwrap_or(LOGIN)).is_none());
        let begun = self.model.threads.values().filter(|of| of.begun());
        let ids: Vec<_> = begun.map(|of| of.id).collect();
        assert_eq!(self.phone.threads.keys().copied().collect::<Vec<_>>(), ids);
        for id in ids {
            let [there, here] = [&self.model, &self.phone];
            assert_eq!(select::line(here, id), select::line(there, id));
            let asks = |model: &Model| {
                let awaited = model.threads[&id].awaited();
                awaited.filter(|_| model.threads[&id].status.awaits_user())
            };
            assert_eq!(asks(here), asks(there));
            let waits = |model: &Model| model.threads[&id].queue.len();
            assert_eq!(waits(here), waits(there));
        }
        if let Some(id) = open {
            let [there, here] = [&self.model, &self.phone].map(|of| &of.threads[&id]);
            assert_eq!(here.known, Known::Whole);
            assert_eq!(here.conversation.len(), there.conversation.len());
            for (at, entry) in here.conversation.iter() {
                let of_there = there.conversation.get(at).unwrap();
                assert_eq!(entry.at + EPOCH, of_there.at + THERE);
                assert_eq!(
                    std::mem::discriminant(&entry.kind),
                    std::mem::discriminant(&of_there.kind)
                );
            }
            assert_eq!(says(&self.phone, id).last(), says(&self.model, id).last());
        }
    }
}

#[test]
fn a_day_on_a_phone_leaves_both_with_the_same() {
    let mut desk = Desk::new();
    desk.is_same(None);
    // Allowed from the list, without a look at the thread.
    let request = |model: &Model, id: ThreadId| {
        let thread = &model.threads[&id];
        match &thread
            .conversation
            .get(thread.awaited().unwrap())
            .unwrap()
            .kind
        {
            EntryKind::Approval { asked, .. } => asked.request,
            EntryKind::Question { asked, .. } => asked.request,
            kind => panic!("{kind:?}"),
        }
    };
    let asked = request(&desk.phone, OPUS);
    desk.does_there(ThreadMessage::Decided {
        thread: OPUS,
        request: asked,
        decision: Decision::AllowAlways,
    });
    assert_eq!(desk.model.threads[&OPUS].status, Status::Running);
    desk.is_same(None);

    // A long one is opened, and read further up.
    let flaky = ThreadId(8);
    let opens = show(&mut desk.phone, flaky);
    desk.hears(opens);
    desk.is_same(Some(flaky));
    assert_eq!(earlier(&desk.phone, flaky), Earlier::There);
    let first = desk.phone.threads[&flaky].conversation.first();
    let wanted = crate::model::Message::Computer(Message::EarlierWanted(flaky));
    let wanted = orders(update(&mut desk.phone, NOW, wanted));
    desk.hears(wanted);
    assert!(desk.phone.threads[&flaky].conversation.first() < first);
    desk.is_same(Some(flaky));

    // A turn of a message, with one more that waits for its end.
    let sent = send(&mut desk.phone, flaky, "Once more.");
    desk.hears(sent);
    desk.is_same(Some(flaky));
    for chunk in ["It ", "works ", "now."] {
        desk.says(flaky, Event::TextChunk(chunk.into()));
        desk.is_same(Some(flaky));
    }
    let draft = ThreadMessage::DraftChanged(flaky, "And commit.".into());
    desk.does_there(draft);
    desk.does_there(ThreadMessage::SentOther(flaky));
    assert_eq!(desk.model.threads[&flaky].queue.len(), 1);
    desk.is_same(Some(flaky));
    // It breaks, and is there again.
    hear(&mut desk.phone, [Heard::Left("Gone.".into())]);
    desk.model.threads.get_mut(&flaky).unwrap().muted = true;
    let sent = send(&mut desk.phone, LIMITS, "Error at once");
    assert_eq!(sent, []);
    desk.comes();
    assert!(desk.phone.threads[&flaky].muted);
    assert_eq!(desk.model.threads[&LIMITS].status, Status::Running);
    desk.is_same(Some(flaky));
    desk.says(flaky, Event::TurnEnded(TurnOutcome::Finished));
    assert_eq!(says(&desk.model, flaky).last().unwrap(), "And commit.");
    desk.is_same(Some(flaky));

    // One begins there.
    let start = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: Some(ProjectId(1)),
    };
    desk.does_there(start);
    let own = select::current(&desk.phone, MAIN).unwrap();
    let sent = send(&mut desk.phone, own, "Begin.");
    desk.hears(sent);
    let begun = select::current(&desk.phone, MAIN).unwrap();
    assert!(begun.0 < OWN_THREADS && desk.model.threads.contains_key(&begun));
    desk.is_same(Some(begun));
    desk.does_there(ThreadMessage::Stopped(begun));
    desk.does_there(ThreadMessage::Archived(begun));
    assert!(desk.model.threads[&begun].archived);
    desk.is_same(None);
}

#[test]
fn what_waits_as_a_turn_is_stopped_on_a_phone_is_typed_again_there_and_not_at_the_desk() {
    let mut desk = Desk::new();
    let opens = show(&mut desk.phone, LOGIN);
    desk.hears(opens);
    // One is on its way into the turn, one waits for its end.
    let sent = send(&mut desk.phone, LOGIN, "One");
    desk.hears(sent);
    desk.does_there(ThreadMessage::DraftChanged(LOGIN, "Two".into()));
    desk.does_there(ThreadMessage::SentOther(LOGIN));
    let there = &desk.model.threads[&LOGIN];
    assert_eq!((there.steered.len(), there.queue.len()), (1, 1));
    let steered = there.steered[0].message.id;
    let at_desk = ThreadMessage::DraftChanged(LOGIN, "At the desk".into());
    update(
        &mut desk.model,
        NOW + 60_000,
        crate::model::Message::Threads(at_desk),
    );

    desk.does_there(ThreadMessage::Stopped(LOGIN));
    assert_eq!(typed(&desk.phone, LOGIN), "Two");
    // The agent did not take the other, and tells so only now.
    desk.says(LOGIN, Event::NotSteered(crate::agent::SteerId(steered)));
    desk.says(LOGIN, Event::TurnEnded(TurnOutcome::Stopped));
    assert_eq!(typed(&desk.phone, LOGIN), "One\n\nTwo");
    assert_eq!(typed(&desk.model, LOGIN), "At the desk");
    assert!(desk.model.threads[&LOGIN].returned.is_empty());
    desk.is_same(Some(LOGIN));
}

#[test]
fn a_thread_that_a_later_app_tells_otherwise_stays_and_it_says_which_to_update() {
    let mut model = there();
    assert_eq!(is_behind(&model), None);
    told(
        &mut model,
        [is(
            "thread/1",
            json!({"status": "dreaming", "title": "New"}),
        )],
    );
    assert_eq!(&*model.threads[&LOGIN].title, "Fix login");
    let mut parts = all();
    let ToPhone::Hello { speaks, .. } = &mut parts[0] else {
        panic!("it says hello first");
    };
    *speaks = 2;
    told(&mut model, parts);
    assert!(is_behind(&model).unwrap().contains("newer"));
}

#[test]
fn a_thread_with_an_act_on_its_way_is_in_the_list_after_a_restart_without_a_line() {
    let mut model = there();
    show(&mut model, LOGIN);
    told(&mut model, [ToPhone::Said(login())]);
    one_act(send(&mut model, LOGIN, "And now?"));
    hear(&mut model, [Heard::Left("No network.".into())]);
    let model = again(&model);
    assert_eq!(waiting(&model, LOGIN).len(), 1);
    assert_eq!(&*model.threads[&LOGIN].title, "Fix login");
}
