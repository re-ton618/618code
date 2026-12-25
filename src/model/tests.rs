mod agents;
mod aside;
mod background;
mod capri;
mod capri_acts;
mod capri_doubts;
mod capri_tells;
mod capri_yes;
mod commands;
mod find;
mod kept;
mod news;
mod outside;
mod subagents;
mod titles;
mod voice;

use nsh_core::element::Placement;
use nsh_core::geometry::px;

use super::chat::{Message as ChatMessage, Scroll};
use super::conversation::{Answer, CallState, EntryKind};
use super::folders::Message as FolderMessage;
use super::keybinds::Action;
use super::layout_text::encode;
use super::projects::{Message as ProjectMessage, Purpose};
use super::saved::Work;
use super::settings::{ProfileId, Sending};
use super::tabs::Message as TabMessage;
use super::thread::{Draft, Known, Status, Thread, UNTITLED};
use super::threads::Message as ThreadMessage;
use super::turns::Row;
use super::windows::{Message as WindowMessage, Page, Region};
use super::*;
use crate::agent::{
    ApprovalRequest, CallId, Command, Decision, Event, Past, PlanStep, Question, RequestId,
    StepState, Tool, TurnOutcome,
};
use nsh_core::prelude::SharedString;

const MAIN: WindowId = WindowId::MAIN;
const LOGIN: ThreadId = ThreadId(1);
const OPUS: ThreadId = ThreadId(2);
const LIMITS: ThreadId = ThreadId(4);
const RESTING: ThreadId = ThreadId(8);

fn model() -> Model {
    crate::testing::world()
}

fn area() -> Size<Points> {
    Size::new(px(1_000.0), px(800.0))
}

/// The layout of a window, as text.
fn layout(model: &Model, window: WindowId) -> String {
    encode(&model.windows.get(window).unwrap().tabs.layout().center)
}

fn tab(thread: ThreadId) -> Kind {
    Kind::Thread(thread)
}

fn threads(model: &mut Model, message: ThreadMessage) -> Outcome {
    update(model, 1_000, Message::Threads(message))
}

fn windows(model: &mut Model, message: WindowMessage) -> Outcome {
    update(model, 1_000, Message::Windows(message))
}

fn key(model: &mut Model, window: WindowId, action: Action) -> Vec<Effect> {
    let message = Message::Key {
        window,
        action,
        area: area(),
    };
    update(model, 1_000, message).effects
}

fn report(model: &mut Model, thread: ThreadId, events: impl IntoIterator<Item = Event>) -> Outcome {
    let reports = events
        .into_iter()
        .map(|event| Report {
            thread,
            at: 2_000,
            event,
        })
        .collect();
    update(model, 2_000, Message::Agents(reports))
}

fn say(model: &mut Model, thread: ThreadId, text: &str) -> Outcome {
    let draft = Draft {
        text: text.to_owned(),
        ..Draft::default()
    };
    threads(model, ThreadMessage::Prompted(thread, draft))
}

fn orders(outcome: &Outcome) -> Vec<&Command> {
    outcome
        .effects
        .iter()
        .filter_map(|effect| match effect {
            Effect::Order(order) => Some(&order.command),
            _ => None,
        })
        .collect()
}

fn last(model: &Model, thread: ThreadId) -> &EntryKind {
    &model.threads[&thread].conversation.last().unwrap().1.kind
}

fn command(line: &'static str) -> Tool {
    Tool::Command { line: line.into() }
}

fn approval(request: u32) -> Event {
    Event::ApprovalAsked(ApprovalRequest {
        request: RequestId(request),
        call: None,
        tool: command("make"),
        reason: "Builds it.".into(),
        always: true,
    })
}

#[test]
fn a_chunk_reaches_its_own_entry_and_nothing_else() {
    let mut model = model();
    say(&mut model, RESTING, "Go on");
    model.take_touched();

    // The first one makes the entry; that is news to the whole model.
    let begun = report(&mut model, RESTING, [Event::TextChunk("One".into())]);
    assert_eq!(begun.reach, Reach::Model);
    model.take_touched();

    let more = report(
        &mut model,
        RESTING,
        [
            Event::TextChunk(" and two".into()),
            Event::TextChunk(" and three".into()),
        ],
    );
    assert_eq!(more.reach, Reach::Entries);
    let (id, _) = model.threads[&RESTING].conversation.last().unwrap();
    assert_eq!(model.take_touched(), [(RESTING, id)]);
    assert!(matches!(last(&model, RESTING),
        EntryKind::Assistant { text, streaming: true } if text == "One and two and three"));

    // One tick of several threads reaches as far as its farthest report.
    let call = CallId(9_000);
    let mixed = report(
        &mut model,
        RESTING,
        [
            Event::TextChunk(".".into()),
            Event::ToolStarted {
                call,
                tool: command("make"),
            },
            Event::ToolOutput {
                call,
                output: "ok\n".into(),
            },
        ],
    );
    assert_eq!(mixed.reach, Reach::Model);
    // What was being said is whole once something else begins.
    let said = model.threads[&RESTING].conversation.get(id).unwrap();
    assert!(matches!(
        said.kind,
        EntryKind::Assistant {
            streaming: false,
            ..
        }
    ));
}

