//! What the user is told of the threads, and what not.

use super::*;
use crate::agent::{Limits, News as SubagentNews, Report};
use crate::model::aside::{self, Message as AsideMessage};
use crate::model::background::Message as BackgroundMessage;
use crate::model::capri::Message as CapriMessage;
use crate::model::news::{Message as NewsMessage, Order};
use crate::model::settings::{Alerts, Message as SettingsMessage};
use crate::model::voice::{Message as VoiceMessage, News as Heard, Order as VoiceOrder};

/// Long after whatever began before.
const LATER: Millis = 100_000;

/// The test world, with its clock.
struct World {
    model: Model,
    now: Millis,
    /// When it asked to be looked at again.
    wakes: Vec<Millis>,
}

impl World {
    fn new() -> Self {
        Self {
            model: model(),
            now: LATER,
            wakes: Vec::new(),
        }
    }

    /// The same, with all kinds shown.
    fn all_shown() -> Self {
        let mut world = Self::new();
        world.model.settings.alerts.finished = true;
        world
    }

    fn send(&mut self, message: Message) -> (Vec<String>, Vec<Effect>) {
        let effects = update(&mut self.model, self.now, message).effects;
        let mut told = Vec::new();
        for effect in &effects {
            match effect {
                Effect::News(Order::LookAfter(wait)) => self.wakes.push(self.now + wait),
                Effect::News(Order::Show(notice)) => {
                    told.push(format!("{}: {}", notice.title, notice.says));
                }
                Effect::News(Order::Close(thread)) => told.push(format!("close {}", thread.0)),
                Effect::News(order) => told.push(format!("{order:?}")),
                _ => {}
            }
        }
        (told, effects)
    }

    fn does(&mut self, message: Message) -> Vec<String> {
        self.send(message).0
    }

    fn says(&mut self, thread: ThreadId, events: impl IntoIterator<Item = Event>) -> Vec<String> {
        let at = self.now;
        let report = |event| Report { thread, at, event };
        self.does(Message::Agents(events.into_iter().map(report).collect()))
    }

    /// What is told as the time goes on until `wait` is over, called only
    /// when it asked for that.
    fn after(&mut self, wait: Millis) -> Vec<String> {
        let until = self.now + wait;
        let mut told = Vec::new();
        while let Some(at) = self.wakes.iter().copied().filter(|at| *at <= until).min() {
            self.wakes.retain(|of| *of != at);
            self.now = at;
            told.extend(self.does(Message::News(NewsMessage::Due)));
        }
        self.now = until;
        told
    }

    fn mutes(&mut self, thread: ThreadId, muted: bool) -> Vec<String> {
        self.does(Message::Threads(ThreadMessage::Muted(thread, muted)))
    }

    fn windows(&mut self, message: WindowMessage) -> Vec<String> {
        self.does(Message::Windows(message))
    }

    /// The user is at another app.
    fn is_left(&mut self) {
        self.windows(WindowMessage::Blurred(MAIN));
    }

    fn decide(&mut self, thread: ThreadId, request: u32) -> Vec<String> {
        self.does(Message::Threads(ThreadMessage::Decided {
            thread,
            request: RequestId(request),
            decision: Decision::AllowOnce,
        }))
    }
}

fn ended(outcome: TurnOutcome) -> [Event; 1] {
    [Event::TurnEnded(outcome)]
}

/// The agent answers, and is done.
fn finished() -> [Event; 2] {
    let [end] = ended(TurnOutcome::Finished);
    [Event::TextChunk("Done.".into()), end]
}

fn question(request: u32, text: &'static str) -> Event {
    Event::QuestionAsked(Question {
        request: RequestId(request),
        text: text.into(),
        choices: Vec::new(),
        many: false,
    })
}

const NEEDS: &str = "Sound(NeedsYou)";
const DONE: &str = "Sound(Finished)";

