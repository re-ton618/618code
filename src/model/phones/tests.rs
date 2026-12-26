//! What a phone is told and what it has done, with a phone that takes in what
//! goes over the line as JSON and holds it against the model.

use super::super::aside::Aside;
use super::super::news::Kind as NewsKind;
use super::super::settings::Sending;
use super::super::tabs::Kind;
use super::super::thread::{Draft, Known, Status};
use super::super::threads::Message as ThreadMessage;
use super::super::{Message as ModelMessage, WindowId, select, update as update_model};
use super::tells::Telling;
use super::*;
use crate::agent::{
    Agent, ApprovalRequest, Command, Decision, Effort, Event, Limits, Past, Permission, Question,
    Report, RequestId, Tool, TurnOutcome,
};
use crate::remote::docs::Docs;
use crate::remote::told;
use crate::remote::wire::said::Kind as Said;
use crate::remote::wire::{Entry, Has, News, Setup, ToPhone};
use crate::testing::world;

const KEY: Key = Key([7; 32]);
const EPOCH: Millis = 1_700_000_000_000;
const RUN: u64 = 5;
const LOGIN: ThreadId = ThreadId(1);
const OPUS: ThreadId = ThreadId(2);
const LIMITS: ThreadId = ThreadId(4);
/// At rest, with a long past.
const FLAKY: ThreadId = ThreadId(8);

/// The app and a phone of the user's.
struct Pair {
    model: Model,
    now: Millis,
    telling: Telling,
    phone: Pocket,
    number: u64,
    /// The bytes of JSON that went over.
    told: usize,
}

/// What the phone knows.
#[derive(Default)]
struct Pocket {
    docs: Docs,
    whole: bool,
    entries: BTreeMap<u32, Entry>,
    has: Option<Has>,
    length: u32,
    /// How often text went as what grew, and an entry as one.
    grew: usize,
    entire: usize,
}

impl Pocket {
    fn take(&mut self, told: ToPhone) {
        match told {
            ToPhone::Is(changes) => {
                for change in changes {
                    self.docs.take(change);
                }
            }
            ToPhone::Whole => self.whole = true,
            ToPhone::Said(said) => {
                if said.anew {
                    self.entries.clear();
                }
                self.entire += said.entries.len();
                self.entries.extend(said.entries);
                let kept = |id: &u32, _: &mut Entry| (said.from..said.length).contains(id);
                self.entries.retain(kept);
                for grew in said.grew {
                    let entry = self.entries.get_mut(&grew.entry).unwrap();
                    let (Said::Assistant { text, .. } | Said::Thinking { text, .. }) =
                        &mut entry.kind
                    else {
                        panic!("only text grows");
                    };
                    assert_eq!(text.len(), grew.at as usize);
                    text.push_str(&grew.more);
                    self.grew += 1;
                }
                let run = RUN;
                let (from, changes) = (said.from, said.changes);
                self.has = Some(Has { run, from, changes });
                self.length = said.length;
            }
            _ => {}
        }
    }

    fn thread(&self, id: ThreadId) -> Option<told::Thread> {
        let fields = self.docs.get(&format!("thread/{}", id.0))?.clone();
        Some(serde_json::from_value(fields.into()).unwrap())
    }
}

impl Pair {
    /// The test world with a phone that just came.
    fn new() -> Self {
        let mut pair = Self {
            model: world(),
            now: 100_000,
            telling: Telling::new(RUN),
            phone: Pocket::default(),
            number: 0,
            told: 0,
        };
        let phone = Phone {
            key: KEY,
            name: "Pocket".into(),
            since: EPOCH,
            last_seen: EPOCH,
        };
        pair.does(Message::Paired(phone));
        pair.comes();
        pair
    }

    fn comes(&mut self) -> Vec<Effect> {
        let first = self
            .telling
            .came(KEY, "Desk".into(), &self.model, EPOCH, EPOCH);
        self.phone.docs = Docs::default();
        self.take(first);
        assert!(self.phone.whole);
        self.does(Message::Came(KEY, EPOCH))
    }

    fn sends(&mut self, message: ModelMessage) -> Vec<Effect> {
        update_model(&mut self.model, self.now, message).effects
    }

    fn does(&mut self, message: Message) -> Vec<Effect> {
        self.sends(ModelMessage::Phones(message))
    }