#[test]
fn a_message_begins_a_turn_and_names_a_thread_that_has_no_title() {
    let mut model = model();
    let begun = threads(
        &mut model,
        ThreadMessage::Started {
            window: MAIN,
            profile: Some(ProfileId(1)),
            project: Some(ProjectId(1)),
        },
    );
    let Some(Kind::Thread(id)) = select::focused(&model, MAIN) else {
        panic!("the new thread is in front");
    };
    assert!(begun.effects.contains(&Effect::FocusComposer(id)));
    assert_eq!(model.threads[&id].title, UNTITLED);

    let sent = say_to(&mut model, id, "Fix the cover\nplease");
    let [Command::Prompt { text, setup, .. }] = orders(&sent)[..] else {
        panic!("one prompt goes out, not {:?}", sent.effects);
    };
    assert_eq!(text.as_str(), "Fix the cover\nplease");
    assert_eq!(setup.model.as_str(), "google/flash");
    assert_eq!(setup.folder.as_str(), "/nowhere/618player");
    let thread = &model.threads[&id];
    assert_eq!(thread.title.as_str(), "Fix the cover");
    assert_eq!(thread.status, Status::Running);
    assert!(thread.desk.draft.is_empty());

    // Nothing typed, nothing sent.
    let nothing = threads(&mut model, ThreadMessage::Sent(id));
    assert_eq!(nothing, Outcome::from(Reach::Nothing));
}

#[test]
fn a_window_is_about_the_thread_used_last_in_it() {
    let mut model = model();
    windows(&mut model, WindowMessage::Show(MAIN, tab(OPUS)));
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    assert_eq!(select::current(&model, MAIN), Some(OPUS));
    // The next thread is begun where that one works.
    threads(
        &mut model,
        ThreadMessage::Started {
            window: MAIN,
            profile: None,
            project: None,
        },
    );
    let begun = select::current(&model, MAIN).unwrap();
    assert_ne!(begun, OPUS);
    let project = |id| model.threads[&id].desk.project;
    assert_eq!(project(begun), project(OPUS));

    // Not one that is open in another window, or in none.
    let mut model = self::model();
    for thread in [LOGIN, OPUS] {
        windows(&mut model, WindowMessage::Moved(tab(thread), None));
    }
    assert_eq!(select::current(&model, MAIN), None);
}

/// No field is on screen here: what is to be written goes in the draft, and
/// what is to be sent after it does.
fn unseen(model: &mut Model, mut outcome: Outcome) -> Outcome {
    for effect in std::mem::take(&mut outcome.effects) {
        match effect {
            Effect::Write(thread, written) => {
                let written = field::Message::Unseen(thread, written);
                let written = update(model, 2_000, Message::Field(written));
                outcome.effects.extend(unseen(model, written).effects);
            }
            Effect::SendSoon(thread, _) => {
                let sent = threads(model, ThreadMessage::Sent(thread));
                outcome.effects.extend(sent.effects);
            }
            effect => outcome.effects.push(effect),
        }
    }
    outcome
}

/// Types it in the thread's composer and sends it.
fn say_to(model: &mut Model, thread: ThreadId, text: &str) -> Outcome {
    threads(model, ThreadMessage::DraftChanged(thread, text.into()));
    threads(model, ThreadMessage::Sent(thread))
}

#[test]
fn messages_of_a_running_turn_wait_for_its_end_one_by_one() {
    let mut model = model();
    model.settings.sending = Sending::Queue;
    for text in ["First", "Second", "Third"] {
        assert!(orders(&say_to(&mut model, LOGIN, text)).is_empty());
    }
    let second = model.threads[&LOGIN].queue[1].id;
    threads(&mut model, ThreadMessage::Unqueued(LOGIN, second));

    let ended = report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    let [Command::Prompt { text, .. }] = orders(&ended)[..] else {
        panic!("the first goes out");
    };
    assert_eq!(text.as_str(), "First");
    assert_eq!(model.threads[&LOGIN].queue.len(), 1);
    assert_eq!(model.threads[&LOGIN].status, Status::Running);
}