#[test]
fn each_kind_is_told_once_with_what_it_is_about() {
    let mut world = World::all_shown();
    // Nothing that was so as it began.
    assert!(world.after(60_000).is_empty());

    assert!(world.says(LOGIN, [approval(1)]).is_empty());
    let makes = "Fix login \u{b7} harbor: Wants to run make\nBuilds it.";
    assert_eq!(world.after(500), [makes, NEEDS]);
    assert!(world.after(60_000).is_empty());
    assert_eq!(world.decide(LOGIN, 1), ["close 1"]);

    world.now += 60_000;
    world.says(LOGIN, [question(2, "Which one?\nThis or that?")]);
    let asks = "Fix login \u{b7} harbor: Which one? This or that?";
    assert_eq!(world.after(500), [asks, NEEDS]);
    world.does(Message::Threads(ThreadMessage::Replied {
        thread: LOGIN,
        request: RequestId(2),
        text: "This".into(),
    }));

    world.now += 60_000;
    let said = Event::TextChunk("It is **fixed**.".into());
    world.says(
        LOGIN,
        [said].into_iter().chain(ended(TurnOutcome::Finished)),
    );
    let done = "Fix login \u{b7} harbor: Finished\nIt is fixed.";
    assert_eq!(world.after(2_000), [done, DONE]);

    world.now += 60_000;
    say(&mut world.model, LOGIN, "Go on");
    world.says(LOGIN, ended(TurnOutcome::Failed("Overloaded".into())));
    let failed = "Fix login \u{b7} harbor: Failed: Overloaded";
    assert_eq!(world.after(2_000), [failed, "Sound(Failed)"]);
    assert!(world.after(60_000).is_empty());
}

#[test]
fn what_is_asked_is_cut_at_a_word_and_has_no_lines() {
    let mut world = World::new();
    let long = Tool::Command {
        line: format!("echo one\n{}", "word ".repeat(200)).into(),
    };
    let Event::ApprovalAsked(mut asked) = approval(1) else {
        unreachable!();
    };
    asked.tool = long;
    asked.reason = SharedString::default();
    world.says(LOGIN, [Event::ApprovalAsked(asked)]);
    let told = world.after(500);
    let says = told[0].split_once(": ").unwrap().1;
    assert!(says.starts_with("Wants to run echo one word word"));
    assert!(says.ends_with("word\u{2026}") && says.chars().count() <= 201);
}

#[test]
fn a_turn_the_user_stopped_or_that_goes_on_is_no_news() {
    let mut world = World::all_shown();
    world.says(LOGIN, [approval(1)]);
    world.does(Message::Threads(ThreadMessage::Stopped(LOGIN)));
    assert!(world.after(60_000).is_empty());

    world.model.settings.sending = crate::model::settings::Sending::Queue;
    // A message waits for the end of the turn.
    say(&mut world.model, LOGIN, "Go on");
    say(&mut world.model, LOGIN, "And then this");
    world.says(LOGIN, finished());
    assert!(world.after(60_000).is_empty());
    // It is begun again by its agent, a moment later.
    world.says(LOGIN, finished());
    world.after(500);
    world.says(LOGIN, [Event::Woke]);
    assert!(world.after(60_000).is_empty());
    world.says(LOGIN, finished());
    assert_eq!(world.after(2_000).len(), 2);

    // What the agent did itself was just typed.
    world.now += 60_000;
    say(&mut world.model, LOGIN, "/context");
    let printed = Event::Printed("12% used".into());
    world.says(
        LOGIN,
        [printed].into_iter().chain(ended(TurnOutcome::Finished)),
    );
    assert!(world.after(60_000).is_empty());
}

#[test]
fn a_thread_is_finished_once_its_subagents_are_and_their_result_is_taken_in() {
    let mut world = World::new();
    let reader = |news| Event::Subagent {
        name: "Reader".into(),
        news,
    };
    let done = || SubagentNews::Did(Box::new(Event::TurnEnded(TurnOutcome::Finished)));
    world.says(LOGIN, [reader(SubagentNews::Began)]);
    world.says(LOGIN, finished());
    assert!(world.after(60_000).is_empty());
    // It ends, which is not told, and the thread's agent hears of it.
    world.says(LOGIN, [reader(done())]);
    assert!(world.after(1_000).is_empty());
    world.says(LOGIN, [Event::Woke]);
    assert!(world.after(60_000).is_empty());
    world.says(LOGIN, finished());
    assert_eq!(world.after(2_000), [DONE]);

    // Nor is one that ends without being heard of forgotten.
    world.now += 60_000;
    world.says(LOGIN, [Event::Woke, reader(SubagentNews::Began)]);
    world.says(LOGIN, finished());
    world.says(LOGIN, [reader(done())]);
    assert_eq!(world.after(5_000), [DONE]);
}