    fn thread(&mut self, message: ThreadMessage) -> Vec<Effect> {
        self.sends(ModelMessage::Threads(message))
    }

    fn says(&mut self, thread: ThreadId, events: impl IntoIterator<Item = Event>) -> Vec<Effect> {
        let at = self.now;
        let report = |event| Report { thread, at, event };
        self.sends(ModelMessage::Agents(
            events.into_iter().map(report).collect(),
        ))
    }

    fn take(&mut self, told: Vec<ToPhone>) -> Vec<ToPhone> {
        for told in &told {
            let line = serde_json::to_string(told).unwrap();
            self.told += line.len();
            self.phone.take(serde_json::from_str(&line).unwrap());
        }
        told
    }

    fn tells(&mut self) -> Vec<ToPhone> {
        let told = self.telling.tell(KEY, &self.model, EPOCH, false);
        self.take(told)
    }

    fn looks(&mut self, at: Option<ThreadId>, in_front: bool) {
        let phone = KEY;
        self.does(Message::Looks {
            phone,
            at,
            in_front,
        });
    }

    /// The user opens the thread on the phone, which has this of it.
    fn opens(&mut self, thread: ThreadId, has: Option<Has>) -> Vec<ToPhone> {
        self.looks(Some(thread), true);
        self.thread(ThreadMessage::Shown(thread));
        self.telling.open(KEY, &self.model, thread, has);
        self.tells()
    }

    /// The phone has what the model has, from its first entry on.
    fn is_same(&self, thread: ThreadId) {
        let conversation = &self.model.threads[&thread].conversation;
        let from = self.phone.has.unwrap().from;
        let here = conversation.iter().skip(from as usize);
        let here: BTreeMap<_, _> = here
            .map(|(id, entry)| (id.0, Entry::of(entry, EPOCH).light()))
            .collect();
        assert_eq!(self.phone.entries, here);
        assert_eq!(self.phone.length as usize, conversation.len());
    }

    /// The user does this on the phone; what came of it, and what it has done.
    fn acts(&mut self, act: Act) -> (Came, Vec<Effect>) {
        self.number += 1;
        self.acts_as(self.number, true, act)
    }

    fn acts_as(&mut self, number: u64, of_this_run: bool, act: Act) -> (Came, Vec<Effect>) {
        let mut effects = self.does(Message::Did {
            phone: KEY,
            number,
            of_this_run,
            act,
        });
        let is = |effect: &Effect| matches!(effect, Effect::Phones(Order::Answer { .. }));
        let at = effects.iter().position(is).expect("it is answered");
        let Effect::Phones(Order::Answer {
            number: of, came, ..
        }) = effects.remove(at)
        else {
            unreachable!()
        };
        assert_eq!(of, number);
        (came, effects)
    }

    fn done(&mut self, act: Act) -> Vec<Effect> {
        let (came, effects) = self.acts(act);
        assert_eq!(came, Ok(None));
        effects
    }

    /// What a phone is told of news as the time goes on for this long.
    fn news_after(&mut self, wait: Millis) -> Vec<News> {
        let until = self.now + wait;
        let mut news = Vec::new();
        while self.now < until {
            self.now += 100;
            let due = ModelMessage::News(super::super::news::Message::Due);
            news.extend(news_in(&self.sends(due)));
        }
        news
    }
}

fn news_in(effects: &[Effect]) -> Vec<News> {
    let news = effects.iter().filter_map(|effect| match effect {
        Effect::Phones(Order::News(_, news)) => Some(news.clone()),
        _ => None,
    });
    news.collect()
}

fn orders(effects: &[Effect]) -> Vec<&Command> {
    let orders = effects.iter().filter_map(|effect| match effect {
        Effect::Order(order) => Some(&order.command),
        _ => None,
    });
    orders.collect()
}

fn prompt(text: &str) -> Draft {
    Draft {
        text: text.into(),
        ..Draft::default()
    }
}

fn text(text: &str) -> Event {
    Event::TextChunk(text.to_owned())
}

fn finished() -> Event {
    Event::TurnEnded(TurnOutcome::Finished)
}

fn approval(request: u32) -> Event {
    Event::ApprovalAsked(ApprovalRequest {
        request: RequestId(request),
        call: None,
        tool: Tool::Command {
            line: "make".into(),
        },
        reason: "Builds it.".into(),
        always: true,
    })
}