#[test]
fn a_stop_ends_the_turn_at_once_and_gives_back_what_waited() {
    let mut model = model();
    model.settings.sending = Sending::Queue;
    let call = CallId(9_000);
    report(
        &mut model,
        LOGIN,
        [
            Event::ToolStarted {
                call,
                tool: command("make"),
            },
            approval(9_001),
        ],
    );
    say_to(&mut model, LOGIN, "And the tests");
    threads(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "Half".into()),
    );

    let stopped = threads(&mut model, ThreadMessage::Stopped(LOGIN));
    assert_eq!(orders(&stopped), [&Command::Stop]);
    let thread = &model.threads[&LOGIN];
    assert_eq!(thread.status, Status::Idle);
    assert_eq!(thread.awaited(), None);
    assert!(thread.queue.is_empty());
    assert_eq!(thread.desk.draft.text, "And the tests\n\nHalf");
    let open = thread
        .conversation
        .iter()
        .any(|(_, entry)| match &entry.kind {
            EntryKind::Tool(call) => call.state == CallState::Running,
            EntryKind::Approval { answer, .. } => *answer == Answer::Awaited,
            _ => false,
        });
    assert!(!open);

    // What was on its way is passed over, and a second stop does nothing.
    let length = thread.conversation.len();
    let late = report(&mut model, LOGIN, [Event::TextChunk("late".into())]);
    assert_eq!(late.reach, Reach::Nothing);
    assert_eq!(model.threads[&LOGIN].conversation.len(), length);
    assert!(
        threads(&mut model, ThreadMessage::Stopped(LOGIN))
            .effects
            .is_empty()
    );
}

#[test]
fn an_approval_is_decided_once() {
    let mut model = model();
    let entry = model.threads[&OPUS].awaited().unwrap();
    let EntryKind::Approval { asked, .. } =
        &model.threads[&OPUS].conversation.get(entry).unwrap().kind
    else {
        panic!("it waits for an approval");
    };
    let request = asked.request;
    let decide = |decision| ThreadMessage::Decided {
        thread: OPUS,
        request,
        decision,
    };
    model.take_touched();
    let decided = threads(&mut model, decide(Decision::AllowAlways));
    assert_eq!(
        orders(&decided),
        [&Command::Decide {
            request,
            decision: Decision::AllowAlways
        }]
    );
    assert_eq!(model.take_touched(), [(OPUS, entry)]);
    assert_eq!(model.threads[&OPUS].status, Status::Running);
    // Pressed twice, or answered in the chat and in the Agents tab.
    let again = threads(&mut model, decide(Decision::Deny));
    assert_eq!(again, Outcome::from(Reach::Nothing));
}

#[test]
fn what_is_sent_to_a_question_answers_it() {
    let mut model = model();
    // A file is no answer, and stays for the message after it.
    threads(
        &mut model,
        ThreadMessage::Attached(LIMITS, vec!["a.log".into()]),
    );
    assert!(!model.can_send(LIMITS));
    let sent = say_to(&mut model, LIMITS, "At once");
    assert_eq!(
        model.threads[&LIMITS].desk.draft.files,
        ["a.log"].map(SharedString::from)
    );
    let [Command::Reply { text, .. }] = orders(&sent)[..] else {
        panic!("an answer goes out, not {:?}", sent.effects);
    };
    assert_eq!(text.as_str(), "At once");
    assert_eq!(model.threads[&LIMITS].status, Status::Running);

    // A choice is the same.
    let request = RequestId(9_000);
    let question = Question {
        request,
        text: "Which?".into(),
        choices: vec!["This".into()],
        many: false,
    };
    report(&mut model, LIMITS, [Event::QuestionAsked(question)]);
    let replied = threads(
        &mut model,
        ThreadMessage::Replied {
            thread: LIMITS,
            request,
            text: "This".into(),
        },
    );
    assert_eq!(orders(&replied).len(), 1);
}

#[test]
fn a_finished_thread_is_news_until_it_is_looked_at() {
    let mut model = model();
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Agents));
    report(&mut model, LOGIN, [Event::TurnEnded(TurnOutcome::Finished)]);
    assert_eq!(model.threads[&LOGIN].status, Status::Done);
    windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    assert_eq!(model.threads[&LOGIN].status, Status::Idle);
    assert_eq!(model.recent[0], LOGIN);
}