#[test]
fn several_at_once_are_one_sound_and_the_most_urgent() {
    let mut world = World::new();
    world.says(ThreadId(6), finished());
    world.says(LOGIN, [approval(1), approval(2)]);
    world.says(ThreadId(9), ended(TurnOutcome::Failed("Overloaded".into())));
    let told = world.after(5_000);
    let sounds: Vec<_> = told.iter().filter(|of| of.starts_with("Sound")).collect();
    assert_eq!(sounds, [NEEDS]);
    // A notification each: the two approvals are one thread's.
    assert_eq!(told.len(), 3);

    // One that is more urgent is heard all the same.
    world.now += 60_000;
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, finished());
    assert_eq!(world.after(1_000), [DONE]);
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, [approval(3)]);
    assert_eq!(world.after(500)[1..], [NEEDS]);
}

#[test]
fn the_same_approval_is_told_once_and_the_next_of_a_form_only_if_it_stays_open() {
    let mut world = World::new();
    world.says(LOGIN, [approval(1), approval(2)]);
    assert_eq!(world.after(500).len(), 2);
    // The first one still waits, as it did.
    assert_eq!(world.decide(LOGIN, 2), ["close 1"]);
    assert!(world.after(60_000).is_empty());
    world.decide(LOGIN, 1);
    // It was behind the one that was answered.
    world.now += 5;
    world.says(LOGIN, [approval(3)]);
    assert!(world.after(9_000).is_empty());
    world.decide(LOGIN, 3);
    // This one the agent came upon.
    world.now += 800;
    world.says(LOGIN, [approval(4)]);
    assert_eq!(world.after(500).len(), 2);
    // Taken back, and asked anew: nobody answered.
    let anew = [Event::Withdrawn(RequestId(4)), approval(5)];
    assert_eq!(world.says(LOGIN, anew), ["close 1"]);
    assert_eq!(world.after(500).len(), 1);
}

#[test]
fn a_muted_thread_is_not_told_of_and_shows_its_state() {
    let mut world = World::all_shown();
    world.mutes(LOGIN, true);
    world.says(LOGIN, [approval(1)]);
    assert!(world.after(60_000).is_empty());
    assert!(world.model.threads[&LOGIN].status.awaits_user());
    // It is no news either as it may be told of again.
    world.mutes(LOGIN, false);
    assert!(world.after(60_000).is_empty());
    world.says(LOGIN, finished());
    assert_eq!(world.after(2_000).len(), 2);
    assert_eq!(world.mutes(LOGIN, true), ["close 1"]);

    let kept = world.model.work(0);
    let model = Model::new(Settings::default(), &kept, 0, None);
    let muted = |id| model.threads[&id].muted;
    assert!(muted(LOGIN) && !muted(OPUS));
}

#[test]
fn a_notification_goes_as_its_thread_is_looked_at_and_not_from_under_the_user() {
    let mut world = World::new();
    // The one in front is told of like any other, and stays as they leave.
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(500).len(), 2);
    world.is_left();
    assert!(world.after(60_000).is_empty());
    assert_eq!(world.windows(WindowMessage::Focused(MAIN)), ["close 1"]);

    world.says(RESTING, []);
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, [approval(2)]);
    world.after(500);
    let front = WindowMessage::Show(MAIN, tab(RESTING));
    assert_eq!(world.windows(front), ["close 8"]);
}