fn send(thread: ThreadId, text: &str) -> Act {
    Act::Send {
        thread: thread.0,
        text: text.into(),
        files: Vec::new(),
        other_way: false,
    }
}

fn setup() -> Setup {
    Setup {
        profile: 0,
        agent: Agent::Omp,
        model: "anthropic/opus".into(),
        effort: Effort::Medium,
        permission: Permission::Ask,
        limits: Limits::default(),
    }
}

#[test]
fn a_phone_that_comes_is_told_all_and_then_only_the_fields_that_are_others() {
    let mut pair = Pair::new();
    let known = |pair: &Pair| pair.phone.docs.all(told::THREAD).count();
    assert_eq!(known(&pair), 12);
    let login = pair.phone.thread(LOGIN).unwrap();
    assert_eq!(
        (&*login.title, login.status),
        ("Fix login", Status::Running)
    );
    assert_eq!(login.turn_began, Some(EPOCH - 60_000));
    let asks = pair.phone.thread(OPUS).unwrap().end.unwrap();
    assert!(matches!(
        asks.entries[..],
        [Entry {
            kind: Said::Approval { .. },
            ..
        }]
    ));
    assert!(
        pair.phone
            .docs
            .get("models/omp")
            .is_some_and(|of| of["told"] == true)
    );

    pair.looks(None, true);
    assert!(pair.tells().is_empty());
    pair.thread(ThreadMessage::Muted(FLAKY, true));
    let [ToPhone::Is(changes)] = &pair.tells()[..] else {
        panic!("one thing changed");
    };
    let [change] = &changes[..] else {
        panic!("in one document");
    };
    assert_eq!(change.name, "thread/8");
    assert_eq!(
        serde_json::to_string(&change.set).unwrap(),
        r#"{"muted":true}"#
    );
    assert!(pair.tells().is_empty());
}

#[test]
fn a_phone_nobody_looks_at_is_told_only_what_may_be_news() {
    let mut pair = Pair::new();
    pair.opens(LOGIN, None);
    pair.looks(Some(LOGIN), false);
    pair.says(LOGIN, [text("One"), Event::ContextChanged { used: 9 }]);
    pair.thread(ThreadMessage::EffortChosen(LOGIN, Effort::High));
    assert!(pair.tells().is_empty());
    pair.says(LOGIN, [finished()]);
    pair.thread(ThreadMessage::Archived(FLAKY));
    let told = pair.tells();
    assert!(matches!(told[..], [ToPhone::Is(_)]));
    let login = pair.phone.thread(LOGIN).unwrap();
    assert!(!login.status.in_turn() && login.end.is_some());
    assert_eq!(
        (login.setup.effort, &*login.says),
        (Effort::Medium, "I will look at it first.")
    );
    assert!(pair.phone.thread(FLAKY).unwrap().archived);

    // What they do there is told whole all the same.
    let told = pair.telling.tell(KEY, &pair.model, EPOCH, true);
    pair.take(told);
    let login = pair.phone.thread(LOGIN).unwrap();
    assert_eq!(login.setup.effort, Effort::High);
    // As they look again it has the rest.
    pair.looks(Some(LOGIN), true);
    pair.tells();
    pair.is_same(LOGIN);
    let login = pair.phone.thread(LOGIN).unwrap();
    assert_eq!((login.setup.effort, &*login.says), (Effort::High, "One"));
}

#[test]
fn the_threads_that_are_told_are_the_users_and_the_last_archived_ones_and_what_works_for_them() {
    let mut pair = Pair::new();
    let desk = pair.model.threads[&LOGIN].desk.clone();
    let archived: Vec<_> = (0..50)
        .map(|at| {
            let id = pair.model.add_thread(desk.clone(), 0);
            let thread = pair.model.threads.get_mut(&id).unwrap();
            (thread.archived, thread.aside_at) = (true, at);
            thread.desk.draft = prompt("Kept");
            id
        })
        .collect();
    let news = crate::agent::News::Began;
    let name = "Look".into();
    pair.says(LOGIN, [Event::Subagent { name, news }]);
    pair.thread(ThreadMessage::AskOnSide(LOGIN));
    pair.looks(None, true);
    pair.tells();
    let is_there = |id: &ThreadId| pair.phone.thread(*id).is_some();
    assert_eq!(archived.iter().filter(|id| is_there(id)).count(), 40);
    assert!(!is_there(&archived[9]) && is_there(&archived[10]));
    let all = pair.phone.docs.all(told::THREAD);
    let of: Vec<_> = all.filter(|(_, of)| of["parent"].is_object()).collect();
    assert_eq!(of.len(), 1);
    assert_eq!(of[0].1["parent"]["thread"], 1);

    pair.thread(ThreadMessage::Archived(LOGIN));
    pair.tells();
    let all = pair.phone.docs.all(told::THREAD);
    assert!(all.into_iter().all(|(_, of)| of["parent"].is_null()));
}