#[test]
fn a_tab_moves_to_a_window_of_its_own_and_back_as_that_closes() {
    let mut model = model();
    assert_eq!(layout(&model, MAIN), "h(t(thread-1*,thread-2,agents))");
    let scroll = Scroll::At {
        row: Row::Entry(EntryId(3)),
        offset: 12.0,
    };
    update(
        &mut model,
        0,
        Message::Chat(ChatMessage::Scrolled(LOGIN, scroll)),
    );

    let moved = windows(&mut model, WindowMessage::Moved(tab(LOGIN), None));
    let second = WindowId(1);
    assert_eq!(layout(&model, MAIN), "h(t(thread-2*,agents))");
    assert_eq!(layout(&model, second), "h(t(thread-1*))");
    assert!(moved.effects.contains(&Effect::FocusWindow(second)));
    let saves = moved
        .effects
        .iter()
        .filter(|effect| **effect == Effect::SaveLayout);
    assert_eq!(saves.count(), 1);
    assert!(!model.windows.get(second).unwrap().sidebar.shown);
    // It keeps its scroll place, and streams on.
    assert_eq!(model.threads[&LOGIN].view.scroll, scroll);
    let length = model.threads[&LOGIN].conversation.len();
    let call = CallId(9_000);
    let tool = command("make");
    report(&mut model, LOGIN, [Event::ToolStarted { call, tool }]);
    assert_eq!(model.threads[&LOGIN].conversation.len(), length + 1);

    // Alone in its window it has one to itself already.
    windows(&mut model, WindowMessage::Moved(tab(LOGIN), None));
    assert_eq!(model.windows.iter().count(), 2);

    // Into the other window, by command.
    windows(&mut model, WindowMessage::Moved(tab(OPUS), Some(second)));
    assert_eq!(layout(&model, MAIN), "h(t(agents*))");
    assert_eq!(layout(&model, second), "h(t(thread-1,thread-2*))");

    // Closed, it gives its tabs back behind those that show.
    windows(&mut model, WindowMessage::Closed(second));
    assert_eq!(layout(&model, MAIN), "h(t(agents*,thread-1,thread-2))");
    assert_eq!(model.windows.iter().count(), 1);
    // A window's number is not given twice.
    windows(&mut model, WindowMessage::Moved(tab(LOGIN), None));
    assert!(model.windows.get(WindowId(2)).is_some());
}

#[test]
fn a_tab_is_open_once_across_the_windows() {
    let mut model = model();
    let second = WindowId(1);
    windows(&mut model, WindowMessage::Moved(tab(LOGIN), None));

    // Shown, it is brought up where it is.
    let shown = windows(&mut model, WindowMessage::Show(MAIN, tab(LOGIN)));
    assert_eq!(shown.effects, [Effect::FocusWindow(second)]);

    // Opened in a place, it goes there; the window it was alone in goes.
    windows(
        &mut model,
        WindowMessage::OpenAside {
            window: MAIN,
            kind: tab(LOGIN),
            side: Placement::Right,
            area: area(),
        },
    );
    assert_eq!(
        layout(&model, MAIN),
        "h(t(thread-2*,agents):500,t(thread-1*):500)"
    );
    assert_eq!(model.windows.iter().count(), 1);

    windows(&mut model, WindowMessage::Moved(Kind::Agents, None));
    windows(
        &mut model,
        WindowMessage::OpenBeside {
            window: MAIN,
            kind: Kind::Agents,
            beside: Some(tab(LOGIN)),
        },
    );
    assert_eq!(model.windows.iter().count(), 1);
    assert_eq!(model.windows.window_of(Kind::Agents), Some(MAIN));

    // An extra window goes with its last tab; the main one stays empty.
    windows(&mut model, WindowMessage::Moved(tab(LOGIN), None));
    let third = model.windows.window_of(tab(LOGIN)).unwrap();
    let close = |window| WindowMessage::Tabs(window, TabMessage::CloseActive);
    windows(&mut model, close(third));
    assert!(model.windows.get(third).is_none());
    windows(&mut model, close(MAIN));
    windows(&mut model, close(MAIN));
    assert_eq!(layout(&model, MAIN), "h()");
}

#[test]
fn an_unused_thread_goes_with_its_tab_and_a_begun_one_stays() {
    let mut model = model();
    let known = model.threads.len();
    let start = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: None,
    };
    let close = WindowMessage::Tabs(MAIN, TabMessage::CloseActive);
    threads(&mut model, start.clone());
    let first = select::current(&model, MAIN);
    windows(&mut model, close.clone());
    assert_eq!(model.threads.len(), known);

    threads(&mut model, start);
    let second = select::current(&model, MAIN);
    // What is still kept of the first is not this one's.
    assert_ne!(second, first);
    threads(
        &mut model,
        ThreadMessage::DraftChanged(second.unwrap(), "Later".into()),
    );
    windows(&mut model, close);
    assert_eq!(model.threads.len(), known + 1);
}