#[test]
fn a_press_opens_the_thread_and_has_a_closed_window_back() {
    let mut world = World::new();
    world.does(Message::Background(BackgroundMessage::Closing));
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, [approval(1)]);
    assert_eq!(world.after(500).len(), 2);
    let pressed = |id| Message::News(NewsMessage::Pressed(id));
    let (told, effects) = world.send(pressed(RESTING));
    assert_eq!(told, ["close 8"]);
    assert!(effects.contains(&Effect::FocusWindow(MAIN)));
    assert!(!world.model.background.away);
    assert_eq!(select::focused(&world.model, MAIN), Some(tab(RESTING)));

    // In a window of its own that one is in front, though the main one
    // has the keyboard only a moment before.
    world.windows(WindowMessage::Moved(tab(RESTING), None));
    let own = world.model.windows.window_of(tab(RESTING)).unwrap();
    world.windows(WindowMessage::Focused(own));
    let (_, effects) = world.send(pressed(RESTING));
    assert!(effects.contains(&Effect::FocusWindow(own)));
    // One that is gone by now: the app is there at least.
    let (_, effects) = world.send(pressed(ThreadId(99)));
    assert!(effects.contains(&Effect::FocusWindow(MAIN)));
}

#[test]
fn each_switch_turns_off_its_own() {
    let shown = |alerts: Alerts| {
        let mut world = World::new();
        world.model.settings.alerts = alerts;
        world.says(LOGIN, [approval(1)]);
        let mut told = world.after(5_000);
        world.says(LOGIN, ended(TurnOutcome::Failed("Overloaded".into())));
        told.extend(world.after(5_000));
        say(&mut world.model, LOGIN, "Go on");
        world.says(LOGIN, finished());
        told.extend(world.after(5_000));
        let has = |what: &str| told.iter().any(|of| of.contains(what));
        [
            has("Wants to"),
            has("Overloaded"),
            has("harbor: Finished"),
            has(NEEDS) && has("Sound(Failed)"),
            has(DONE),
        ]
    };
    assert_eq!(shown(Alerts::default()), [true, true, false, true, true]);
    let switches: [fn(&mut Alerts) -> &mut bool; 5] = [
        |of| &mut of.needs_you,
        |of| &mut of.failed,
        |of| &mut of.finished,
        |of| &mut of.needs_you_sound,
        |of| &mut of.finished_sound,
    ];
    for (at, switch) in switches.into_iter().enumerate() {
        let mut alerts = Alerts {
            finished: true,
            ..Alerts::default()
        };
        *switch(&mut alerts) = false;
        let mut others = [true; 5];
        others[at] = false;
        assert_eq!(shown(alerts), others);
    }
}

#[test]
fn a_sound_waits_for_capri_and_the_microphone_and_goes_as_one_opens() {
    let mut world = World::new();
    world.model.settings.capri.on = true;
    let starts = |effects: &[Effect]| {
        effects.iter().find_map(|effect| match effect {
            Effect::Voice(VoiceOrder::Start(number, _)) => Some(*number),
            _ => None,
        })
    };
    let heard = |number, news| Message::Voice(VoiceMessage::Heard(vec![(number, news)]));
    let silence = || Heard::Ended {
        words: String::new(),
        error: None,
    };

    // It sounds, and she is asked something right then.
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(300).len(), 2);
    world.now += 100;
    let (told, effects) = world.send(Message::Capri(CapriMessage::Pressed));
    assert_eq!(told, ["Quiet"]);
    let number = starts(&effects).unwrap();
    world.does(heard(number, Heard::Recording));

    // While she listens and speaks it is shown and not heard.
    world.now += 10_000;
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, [approval(2)]);
    assert_eq!(world.after(1_000).len(), 1);
    world.does(Message::Capri(CapriMessage::Pressed));
    assert!(world.does(heard(number, silence())).is_empty());
    let speech = 1;
    let over = Message::Capri(CapriMessage::Spoken(speech, Ok(())));
    assert_eq!(world.does(over), [NEEDS]);
    assert!(world.after(60_000).is_empty());

    // The same with a thread's, until its words are there. What was looked
    // at meanwhile is not heard any more.
    for looks in [false, true] {
        world.now += 10_000;
        let (_, effects) = world.send(Message::Voice(VoiceMessage::Pressed(LOGIN)));
        let number = starts(&effects).unwrap();
        world.does(heard(number, Heard::Recording));
        world.decide(RESTING, if looks { 3 } else { 2 });
        world.now += 1_000;
        world.says(RESTING, [approval(if looks { 4 } else { 3 })]);
        assert_eq!(world.after(1_000).len(), 1);
        if looks {
            world.windows(WindowMessage::Show(MAIN, tab(RESTING)));
        }
        let told = world.does(heard(number, silence()));
        assert_eq!(told.contains(&NEEDS.to_owned()), !looks);
    }
}