#[test]
fn a_streamed_answer_is_told_as_what_grew_and_adds_up() {
    let mut pair = Pair::new();
    pair.opens(LOGIN, None);
    pair.is_same(LOGIN);
    pair.says(LOGIN, [Event::ThinkingChunk("Let me".into())]);
    pair.tells();
    let entire = pair.phone.entire;
    for _ in 0..5 {
        pair.says(LOGIN, [Event::ThinkingChunk(" sée".into())]);
        pair.tells();
        pair.is_same(LOGIN);
    }
    assert_eq!((pair.phone.grew, pair.phone.entire), (5, entire));
    // The thought ends as text begins, all within one look.
    pair.says(LOGIN, [Event::ThinkingChunk(" it".into()), text("It is")]);
    pair.tells();
    pair.is_same(LOGIN);
    pair.says(LOGIN, [text(" done.")]);
    pair.tells();
    assert_eq!(pair.phone.grew, 6);
    pair.says(LOGIN, [text(" Really."), finished()]);
    pair.tells();
    pair.is_same(LOGIN);
}

#[test]
fn what_the_phone_has_is_not_told_again_also_after_a_message_was_taken_back() {
    let mut pair = Pair::new();
    let long = "It is so. ".repeat(500);
    pair.says(LOGIN, [text(&long), Event::TextEnded]);
    pair.opens(LOGIN, None);
    let has = pair.phone.has;

    // Its line breaks; meanwhile a message comes that the agent never took.
    pair.telling.left(KEY);
    pair.does(Message::Left(KEY, EPOCH));
    pair.says(LOGIN, [finished()]);
    pair.thread(ThreadMessage::Prompted(LOGIN, prompt("One")));
    let refused = [Event::NotTaken, Event::LimitReached { spent: None }];
    pair.says(LOGIN, refused);
    pair.thread(ThreadMessage::Unqueued(LOGIN, 1));
    pair.comes();
    pair.told = 0;
    pair.phone.entire = 0;
    pair.opens(LOGIN, has);
    pair.is_same(LOGIN);
    assert_eq!(pair.phone.entire, 1, "the end of the turn");
    assert!(pair.told < long.len(), "{}", pair.told);

    // It has one that is no more, and tells of another run.
    let has = pair.phone.has.unwrap();
    pair.thread(ThreadMessage::LimitsChosen(
        LOGIN,
        Limits {
            warn: None,
            stop: Some(9.0),
        },
    ));
    pair.thread(ThreadMessage::Prompted(LOGIN, prompt("Two")));
    pair.tells();
    pair.is_same(LOGIN);
    let refused = [Event::NotTaken, Event::LimitReached { spent: None }];
    pair.says(LOGIN, refused);
    pair.tells();
    pair.is_same(LOGIN);
    let told = pair.opens(LOGIN, Some(Has { run: 4, ..has }));
    assert!(matches!(&told[..], [.., ToPhone::Said(said)] if said.anew));
}

#[test]
fn a_long_thread_begins_with_its_last_turns_and_has_the_earlier_ones_as_asked() {
    let mut pair = Pair::new();
    pair.opens(FLAKY, None);
    pair.is_same(FLAKY);
    let conversation = &pair.model.threads[&FLAKY].conversation;
    let length = conversation.len() as u32;
    let turns: Vec<_> = conversation.turns().iter().map(|of| of.end.0 + 1).collect();
    let from = pair.phone.has.unwrap().from;
    assert!(
        (60..80).contains(&(length - from)) && turns.contains(&from),
        "{from}"
    );
    let mut at = from;
    while at > 0 {
        let told = pair.telling.earlier(KEY, &pair.model, FLAKY, EPOCH);
        pair.take(told);
        pair.is_same(FLAKY);
        let from = pair.phone.has.unwrap().from;
        assert!(
            from == 0 || at - from >= 100 && turns.contains(&from),
            "{from}"
        );
        at = from;
    }
}