#[test]
fn an_archived_thread_stops_and_leaves_every_list() {
    let mut model = model();
    let archived = threads(&mut model, ThreadMessage::Archived(LOGIN));
    assert_eq!(orders(&archived), [&Command::Stop, &Command::Leave]);
    assert_eq!(model.windows.window_of(tab(LOGIN)), None);
    assert!(!model.recent.contains(&LOGIN));
    let listed = select::by_project(&model);
    assert!(!listed.iter().any(|(_, threads)| threads.contains(&LOGIN)));
}

#[test]
fn the_windows_are_restored_as_they_were_saved() {
    let mut model = model();
    windows(&mut model, WindowMessage::Moved(tab(OPUS), None));
    windows(&mut model, WindowMessage::Show(MAIN, Kind::Settings));
    let sized = |region, width| WindowMessage::SidebarSized {
        window: MAIN,
        region,
        width,
        of: 2_000.0,
    };
    windows(&mut model, sized(Region::Threads, 1_500.0));
    windows(&mut model, sized(Region::Folder, 500.0));
    windows(
        &mut model,
        WindowMessage::SidebarToggled(MAIN, Region::Folder),
    );
    windows(&mut model, WindowMessage::PageChosen(MAIN, Page::Git));
    let second = WindowId(1);
    windows(
        &mut model,
        WindowMessage::SidebarToggled(second, Region::Threads),
    );
    // Files are not there again, nor is a window that has nothing else.
    for path in ["a.rs", "b.rs"] {
        let opened = FolderMessage::Opened {
            window: MAIN,
            project: ProjectId(0),
            path: path.into(),
            view: folders::View::Text,
        };
        update(&mut model, 0, Message::Folders(opened));
    }
    let file = select::focused(&model, MAIN).unwrap();
    windows(&mut model, WindowMessage::Moved(file, None));
    assert_eq!(model.windows.iter().count(), 3);
    // One that is gone by the next run has no tab there.
    threads(
        &mut model,
        ThreadMessage::Started {
            window: second,
            profile: None,
            project: None,
        },
    );

    let saved = serde_json::to_string(&model.layout()).unwrap();
    let saved: windows::SavedLayout = serde_json::from_str(&saved).unwrap();
    let mut restored = crate::testing::restored(Some(&saved));
    assert_eq!(layout(&restored, MAIN), "h(t(thread-1,agents,settings*))");
    assert_eq!(restored.windows.iter().count(), 2);
    let main = restored.windows.get(MAIN).unwrap();
    assert_eq!(main.sidebar.width(1_000.0), 330.0);
    assert_eq!(main.folder.width(1_000.0), 250.0);
    assert!(main.folder.shown && main.page == Page::Git);
    assert_eq!(layout(&restored, second), "h(t(thread-2*))");
    assert!(restored.windows.get(second).unwrap().sidebar.shown);
    // The next window gets a number of its own.
    windows(&mut restored, WindowMessage::Moved(Kind::Agents, None));
    assert!(restored.windows.get(WindowId(2)).is_some());

    // What cannot be read is passed over.
    let broken = r#"{"windows":[{"id":0,"layout":"nonsense","focus":null,
        "sidebar":{"shown":true,"share":0.2}}]}"#;
    let broken: windows::SavedLayout = serde_json::from_str(broken).unwrap();
    let model = crate::testing::restored(Some(&broken));
    assert_eq!(layout(&model, MAIN), "h()");
}

#[test]
fn a_split_asks_which_tab_goes_in_it() {
    let mut model = model();
    assert!(key(&mut model, MAIN, Action::SplitRight).is_empty());
    assert!(model.opening.is_some());
    let picked = Message::Picked {
        pick: Some(input::Pick::Tab(Kind::Agents)),
        area: area(),
    };
    let effects = update(&mut model, 0, picked).effects;
    assert_eq!(model.opening, None);
    assert_eq!(
        layout(&model, MAIN),
        "h(t(thread-1*,thread-2):500,t(agents*):500)"
    );
    assert!(effects.contains(&Effect::FocusPane(MAIN, Kind::Agents)));

    // A thread that is yet to begin gets the pane and its composer the
    // keyboard.
    key(&mut model, MAIN, Action::SplitDown);
    let picked = Message::Picked {
        pick: Some(input::Pick::NewThread(ProfileId(1))),
        area: area(),
    };
    let effects = update(&mut model, 0, picked).effects;
    let Some(Kind::Thread(new)) = select::focused(&model, MAIN) else {
        panic!("the new thread is in front");
    };
    assert!(layout(&model, MAIN).contains(&format!("v(t(agents*),t(thread-{}*))", new.0)));
    assert!(effects.contains(&Effect::FocusComposer(new)));
}