#[test]
fn a_past_that_is_read_is_no_news() {
    let mut world = World::all_shown();
    let resting = world.model.threads.get_mut(&RESTING).unwrap();
    resting.known = Known::Reading;
    let failed = Event::TurnEnded(TurnOutcome::Failed("Overloaded".into()));
    let past = [Event::TurnEnded(TurnOutcome::Finished), failed];
    let past = past.map(|event| Past::Event { at: -1, event }).into();
    world.says(RESTING, [Event::Remembered(Ok(past))]);
    assert!(world.after(60_000).is_empty());
}

#[test]
fn a_sound_that_is_turned_off_while_it_waits_is_not_made() {
    let mut world = World::new();
    world.does(Message::Voice(VoiceMessage::Pressed(LOGIN)));
    world.says(OPUS, finished());
    assert!(world.after(5_000).is_empty());
    let alerts = Alerts {
        finished_sound: false,
        ..Alerts::default()
    };
    world.does(Message::Settings(SettingsMessage::AlertsChosen(alerts)));
    let discarded = Message::Voice(VoiceMessage::Discarded(LOGIN));
    assert!(world.does(discarded).is_empty());
}

#[test]
fn a_thread_out_of_the_way_is_told_of_as_it_comes_back_by_itself() {
    let snooze = |world: &mut World| {
        let seen = aside::seen(&world.model, LOGIN);
        let until = 1_000_000_000;
        world.does(Message::Aside(AsideMessage::Snoozed(LOGIN, until, seen)))
    };
    let over = || Message::Aside(AsideMessage::Due(2_000_000_000));
    // What it finished waits, and what it needs brings it back.
    let mut world = World::new();
    snooze(&mut world);
    world.says(LOGIN, finished());
    assert!(world.after(60_000).is_empty());
    assert_eq!(world.does(over()), [DONE]);

    let mut world = World::new();
    snooze(&mut world);
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(500).len(), 2);
    // Put away as it waits, it does so again once it is back.
    assert_eq!(snooze(&mut world), ["close 1"]);
    assert!(world.after(60_000).is_empty());
    assert_eq!(world.does(over()).len(), 2);

    // Brought back by hand, the user knows.
    let mut world = World::new();
    snooze(&mut world);
    world.says(LOGIN, finished());
    world.after(60_000);
    let back = Message::Aside(AsideMessage::BroughtBack(LOGIN));
    assert!(world.does(back).is_empty());
    assert!(world.after(60_000).is_empty());
}

#[test]
fn one_right_behind_an_answer_is_told_if_it_stays_open_and_is_not_looked_at() {
    for looks in [false, true] {
        let mut world = World::new();
        world.says(LOGIN, [approval(1)]);
        world.after(500);
        world.decide(LOGIN, 1);
        world.now += 60;
        world.says(LOGIN, [approval(2)]);
        world.is_left();
        assert!(world.after(9_000).is_empty());
        if looks {
            world.windows(WindowMessage::Focused(MAIN));
        }
        assert_eq!(world.after(60_000).is_empty(), looks);
    }
}

#[test]
fn a_press_on_one_leaves_the_other_that_nobody_saw() {
    let mut world = World::new();
    world.is_left();
    world.windows(WindowMessage::Focused(MAIN));
    world.is_left();
    // It was in front before they left, and not as it was told.
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(5_000).len(), 2);
    say(&mut world.model, RESTING, "Go on");
    world.says(RESTING, [approval(2)]);
    assert_eq!(world.after(5_000).len(), 2);
    let pressed = Message::News(NewsMessage::Pressed(RESTING));
    assert_eq!(world.does(pressed), ["close 8"]);
    assert!(world.windows(WindowMessage::Focused(MAIN)).is_empty());
    let front = WindowMessage::Show(MAIN, tab(LOGIN));
    assert_eq!(world.windows(front), ["close 1"]);
}