#[test]
fn a_thread_nobody_read_is_read_as_it_opens_and_told_once_it_is_there() {
    let mut pair = Pair::new();
    let kept = |model: &mut Model| {
        let thread = model.threads.get_mut(&FLAKY).unwrap();
        thread.session = Some("kept".into());
        thread.known = Known::Unread;
        thread.conversation = Default::default();
    };
    kept(&mut pair.model);
    let layout = |model: &Model| format!("{:?}", model.layout());
    let before = (
        layout(&pair.model),
        select::focused(&pair.model, WindowId::MAIN),
    );
    pair.looks(Some(FLAKY), true);
    let reads = pair.thread(ThreadMessage::Shown(FLAKY));
    assert!(matches!(orders(&reads)[..], [Command::Remember(_)]));
    pair.telling.open(KEY, &pair.model, FLAKY, None);
    let is_said = |told: &ToPhone| matches!(told, ToPhone::Said(_));
    assert!(!pair.tells().iter().any(is_said));
    let (at, text) = (-5, "Fix it".into());
    pair.says(
        FLAKY,
        [Event::Remembered(Ok(vec![Past::Prompt { at, text }]))],
    );
    assert!(pair.tells().iter().any(is_said));
    pair.is_same(FLAKY);
    assert_eq!(pair.phone.entries.len(), 1);
    // Nothing moved at the desk.
    let after = (
        layout(&pair.model),
        select::focused(&pair.model, WindowId::MAIN),
    );
    assert_eq!(before, after);

    kept(&mut pair.model);
    pair.opens(FLAKY, None);
    pair.says(FLAKY, [Event::Remembered(Err("The file is gone".into()))]);
    pair.tells();
    let lost = pair.phone.thread(FLAKY).unwrap().lost;
    assert_eq!(lost.as_deref(), Some("The file is gone"));
    let effects = pair.done(Act::ReadAgain { thread: FLAKY.0 });
    assert!(matches!(orders(&effects)[..], [Command::Remember(_)]));
    assert!(orders(&pair.done(Act::ReadAgain { thread: FLAKY.0 })).is_empty());
}

#[test]
fn a_message_goes_out_once_and_leaves_what_is_typed_at_the_desk() {
    let mut pair = Pair::new();
    pair.looks(None, true);
    pair.thread(ThreadMessage::DraftChanged(FLAKY, "At the desk".into()));
    let act = Act::Send {
        thread: FLAKY.0,
        text: "Go on".into(),
        files: vec!["/a/b.png".into()],
        other_way: false,
    };
    let (came, effects) = pair.acts_as(900, true, act.clone());
    assert_eq!(came, Ok(None));
    assert!(matches!(&orders(&effects)[..],
        [Command::Prompt { text, files, .. }] if **text == *"Go on" && files.len() == 1));
    assert_eq!(select::draft(&pair.model, FLAKY), "At the desk");
    // The answer was lost.
    let (came, effects) = pair.acts_as(900, true, act);
    assert_eq!((came, orders(&effects).len()), (Ok(None), 0));
    let conversation = &pair.model.threads[&FLAKY].conversation;
    let said = conversation.iter().filter(|(_, of)| of.kind.is_users());
    assert_eq!(said.count(), 62);

    // To one that waits for an answer it is none.
    assert!(orders(&pair.done(send(LIMITS, "Error at once"))).is_empty());
    assert_eq!(pair.model.threads[&LIMITS].queue.len(), 1);
    assert_eq!(pair.model.threads[&LIMITS].status, Status::AwaitsAnswer);

    // Into the turn that runs, or after it, as the user has it.
    assert!(matches!(
        orders(&pair.done(send(LOGIN, "Look"))[..])[..],
        [Command::Steer { .. }]
    ));
    pair.model.settings.sending = Sending::Queue;
    pair.done(send(LOGIN, "Then this"));
    let of = &pair.model.threads[&LOGIN];
    let (steered, queued) = (of.steered[0].message.id, of.queue[0].id);
    let thread = LOGIN.0;
    pair.tells();
    let there = pair.phone.thread(LOGIN).unwrap();
    assert_eq!(
        (there.steered[0].number, there.queue[0].number),
        (steered, queued)
    );
    let message = steered;
    let back = pair.done(Act::TakeBack { thread, message });
    assert!(matches!(orders(&back)[..], [Command::TakeBack(_)]));
    let message = queued;
    let steers = pair.done(Act::SteerQueued { thread, message });
    assert!(matches!(orders(&steers)[..], [Command::Steer { .. }]));
    // It went out while the phone had no network.
    assert!(pair.acts(Act::Unqueue { thread, message }).0.is_err());

    for (thread, text) in [
        (FLAKY, " "),
        (FLAKY, "/new"),
        (FLAKY, "/move x"),
        (ThreadId(99), "a"),
    ] {
        let (came, effects) = pair.acts(send(thread, text));
        assert!(came.is_err() && orders(&effects).is_empty(), "{text}");
    }
}