#[test]
fn the_waiting_key_goes_through_all_that_wait() {
    let mut model = model();
    let mut seen = Vec::new();
    for _ in 0..3 {
        key(&mut model, MAIN, Action::NextWaiting);
        seen.push(select::focused(&model, MAIN));
    }
    // The one that has waited longest first, then round.
    assert_eq!(
        seen,
        [Some(tab(LIMITS)), Some(tab(OPUS)), Some(tab(LIMITS))]
    );
}

#[test]
fn a_zoomed_pane_is_told_when_it_is_and_when_it_no_longer_is() {
    let zooms = |effects: Vec<Effect>| {
        effects.into_iter().find_map(|effect| match effect {
            Effect::ZoomPane(MAIN, pane) => Some(pane),
            _ => None,
        })
    };
    let mut model = model();
    let aside = WindowMessage::OpenAside {
        window: MAIN,
        kind: Kind::Agents,
        side: Placement::Right,
        area: area(),
    };
    windows(&mut model, aside);
    assert!(matches!(
        zooms(key(&mut model, MAIN, Action::Zoom)),
        Some(Some(_))
    ));
    assert_eq!(zooms(key(&mut model, MAIN, Action::FocusLeft)), Some(None));
    assert_eq!(zooms(key(&mut model, MAIN, Action::FocusRight)), None);
}

#[test]
fn a_scroll_is_kept_and_told_only_as_it_leaves_the_end() {
    let mut model = model();
    let mut scrolled = |scroll| {
        let message = Message::Chat(ChatMessage::Scrolled(LOGIN, scroll));
        update(&mut model, 0, message).reach
    };
    let at = |offset| Scroll::At {
        row: Row::Entry(EntryId(2)),
        offset,
    };
    assert_eq!(scrolled(at(1.0)), Reach::Model);
    assert_eq!(scrolled(at(20.0)), Reach::Nothing);
    assert_eq!(scrolled(Scroll::End), Reach::Model);
    assert_eq!(scrolled(Scroll::End), Reach::Nothing);
}

fn projects(model: &mut Model, message: ProjectMessage) -> Outcome {
    update(model, 1_000, Message::Projects(message))
}

#[test]
fn several_things_asked_for_at_once_wait_until_the_last_is_answered() {
    let mut model = model();
    let question = Question {
        request: RequestId(9_003),
        text: "Which?".into(),
        choices: Vec::new(),
        many: false,
    };
    let asked = [
        approval(9_001),
        approval(9_002),
        Event::QuestionAsked(question),
        approval(9_004),
    ];
    report(&mut model, LOGIN, asked);
    let mut seen = Vec::new();
    for request in [9_004, 9_001] {
        let request = RequestId(request);
        let decided = ThreadMessage::Decided {
            thread: LOGIN,
            request,
            decision: Decision::AllowOnce,
        };
        threads(&mut model, decided);
        seen.push(model.threads[&LOGIN].status);
    }
    // What the agent does meanwhile does not hide that it waits.
    let call = CallId(9_000);
    let tool = command("make");
    report(&mut model, LOGIN, [Event::ToolStarted { call, tool }]);
    assert_eq!(model.threads[&LOGIN].doing.as_str(), "Which?");
    let sent = say_to(&mut model, LOGIN, "This one");
    assert!(matches!(orders(&sent)[..], [Command::Reply { .. }]));
    seen.push(model.threads[&LOGIN].status);
    report(&mut model, LOGIN, [Event::Withdrawn(RequestId(9_002))]);
    seen.push(model.threads[&LOGIN].status);
    use Status::{AwaitsAnswer, AwaitsApproval, Running};
    assert_eq!(seen, [AwaitsAnswer, AwaitsAnswer, AwaitsApproval, Running]);
}

/// What a thread waits for, and what is typed in it, as this is to be.
#[derive(Clone, Default)]
struct Expected {
    questions: Vec<u32>,
    approvals: Vec<u32>,
    typed: String,
    /// The question that was open as the last letter was typed.
    meant: Option<u32>,
}