#[test]
fn another_window_leaves_what_was_told_since_the_first_was_left() {
    let mut world = World::new();
    world.windows(WindowMessage::Show(MAIN, tab(RESTING)));
    world.windows(WindowMessage::Moved(tab(RESTING), None));
    let own = world.model.windows.window_of(tab(RESTING)).unwrap();
    world.windows(WindowMessage::Focused(own));
    world.windows(WindowMessage::Focused(MAIN));
    world.windows(WindowMessage::Show(MAIN, tab(LOGIN)));
    world.is_left();
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(5_000).len(), 2);
    assert!(world.windows(WindowMessage::Focused(own)).is_empty());
}

#[test]
fn one_that_is_withdrawn_has_the_one_before_it_told() {
    // Before it was told, and after.
    for wait in [100, 5_000] {
        let mut world = World::new();
        let Event::ApprovalAsked(mut first) = approval(1) else {
            unreachable!();
        };
        first.tool = command("make clean");
        world.says(LOGIN, [Event::ApprovalAsked(first), approval(2)]);
        world.after(wait);
        world.says(LOGIN, [Event::Withdrawn(RequestId(2))]);
        let told = world.after(60_000);
        assert!(told[0].contains("Wants to run make clean"), "{told:?}");
        assert_eq!(told.len(), 2);
    }
}

#[test]
fn a_command_that_says_nothing_is_not_finished() {
    let mut world = World::all_shown();
    say(&mut world.model, RESTING, "/plan");
    world.says(RESTING, ended(TurnOutcome::Finished));
    assert!(world.after(60_000).is_empty());
}

#[test]
fn a_word_that_is_most_of_a_line_is_cut_and_not_left_out() {
    let mut world = World::new();
    let Event::ApprovalAsked(mut asked) = approval(1) else {
        unreachable!();
    };
    let line = format!("/opt/{}/run.sh", "a".repeat(230));
    asked.tool = Tool::Command { line: line.into() };
    asked.reason = SharedString::default();
    world.says(LOGIN, [Event::ApprovalAsked(asked)]);
    let told = world.after(500);
    assert!(told[0].contains("Wants to run /opt/aaa") && told[0].ends_with("a\u{2026}"));

    let ask = "\u{6d88}\u{3057}\u{3066}\u{3082}\u{3044}\u{3044}".repeat(40);
    let asked = Question {
        request: RequestId(2),
        text: format!("Q: {ask}").into(),
        choices: Vec::new(),
        many: false,
    };
    world.now += 5_000;
    world.says(LOGIN, [Event::QuestionAsked(asked)]);
    let told = world.after(500);
    let says = told[0].split_once("harbor: ").unwrap().1;
    assert_eq!(says.chars().count(), 201);
}

#[test]
fn a_sound_that_one_needs_the_user_is_put_off_and_not_lost() {
    let mut world = World::new();
    world.model.settings.alerts.needs_you = false;
    say(&mut world.model, RESTING, "Go on");
    world.says(LOGIN, [approval(1)]);
    assert_eq!(world.after(2_000), [NEEDS]);
    world.says(RESTING, [approval(2)]);
    assert!(world.after(1_000).is_empty());
    assert_eq!(world.after(60_000), [NEEDS]);
}

#[test]
fn a_sound_that_was_cut_is_made_afterwards_and_one_that_was_heard_is_not() {
    for heard in [false, true] {
        let mut world = World::new();
        world.says(LOGIN, [approval(1)]);
        assert_eq!(world.after(300).len(), 2);
        world.now += if heard { 1_000 } else { 100 };
        let press = Message::Voice(VoiceMessage::Pressed(LOGIN));
        assert_eq!(world.does(press), ["Quiet"]);
        let told = world.does(Message::Voice(VoiceMessage::Discarded(LOGIN)));
        assert_eq!(told.contains(&NEEDS.to_owned()), !heard);
        assert!(world.after(60_000).is_empty());
    }
}