#[test]
fn what_an_agent_asks_is_answered_once_and_not_by_who_saw_an_earlier_run() {
    let mut pair = Pair::new();
    pair.says(LOGIN, [approval(3)]);
    let decide = |request, decision| Act::Decide {
        thread: LOGIN.0,
        request,
        decision,
    };
    let (came, effects) = pair.acts_as(901, false, decide(3, Decision::AllowOnce));
    assert_eq!(
        came,
        Err("618code was started anew since. Look again.".into())
    );
    assert!(orders(&effects).is_empty());
    assert_eq!(pair.model.threads[&LOGIN].status, Status::AwaitsApproval);
    let other = pair.acts_as(902, true, decide(4, Decision::AllowOnce));
    assert!(other.0.is_err());
    let (came, effects) = pair.acts_as(903, true, decide(3, Decision::Deny));
    assert_eq!(came, Ok(None));
    assert!(matches!(orders(&effects)[..], [Command::Decide { .. }]));
    let (came, effects) = pair.acts_as(904, true, decide(3, Decision::AllowOnce));
    assert!(came.is_err() && orders(&effects).is_empty());

    pair.says(
        LOGIN,
        [Event::QuestionAsked(Question {
            request: RequestId(9),
            text: "Which?".into(),
            choices: Vec::new(),
            many: false,
        })],
    );
    let reply = |request| Act::Reply {
        thread: LOGIN.0,
        request,
        text: "This".into(),
    };
    assert!(pair.acts(reply(3)).0.is_err());
    let effects = pair.done(reply(9));
    assert!(matches!(orders(&effects)[..], [Command::Reply { .. }]));
}

#[test]
fn a_thread_that_begins_on_a_phone_has_no_tab_and_stays() {
    let mut pair = Pair::new();
    let layout = format!("{:?}", pair.model.layout());
    let start = |project, text: &str| Act::Start {
        project,
        setup: Setup {
            effort: Effort::High,
            ..setup()
        },
        text: text.into(),
        files: Vec::new(),
    };
    let (came, effects) = pair.acts(start(2, "Tidy up"));
    let id = ThreadId(came.unwrap().expect("it has a number"));
    let [Command::Prompt { text, setup, .. }] = orders(&effects)[..] else {
        panic!("it begins");
    };
    assert_eq!((&**text, setup.effort), ("Tidy up", Effort::High));
    assert!(setup.folder.ends_with("lattice"));
    assert_eq!(format!("{:?}", pair.model.layout()), layout);
    pair.tells();
    assert_eq!(pair.phone.thread(id).unwrap().title, "Tidy up");

    // Refused at a limit it waits, and is there as another tab closes.
    let refused = [Event::NotTaken, Event::LimitReached { spent: None }];
    pair.says(id, refused);
    let tab = Kind::Thread(LOGIN);
    let close = super::super::windows::Message::Tabs(
        WindowId::MAIN,
        super::super::tabs::Message::Close(tab),
    );
    pair.sends(ModelMessage::Windows(close));
    assert_eq!(pair.model.threads[&id].queue.len(), 1);

    let threads = pair.model.threads.len();
    assert!(pair.acts(start(99, "Tidy up")).0.is_err());
    assert!(pair.acts(start(2, "/model opus")).0.is_err());
    assert_eq!(pair.model.threads.len(), threads);
}