impl Expected {
    fn answers(&self) -> Option<u32> {
        let meant = self.meant.filter(|of| self.questions.contains(of));
        meant.or(self.questions.last().copied())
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
                text: "Which?".into(),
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
            is.typed.push('a');
            is.meant = is.answers();
            threads(model, ThreadMessage::DraftChanged(LOGIN, is.typed.clone()));
        }
        Step::Sent if is.typed.is_empty() => return false,
        Step::Sent => {
            let steered = model.threads[&LOGIN].steered.len();
            let sent = threads(model, ThreadMessage::Sent(LOGIN));
            match (is.answers(), &orders(&sent)[..]) {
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
            is.meant = None;
        }
    }
    // What the box says is what comes of it, and all else is as it was.
    let thread = &model.threads[&LOGIN];
    let asks = thread.asks().map(|asked| asked.request.0);
    assert_eq!(asks, is.answers());
    let waits = is.questions.len() + is.approvals.len();
    assert_eq!(
        thread.asks_among_others().is_some(),
        asks.is_some() && waits > 1
    );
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
fn what_is_written_answers_the_open_question_in_whatever_order_things_come_and_go() {
    const STEPS: [Step; 10] = [
        Step::Question,
        Step::Approval,
        Step::Typed,
        Step::Sent,
        Step::Chosen { first: true },
        Step::Chosen { first: false },
        Step::Allowed { first: true },
        Step::Allowed { first: false },
        Step::Withdrawn { question: true },
        Step::Withdrawn { question: false },
    ];
    /// Enough for two questions and an approval with something typed before,
    /// between and after, and sent.
    const LONGEST: usize = 7;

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

#[test]
fn files_alone_are_no_answer_beside_an_approval_either() {
    let mut model = model();
    let asked = Question {
        request: RequestId(1),
        text: "Which?".into(),
        choices: Vec::new(),
        many: false,
    };
    report(
        &mut model,
        LOGIN,
        [Event::QuestionAsked(asked), approval(2)],
    );
    threads(
        &mut model,
        ThreadMessage::Attached(LOGIN, vec!["/a.png".into()]),
    );
    assert!(!model.can_send(LOGIN));
    let sent = say_to(&mut model, LOGIN, "This one");
    assert!(matches!(orders(&sent)[..], [Command::Reply { .. }]));
    // They stay for the next message.
    assert_eq!(model.threads[&LOGIN].desk.draft.files.len(), 1);
}

#[test]
fn a_thread_at_rest_is_told_as_the_same_however_it_came_to_it() {
    let mut model = model();
    let said = |model: &Model| {
        let line = select::line(model, RESTING);
        (line.state().to_string(), line.doing.to_string())
    };
    say(&mut model, RESTING, "Go on");
    let finished = Event::TurnEnded(TurnOutcome::Finished);
    report(&mut model, RESTING, [finished]);
    model.threads.get_mut(&RESTING).unwrap().status = Status::Done;
    assert_eq!(said(&model), ("Finished".into(), "Finished".into()));
    model.threads.get_mut(&RESTING).unwrap().seen();
    assert_eq!(said(&model), ("Idle".into(), "Idle".into()));
}

#[test]
fn what_is_learned_of_a_call_is_so_of_what_asks_for_it() {
    let mut model = model();
    let call = CallId(9_000);
    let mut asked = approval(9_001);
    if let Event::ApprovalAsked(asked) = &mut asked {
        asked.call = Some(call);
    }
    let tool = command("make all");
    report(
        &mut model,
        LOGIN,
        [asked, Event::ToolChanged { call, tool }],
    );
    let EntryKind::Approval { asked, .. } = last(&model, LOGIN) else {
        panic!("it asks");
    };
    assert_eq!(asked.tool, command("make all"));
}

#[test]
fn the_first_thread_waits_for_a_folder_to_begin_in() {
    let mut model = Model::new(Settings::default(), &Work::default(), 0, None);
    assert_eq!(layout(&model, MAIN), "h(t(agents*))");
    let start = ThreadMessage::Started {
        window: MAIN,
        profile: None,
        project: None,
    };
    let purpose = Purpose::NewThread(MAIN, None);
    let asks = threads(&mut model, start);
    assert_eq!(asks.effects, [Effect::ChooseFolder(purpose)]);
    assert!(model.threads.is_empty());

    let chosen = ProjectMessage::Chosen("/home/me/app/".into(), purpose);
    projects(&mut model, chosen.clone());
    let begun = select::current(&model, MAIN).expect("it begins");
    assert_eq!(select::projects(&model)[0].1.as_str(), "app");
    // The same folder is the same project.
    projects(&mut model, chosen);
    assert_eq!(model.projects.len(), 1);

    // It can go elsewhere until something is said in it.
    let other = ProjectMessage::Chosen("/home/me/other".into(), Purpose::Thread(begun));
    projects(&mut model, other);
    let there = model.threads[&begun].desk.project;
    assert_eq!(model.project(there).unwrap().name.as_str(), "other");
    say_to(&mut model, begun, "Hello");
    threads(
        &mut model,
        ThreadMessage::ProjectChosen(begun, ProjectId(0)),
    );
    assert_eq!(model.threads[&begun].desk.project, there);

    // Nor can its folder go while it is listed.
    projects(&mut model, ProjectMessage::Removed(there));
    assert_eq!(model.projects.len(), 2);
    threads(&mut model, ThreadMessage::Archived(begun));
    projects(&mut model, ProjectMessage::Removed(there));
    assert_eq!(model.projects.len(), 1);
}

#[test]
fn a_thread_is_there_in_the_next_run_and_is_read_as_its_tab_shows() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::SessionNamed("s-1".into())]);
    threads(
        &mut model,
        ThreadMessage::DraftChanged(LOGIN, "Half".into()),
    );
    threads(&mut model, ThreadMessage::Archived(OPUS));
    // This run began at 10 minutes, the next one an hour after it.
    let kept = serde_json::to_string(&model.work(600_000)).unwrap();
    let work: Work = serde_json::from_str(&kept).unwrap();
    let mut next = Model::new(Settings::default(), &work, 4_200_000, None);

    let thread = &next.threads[&LOGIN];
    assert_eq!(thread.title.as_str(), "Fix login");
    assert_eq!(thread.desk.draft.text, "Half");
    assert_eq!(thread.status, Status::Idle);
    assert_eq!(thread.known, Known::Unread);
    assert_eq!(
        thread.changed_at,
        model.threads[&LOGIN].changed_at - 3_600_000
    );
    assert!(next.threads[&OPUS].archived && !next.recent.contains(&OPUS));

    let shown = threads(&mut next, ThreadMessage::Shown(LOGIN));
    let [Command::Remember(setup)] = orders(&shown)[..] else {
        panic!("its agent is asked, not {:?}", shown.effects);
    };
    assert_eq!(setup.session.as_ref().map(|id| id.as_str()), Some("s-1"));
    // Once is enough.
    let again = threads(&mut next, ThreadMessage::Shown(LOGIN));
    assert!(orders(&again).is_empty());

    // What is said meanwhile goes after what was said before.
    assert!(orders(&say_to(&mut next, LOGIN, "Go on")).is_empty());
    let past = vec![
        Past::Prompt {
            at: -5_000,
            text: "Fix it".into(),
        },
        Past::Event {
            at: -4_000,
            event: Event::TextChunk("Fixed.".into()),
        },
        Past::Event {
            at: -4_000,
            event: Event::TurnEnded(TurnOutcome::Finished),
        },
    ];
    let told = report(&mut next, LOGIN, [Event::Remembered(Ok(past))]);
    assert!(matches!(orders(&told)[..], [Command::Prompt { .. }]));
    let said: Vec<_> = next.threads[&LOGIN]
        .conversation
        .iter()
        .filter_map(|(_, entry)| match &entry.kind {
            EntryKind::User { text, .. } => Some(text.to_string()),
            _ => None,
        })
        .collect();
    assert_eq!(said, ["Fix it", "Go on"]);
}