const REACHED: Event = Event::LimitReached { spent: None };
const AT_LIMIT: [&str; 2] = [
    "Fix login \u{b7} harbor: Failed: Reached its spending limit",
    "Sound(Failed)",
];

impl World {
    fn may_cost(&mut self, thread: ThreadId, stop: f64) -> Vec<String> {
        let limits = Limits {
            warn: None,
            stop: Some(stop),
        };
        self.does(Message::Threads(ThreadMessage::LimitsChosen(
            thread, limits,
        )))
    }

    /// One whose thread may cost a dollar, and finished a turn, which was told.
    fn may_cost_a_dollar() -> Self {
        let mut world = Self::new();
        world.says(LOGIN, finished());
        world.may_cost(LOGIN, 1.0);
        world.does_a_turn();
        world
    }

    fn does_a_turn(&mut self) {
        say(&mut self.model, LOGIN, "Go on");
        self.says(LOGIN, finished());
        self.after(60_000);
    }
}

fn on_the_side(event: Event) -> Event {
    Event::Side(Box::new(event))
}

/// What a subagent came to has it wake, and nothing more is sent.
fn wakes_at_the_limit(world: &mut World) -> Vec<String> {
    let mut told = world.says(LOGIN, [Event::Woke]);
    let [stopped] = ended(TurnOutcome::Stopped);
    told.extend(world.says(LOGIN, [REACHED, stopped]));
    told
}

#[test]
fn each_way_to_come_to_the_limit_is_told_once() {
    let ways: [fn(&mut World); 5] = [
        |world| {
            say(&mut world.model, LOGIN, "Go on");
            let [stopped] = ended(TurnOutcome::Stopped);
            world.says(LOGIN, [REACHED, stopped]);
        },
        |world| {
            wakes_at_the_limit(world);
        },
        // The message is not taken.
        |world| {
            say(&mut world.model, LOGIN, "Go on");
            world.says(LOGIN, [Event::NotTaken, REACHED]);
        },
        |world| {
            world.says(LOGIN, [on_the_side(REACHED)]);
        },
        // Beside a turn, which comes to it as well.
        |world| {
            say(&mut world.model, LOGIN, "Go on");
            world.says(LOGIN, [on_the_side(REACHED)]);
            let [stopped] = ended(TurnOutcome::Stopped);
            world.says(LOGIN, [REACHED, stopped]);
        },
    ];
    for (at, way) in ways.into_iter().enumerate() {
        let mut world = World::may_cost_a_dollar();
        way(&mut world);
        assert_eq!(world.after(60_000), AT_LIMIT, "{at}");
        // It stays there, though its agent wakes once more.
        assert!(wakes_at_the_limit(&mut world).is_empty(), "{at}");
        assert!(world.after(60_000).is_empty(), "{at}");

        // It is no news to the next run of the app.
        let kept = world.model.work(0);
        let settings = world.model.settings.clone();
        let mut next = World::new();
        next.model = Model::new(settings, &kept, 0, None);
        assert!(next.says(LOGIN, [on_the_side(REACHED)]).is_empty());
        assert!(next.after(60_000).is_empty(), "{at}");

        // It may cost more, and comes to that as well.
        assert_eq!(world.may_cost(LOGIN, 2.0), ["close 1"], "{at}");
        world.does_a_turn();
        way(&mut world);
        assert_eq!(world.after(60_000), AT_LIMIT, "{at}");
    }
}

#[test]
fn a_turn_beside_which_the_limit_was_reached_is_told_as_that_and_not_as_finished() {
    let mut world = World::may_cost_a_dollar();
    say(&mut world.model, LOGIN, "Go on");
    world.says(LOGIN, [on_the_side(REACHED)]);
    assert!(world.after(60_000).is_empty(), "the turn goes on");
    world.says(LOGIN, finished());
    assert_eq!(world.after(60_000), AT_LIMIT);
}

#[test]
fn a_limit_that_is_raised_by_then_is_no_news() {
    // While the turn goes on, and before it was told.
    let mut world = World::may_cost_a_dollar();
    say(&mut world.model, LOGIN, "Go on");
    world.may_cost(LOGIN, 2.0);
    let [stopped] = ended(TurnOutcome::Stopped);
    world.says(LOGIN, [on_the_side(REACHED), REACHED, stopped]);
    assert!(world.after(60_000).is_empty());

    let mut world = World::may_cost_a_dollar();
    wakes_at_the_limit(&mut world);
    world.may_cost(LOGIN, 2.0);
    assert!(world.after(60_000).is_empty());
}