#[test]
fn a_setup_changes_what_differs_and_never_the_agent_of_a_thread_that_began() {
    let mut pair = Pair::new();
    pair.looks(None, true);
    let mut pi = pair.model.settings.profiles[0].clone();
    pi.id = super::super::settings::ProfileId(7);
    pi.give_to(Agent::Pi);
    pair.model.settings.profiles.push(pi);
    pair.model.threads.get_mut(&FLAKY).unwrap().session = Some("kept".into());
    let set = |setup| Act::SetUp {
        thread: FLAKY.0,
        setup,
    };
    let wanted = Setup {
        model: "google/flash".into(),
        effort: Effort::High,
        permission: Permission::Full,
        limits: Limits {
            warn: None,
            stop: Some(2.0),
        },
        profile: 1,
        ..setup()
    };
    pair.done(set(wanted.clone()));
    pair.tells();
    assert_eq!(pair.phone.thread(FLAKY).unwrap().setup, wanted);
    let other = Setup {
        profile: 7,
        agent: Agent::Pi,
        permission: Permission::Full,
        ..setup()
    };
    let (came, _) = pair.acts(set(other.clone()));
    assert!(came.unwrap_err().contains("stays with it"));
    pair.tells();
    assert_eq!(pair.phone.thread(FLAKY).unwrap().setup, wanted);
    // No agent has the conversation of one whose first message was not taken.
    pair.model.threads.get_mut(&FLAKY).unwrap().session = None;
    pair.done(set(other.clone()));
    pair.tells();
    assert_eq!(pair.phone.thread(FLAKY).unwrap().setup, other);
}

#[test]
fn what_is_put_away_from_a_phone_is_so_at_the_desk() {
    let mut pair = Pair::new();
    let thread = FLAKY.0;
    let is = |pair: &Pair| {
        let of = &pair.model.threads[&FLAKY];
        (of.aside, of.archived, of.muted)
    };
    pair.done(Act::Settle { thread });
    assert_eq!(is(&pair), (Some(Aside::Settled), false, false));
    let until = EPOCH + 5_000;
    pair.done(Act::Snooze { thread, until });
    assert_eq!(is(&pair).0, Some(Aside::Snoozed(until)));
    pair.done(Act::BringBack { thread });
    let muted = true;
    pair.done(Act::Mute { thread, muted });
    pair.done(Act::Archive { thread });
    assert_eq!(is(&pair), (None, true, true));
    pair.done(Act::Archive { thread });
    assert!(pair.acts(send(FLAKY, "Go on")).0.is_err());
    pair.done(Act::BringBack { thread });
    assert_eq!(is(&pair), (None, false, true));
    let stopped = pair.done(Act::Stop { thread: LOGIN.0 });
    assert!(matches!(orders(&stopped)[..], [Command::Stop]));

    pair.says(FLAKY, [Event::LimitNear]);
    pair.done(Act::PutLimitAway { thread });
    pair.tells();
    assert_eq!(pair.phone.thread(FLAKY).unwrap().limit, None);
}

#[test]
fn a_phone_hears_of_every_kind_and_of_its_end_but_not_of_what_is_before_the_user() {
    let mut pair = Pair::new();
    pair.model.settings.alerts.finished = false;
    pair.model.settings.alerts.needs_you = false;
    let kind = |news: &[News]| {
        let [News { thread, notice }] = news else {
            panic!("one is told: {news:?}");
        };
        (*thread, notice.as_ref().map(|of| of.kind))
    };
    pair.says(LOGIN, [approval(1)]);
    let news = pair.news_after(1_000);
    assert_eq!(kind(&news), (1, Some(NewsKind::NeedsYou)));
    assert_eq!(
        news[0].notice.as_ref().unwrap().says,
        "Wants to run make\nBuilds it."
    );
    let answered = pair.thread(ThreadMessage::Decided {
        thread: LOGIN,
        request: RequestId(1),
        decision: Decision::AllowOnce,
    });
    assert_eq!(kind(&news_in(&answered)), (1, None));
    pair.says(LOGIN, [text("Done."), finished()]);
    assert_eq!(kind(&pair.news_after(3_000)), (1, Some(NewsKind::Finished)));

    // They look at it on the phone: it is over, and what ends there is seen.
    let phone = KEY;
    let looks = Message::Looks {
        phone,
        at: Some(LOGIN),
        in_front: true,
    };
    assert_eq!(kind(&news_in(&pair.does(looks))), (1, None));
    pair.done(send(LOGIN, "Go on"));
    let ended = pair.says(LOGIN, [text("Done."), finished()]);
    assert!(news_in(&ended).is_empty() && pair.news_after(5_000).is_empty());
    assert_eq!(pair.model.threads[&LOGIN].status, Status::Idle);

    // One that is away hears of it as it comes, if that is still so.
    pair.does(Message::Left(KEY, EPOCH));
    pair.says(
        OPUS,
        [
            Event::Withdrawn(RequestId(2_003)),
            text("Done."),
            finished(),
        ],
    );
    pair.says(ThreadId(6), [approval(5)]);
    assert!(pair.news_after(5_000).is_empty());
    pair.thread(ThreadMessage::Stopped(ThreadId(6)));
    pair.telling.left(KEY);
    let mut news = news_in(&pair.comes());
    news.sort_by_key(|news| news.thread);
    let kinds: Vec<_> = news
        .iter()
        .map(|of| kind(std::slice::from_ref(of)))
        .collect();
    assert_eq!(kinds, [(2, Some(NewsKind::Finished)), (6, None)]);
}