#[test]
fn a_conversation_that_cannot_be_told_is_asked_for_again() {
    let mut model = model();
    report(&mut model, LOGIN, [Event::SessionNamed("s-1".into())]);
    let mut next = Model::new(Settings::default(), &model.work(0), 0, None);
    threads(&mut next, ThreadMessage::Shown(LOGIN));
    report(&mut next, LOGIN, [Event::Remembered(Err("No.".into()))]);
    assert_eq!(next.threads[&LOGIN].known, Known::Lost("No.".into()));
    assert!(orders(&threads(&mut next, ThreadMessage::Shown(LOGIN))).is_empty());
    let again = threads(&mut next, ThreadMessage::ReadAgain(LOGIN));
    assert!(matches!(orders(&again)[..], [Command::Remember(_)]));
}

#[test]
fn nothing_of_a_plan_goes_on_once_its_turn_ended() {
    let mut model = model();
    let step = |state| PlanStep {
        text: "Look".into(),
        state,
    };
    let steps = vec![step(StepState::Done), step(StepState::Doing)];
    let ended = Event::TurnEnded(TurnOutcome::Finished);
    report(&mut model, LOGIN, [Event::PlanChanged(steps), ended]);
    let mut entries = model.threads[&LOGIN].conversation.iter().rev();
    let plan = entries.find_map(|(_, entry)| match &entry.kind {
        EntryKind::Plan(steps) => Some(steps.iter().map(|step| step.state).collect::<Vec<_>>()),
        _ => None,
    });
    assert_eq!(plan.unwrap(), [StepState::Done, StepState::Waiting]);
}

#[test]
fn an_agent_that_wakes_by_itself_works_again() {
    let mut model = model();
    report(&mut model, RESTING, [Event::TextChunk("Late".into())]);
    assert_eq!(model.threads[&RESTING].status, Status::Idle);
    let woken = [Event::Woke, Event::TextChunk("It is built.".into())];
    report(&mut model, RESTING, woken);
    assert_eq!(model.threads[&RESTING].status, Status::Running);
    assert!(matches!(last(&model, RESTING),
        EntryKind::Assistant { text, .. } if text == "It is built."));
}