#[test]
fn a_limit_is_told_by_the_switches_of_what_failed_and_never_of_a_muted_thread() {
    let mut world = World::may_cost_a_dollar();
    world.model.settings.alerts.failed = false;
    wakes_at_the_limit(&mut world);
    assert_eq!(world.after(60_000), AT_LIMIT[1..]);

    let mut world = World::may_cost_a_dollar();
    world.mutes(LOGIN, true);
    wakes_at_the_limit(&mut world);
    assert!(world.after(60_000).is_empty());
    world.mutes(LOGIN, false);
    assert!(world.after(60_000).is_empty());

    // One that is settled is back for it.
    let mut world = World::may_cost_a_dollar();
    let seen = aside::seen(&world.model, LOGIN);
    world.does(Message::Aside(AsideMessage::Settled(LOGIN, seen)));
    wakes_at_the_limit(&mut world);
    assert_eq!(world.after(60_000), AT_LIMIT);
}

/// One of the app's next run, whose conversation is not read yet.
fn may_cost_a_dollar_again() -> World {
    let mut world = World::may_cost_a_dollar();
    world.says(LOGIN, [Event::SessionNamed("kept".into())]);
    let settings = world.model.settings.clone();
    let mut next = World::new();
    next.model = Model::new(settings, &world.model.work(0), 0, None);
    assert!(next.model.threads[&LOGIN].conversation.is_empty());
    next
}

#[test]
fn a_limit_is_told_at_once_where_the_thread_was_not_read_and_not_again_as_it_is() {
    let mut world = may_cost_a_dollar_again();
    world.does(Message::Threads(ThreadMessage::AskOnSide(LOGIN)));
    world.says(LOGIN, [on_the_side(REACHED)]);
    assert_eq!(world.after(60_000), AT_LIMIT);

    let pressed = Message::News(NewsMessage::Pressed(LOGIN));
    assert_eq!(world.does(pressed), ["close 1"]);
    let front = select::focused(&world.model, MAIN);
    assert_eq!(front, Some(tab(LOGIN)));
    world.does(Message::Threads(ThreadMessage::Shown(LOGIN)));
    let [end] = ended(TurnOutcome::Finished);
    let past = vec![
        Past::Prompt {
            at: -90,
            text: "Go".into(),
        },
        Past::Event {
            at: -80,
            event: end,
        },
    ];
    world.says(LOGIN, [Event::Remembered(Ok(past))]);
    assert!(!world.model.threads[&LOGIN].conversation.is_empty());
    assert!(world.after(60_000).is_empty());
}

#[test]
fn a_limit_is_told_where_the_past_of_the_thread_could_not_be_read() {
    let mut world = may_cost_a_dollar_again();
    world.does(Message::Threads(ThreadMessage::Shown(LOGIN)));
    world.says(LOGIN, [Event::Remembered(Err("It is not there.".into()))]);
    assert!(matches!(world.model.threads[&LOGIN].known, Known::Lost(_)));
    say(&mut world.model, LOGIN, "Go on");
    world.says(LOGIN, [Event::NotTaken, REACHED]);
    assert!(world.model.threads[&LOGIN].conversation.is_empty());
    assert_eq!(world.after(60_000), AT_LIMIT);
}

#[test]
fn a_turn_that_finished_at_the_limit_is_not_told_as_that_is_raised() {
    let mut world = World::may_cost_a_dollar();
    world.windows(WindowMessage::Show(MAIN, tab(RESTING)));
    say(&mut world.model, LOGIN, "Go on");
    world.says(LOGIN, [on_the_side(REACHED)]);
    world.says(LOGIN, finished());
    assert_eq!(world.after(60_000), AT_LIMIT);
    assert_eq!(world.may_cost(LOGIN, 2.0), ["close 1"]);
    assert!(world.after(60_000).is_empty());
}