#[test]
fn a_phone_that_was_removed_is_told_nothing_and_does_nothing() {
    let mut pair = Pair::new();
    pair.opens(LOGIN, None);
    pair.does(Message::Removed(KEY));
    pair.telling.left(KEY);
    pair.says(LOGIN, [text("One"), approval(1)]);
    assert!(pair.tells().is_empty());
    assert!(pair.news_after(2_000).is_empty());
    let act = send(FLAKY, "Go on");
    let effects = pair.does(Message::Did {
        phone: KEY,
        number: 5,
        of_this_run: true,
        act,
    });
    assert!(effects.is_empty());
    assert!(!may_come(&pair.model).any);
}

#[test]
fn what_a_phone_did_before_it_was_removed_is_not_done_again_once_it_is_paired_again() {
    let mut pair = Pair::new();
    let phone = pair.model.phones.paired[0].clone();
    let did = || Message::Did {
        phone: KEY,
        number: 5,
        of_this_run: true,
        act: send(FLAKY, "Go on"),
    };
    // The answer was lost, so the phone tells it once more.
    assert!(pair.does(did()).len() > 1);
    pair.does(Message::Removed(KEY));
    pair.does(Message::Paired(phone));
    let again = pair.does(did());
    assert!(
        matches!(
            again[..],
            [Effect::Phones(Order::Answer {
                number: 5,
                came: Ok(None),
                ..
            })]
        ),
        "{again:?}"
    );
}

#[test]
fn a_code_holds_ten_minutes_is_followed_by_another_and_ends_as_nobody_looks() {
    let mut pair = Pair::new();
    pair.does(Message::Removed(KEY));
    // It says who came in until that was seen.
    pair.does(Message::CodeWanted(true));
    assert!(matches!(pair.model.phones.code, Shown::Taken(_)));
    pair.does(Message::CodeWanted(false));
    pair.does(Message::CodeWanted(true));
    let first = may_come(&pair.model);
    assert!(first.any && first.code.is_some());
    pair.does(Message::CodeShown("code".into()));
    let until = pair.now + CODE_HOLDS;
    let text = "code".into();
    assert_eq!(pair.model.phones.code, Shown::Code { text, until });
    // Where the computer is found changed: it is the same code still.
    pair.now += 1_000;
    pair.does(Message::CodeShown("code 2".into()));
    assert!(!code_is_over(&pair.model, until - 1));
    assert!(code_is_over(&pair.model, until));
    pair.now = until;
    pair.does(Message::CodeOver);
    assert_eq!(pair.model.phones.code, Shown::Waiting);
    assert_ne!(may_come(&pair.model).code, first.code);
    pair.does(Message::CodeWanted(false));
    assert!(!may_come(&pair.model).any);

    // The command's holds though nobody looks, and then ends.
    pair.does(Message::CodeAsked);
    pair.does(Message::CodeWanted(true));
    pair.does(Message::CodeWanted(false));
    assert!(may_come(&pair.model).any);
    pair.now += CODE_HOLDS;
    pair.does(Message::CodeOver);
    assert_eq!(may_come(&pair.model), MayCome::default());
}
