//! The computer and the phone in any order of events: a user at both, agents that
//! work meanwhile, a line that breaks with all that is on its way, and either app
//! started anew. As it gets quiet both show the same, and what the user wrote is
//! neither gone nor said twice.
//!
//! Each run is made of one number, which is told where it goes wrong: `SEED=7`
//! runs that one alone and tells all that happened in it, `SEEDS=5000` so many.

mod agents;
mod line;
mod user;

use std::collections::{BTreeSet, VecDeque};

use super::*;
use crate::agent::{
    ApprovalRequest, CallId, Command, Decision, Effort, Event, Limits, MadeRoom, Order as Ordered,
    Past, Permission, PlanStep, Question, Report, RequestId, SteerId, StepState, Tool, TurnOutcome,
};
use crate::agents::with_files;
use crate::model::aside::{self, Aside, Message as AsideMessage};
use crate::model::phones::{self, tells::Telling};
use crate::model::projects::{Message as ProjectMessage, ProjectId, Purpose};
use crate::model::saved::Work;
use crate::model::settings::Settings;
use crate::model::steering::Way as Sent;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::thread::Thread;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message as ModelMessage, update as update_model};
use crate::remote::pairing::Phone;

const KEY: Key = Key([7; 32]);
const MAIN: WindowId = WindowId::MAIN;
/// When it all begins, by the system's clock.
const BEGINS: Millis = 1_800_000_000_000;

/// Numbers that are the same each time for the same `seed`.
struct Dice(u64);

impl Dice {
    fn throw(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut of = self.0;
        of = (of ^ (of >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        of = (of ^ (of >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        of ^ (of >> 31)
    }

    fn below(&mut self, most: usize) -> usize {
        (self.throw() % most.max(1) as u64) as usize
    }

    fn one_in(&mut self, of: usize) -> bool {
        self.below(of) == 0
    }

    fn one_of<T: Copy>(&mut self, of: &[T]) -> Option<T> {
        let at = self.below(of.len());
        of.get(at).copied()
    }
}

/// The agent of a thread, with the file it keeps the conversation in.
#[derive(Default)]
struct Agent {
    /// By the system's clock.
    past: Vec<Past>,
    works: bool,
    steers: Vec<(SteerId, String)>,
    asks: Vec<RequestId>,
    runs: Option<(CallId, String)>,
    /// What it was asked for, and tells in its time.
    owes: VecDeque<Owed>,
}

enum Owed {
    Past,
    Told(Event),
}

/// What goes beside the line, each by itself.
enum Beside {
    Put(u64, String),
    Asked(ThreadId, EntryId),
    Whole(ThreadId, EntryId, Result<Box<Entry>, String>),
}

struct Both {
    dice: Dice,
    log: Vec<String>,
    clock: Millis,
    desk: Model,
    desk_began: Millis,
    run: u64,
    telling: Telling,
    /// The computer takes the phone to be there.
    there: bool,
    agents: BTreeMap<ThreadId, Agent>,
    requests: u32,
    phone: Model,
    /// By the clock of the computer, which that of the phone is behind so much.
    phone_began: Millis,
    behind: Millis,
    /// What the phone keeps for its next run.
    kept: String,
    copy: String,
    /// The line, as JSON.
    up: bool,
    to_phone: VecDeque<String>,
    to_desk: VecDeque<String>,
    beside: Vec<Beside>,
    /// Each message of the user's has a word of its own. Those they took back
    /// need not be anywhere, and those that were sent again may be twice.
    words: u32,
    dropped: BTreeSet<u32>,
    again: BTreeSet<u32>,
}

fn json(of: &impl Serialize) -> String {
    serde_json::to_string(of).unwrap()
}

fn read<T: serde::de::DeserializeOwned>(text: &str) -> T {
    serde_json::from_str(text).unwrap()
}

/// The words of messages in a text.
fn words(text: &str) -> impl Iterator<Item = u32> {
    let words = text.split(|letter: char| !letter.is_ascii_alphanumeric());
    words.filter_map(|word| word.strip_prefix('m')?.parse().ok())
}

fn plain(id: u32, text: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id, "title": text, "project": id % 2, "profile": 0, "model": "a/opus",
        "effort": "medium", "permission": "ask", "session": format!("s{id}"),
        "changed_at": BEGINS - 60_000 * i64::from(id),
    })
}

impl Both {
    fn new(seed: u64) -> Self {
        let threads: Vec<_> = (1..=3)
            .map(|id| plain(id, &format!("Thread {id}")))
            .collect();
        let work = serde_json::json!({
            "projects": [{"id": 0, "folder": "/nowhere/harbor"}, {"id": 1, "folder": "/nowhere/lattice"}],
            "threads": threads, "next_thread": 10,
        });
        let work: Work = serde_json::from_value(work).unwrap();
        let mut desk = Model::new(Settings::default(), &work, BEGINS, None);
        let phone = Phone {
            key: KEY,
            name: "Pocket".into(),
            since: BEGINS,
            last_seen: BEGINS,
        };
        desk.phones.paired.push(phone);
        let agents = (1..=3).map(|id| {
            let turns = 0..2 + 40 * i64::from(id == 3);
            let past = turns.flat_map(|turn| {
                let at = BEGINS - 1_000_000 + turn * 1_000;
                let event = |event| Past::Event { at, event };
                [
                    Past::Prompt {
                        at,
                        text: format!("Before {turn}").into(),
                    },
                    event(Event::TextChunk("So it is.".into())),
                    event(Event::TurnEnded(TurnOutcome::Finished)),
                ]
            });
            let past = past.collect();
            (
                ThreadId(id),
                Agent {
                    past,
                    ..Agent::default()
                },
            )
        });
        let agents = agents.collect();
        let mut dice = Dice(seed);
        let behind = dice.one_of(&[0, 0, 5 * 60_000, -24 * 3_600_000]).unwrap();
        let began = BEGINS - behind;
        let mut phone = Model::new(Settings::default(), &Work::default(), began, None);
        phone.restore_computer(Kept::default(), Docs::default(), began);
        Self {
            dice,
            behind,
            log: Vec::new(),
            clock: BEGINS + 1_000,
            desk,
            desk_began: BEGINS,
            run: 1,
            telling: Telling::new(1),
            there: false,
            agents,
            requests: 0,
            kept: json(&phone.kept_of_computer()),
            copy: json(&phone.copy_of_computer()),
            phone,
            phone_began: BEGINS,
            up: false,
            to_phone: VecDeque::new(),
            to_desk: VecDeque::new(),
            beside: Vec::new(),
            words: 0,
            dropped: BTreeSet::new(),
            again: BTreeSet::new(),
        }
    }

    fn note(&mut self, what: impl FnOnce() -> String) {
        let text = what();
        self.log.push(text);
    }

    fn step(&mut self) {
        self.clock += self.dice.below(700) as Millis;
        match self.dice.below(200) {
            0..60 => self.agent_goes(),
            60..75 => self.user_at_desk(),
            75..115 => self.user_on_phone(),
            115..165 => {
                let (to_phone, to_desk) = (self.dice.below(4), self.dice.below(3));
                self.deliver(to_phone, to_desk);
            }
            165..180 => {
                self.tell_news(false);
            }
            180..186 => {
                self.deliver_beside();
            }
            186..189 => self.breaks(),
            189..197 => self.comes(),
            197 if self.dice.one_in(3) => {
                let by = self.dice.one_of(&[60_000, -3_600_000]).unwrap();
                self.desk_clock_set(by);
            }
            197 => {}
            198 => self.desk_starts_anew(),
            _ if self.dice.one_in(3) => {
                // The phone's clock is set.
                let by = self.dice.one_of(&[60_000, -3_600_000]).unwrap();
                self.behind -= by;
                self.at_phone(ModelMessage::ClockSet(by));
            }
            _ => self.phone_starts_anew(),
        }
    }

    /// All that is on its way gets there, and nobody does anything more.
    fn gets_quiet(&mut self) -> Result<(), String> {
        self.comes();
        self.is_in_front(true);
        for _ in 0..200 {
            let mut goes_on = self.deliver(usize::MAX, usize::MAX);
            goes_on |= self.deliver_beside();
            for id in self.desk.threads.keys().copied().collect::<Vec<_>>() {
                goes_on |= self.pays(id);
            }
            goes_on |= self.tell_news(false);
            if !goes_on {
                return Ok(());
            }
        }
        Err("the two never have enough".into())
    }

    // What has to be so then.

    fn is_same(&self) -> Result<(), String> {
        let same = |what: String, here: &dyn std::fmt::Debug, there: &dyn std::fmt::Debug| {
            let (here, there) = (format!("{here:?}"), format!("{there:?}"));
            let same = here == there;
            same.then_some(())
                .ok_or_else(|| format!("{what} is\n  {here} on the phone and\n  {there} there"))
        };
        let acts = self.phone.computer.iter().flat_map(|of| &of.does.acts);
        same(
            "what is on its way".into(),
            &acts.collect::<Vec<_>>(),
            &[(); 0],
        )?;
        let folders = |of: &Model| {
            let projects = of.projects.iter();
            projects
                .map(|of| (of.id, of.folder.clone()))
                .collect::<Vec<_>>()
        };
        same(
            "the folders".into(),
            &folders(&self.phone),
            &folders(&self.desk),
        )?;
        let is_told = |of: &&Thread| {
            of.parent.is_none() && (of.begun() || of.status.in_turn() || !of.queue.is_empty())
        };
        let there: Vec<_> = self.desk.threads.values().filter(is_told).collect();
        let ids: Vec<_> = there.iter().map(|of| of.id).collect();
        let here = self.phone.threads.keys().copied();
        let here: Vec<_> = here.filter(|id| id.0 < OWN_THREADS).collect();
        same("the list".into(), &here, &ids)?;
        for there in there {
            let id = there.id;
            let here = &self.phone.threads[&id];
            if there.archived && there.known == Known::Reading {
                // Its agent left before it told: that is for who brings it back.
                continue;
            }
            let of = |what: &str| format!("{what} of thread {}", id.0);
            macro_rules! same {
                ($($part:ident),*) => {
                    $(same(of(stringify!($part)), &here.$part, &there.$part)?;)*
                };
            }
            same!(
                title,
                status,
                doing,
                context_used,
                archived,
                muted,
                limit,
                cost,
                of_folder,
                stopping
            );
            let aside = here.aside.map(|of| match of {
                Aside::Snoozed(until) => Aside::Snoozed(until + self.behind),
                Aside::Settled => of,
            });
            same(of("where it is put"), &aside, &there.aside)?;
            let setups = [here, there].map(|of| &of.desk.setup);
            same(of("setup"), setups[0], setups[1])?;
            let time = |of: Option<Millis>, began: Millis| of.map(|at| at + began);
            let began = [
                time(here.turn_began, self.phone_began),
                time(there.turn_began, self.desk_began),
            ];
            same(of("the beginning"), &began[0], &began[1])?;
            let waits = |of: &Thread| {
                let queue = of.queue.iter().map(|of| (of.id, of.draft.text.clone()));
                queue.collect::<Vec<_>>()
            };
            same(of("the queue"), &waits(here), &waits(there))?;
            let steered = |of: &Thread| {
                let steered = of.steered.iter();
                let steered =
                    steered.map(|of| (of.message.id, of.taken_back, of.message.draft.text.clone()));
                steered.collect::<Vec<_>>()
            };
            same(of("what steers"), &steered(here), &steered(there))?;
            self.said_is_same(id)?;
        }
        Ok(())
    }

    /// What is had of what was said is so on the computer: all since the first
    /// that is here in the thread that is open, else at least how it ended.
    fn said_is_same(&self, id: ThreadId) -> Result<(), String> {
        let (here, there) = (&self.phone.threads[&id], &self.desk.threads[&id]);
        let is_open = self.front() == Some(id);
        if is_open {
            let known = match &there.known {
                Known::Lost(why) if there.conversation.is_empty() => Known::Lost(why.clone()),
                _ => Known::Whole,
            };
            if here.known != known {
                return Err(format!("thread {} is {:?} here", id.0, here.known));
            }
        }
        let has_page = self.phone.windows.window_of(Kind::Thread(id)).is_some();
        let first = match is_open {
            true => here.conversation.first(),
            false if there.status.awaits_user() && !has_page => there.awaited().unwrap(),
            false => return Ok(()),
        };
        if !is_open && here.conversation.len() <= first.0 as usize {
            // It asked while its page was open somewhere under another: that is
            // told as it is looked at again.
            return Ok(());
        }
        if here.conversation.len() != there.conversation.len() {
            let [here, there] = [here, there].map(|of| of.conversation.len());
            return Err(format!("thread {} has {here} entries of {there}", id.0));
        }
        for (at, of_here) in here.conversation.iter().filter(|(at, _)| *at >= first) {
            let of_there = Entry::of(there.conversation.get(at).unwrap(), self.desk_began);
            // What a command prints that is unfolded is there again once it ended.
            let waits = left_out(&self.phone, id, at).is_some() && still_runs(&of_here.kind);
            let of_here = Entry::of(of_here, self.phone_began);
            if waits
                && std::mem::discriminant(&of_here.kind) == std::mem::discriminant(&of_there.kind)
            {
                continue;
            }
            let light = Entry {
                left_out: 0,
                ..of_there.clone().light()
            };
            if of_here != of_there && of_here != light {
                return Err(format!(
                    "entry {} of thread {} is\n  {of_here:?} on the phone and\n  {of_there:?} there",
                    at.0, id.0
                ));
            }
        }
        if is_open && here.awaited() != there.awaited() {
            return Err(format!("thread {} waits for another here", id.0));
        }
        Ok(())
    }

    /// Nothing the user wrote is gone or went out twice.
    fn all_is_said_once(&self) -> Result<(), String> {
        let mut said: BTreeMap<u32, u32> = BTreeMap::new();
        let mut typed: BTreeSet<u32> = BTreeSet::new();
        for word in self.all_in_pasts() {
            *said.entry(word).or_default() += 1;
        }
        for thread in self.desk.threads.values() {
            typed.extend(words(&thread.unsent().text));
            let waits = thread.steered.iter().filter(|of| !of.taken_back);
            for of in waits.map(|of| &of.message).chain(&thread.queue) {
                for word in words(&of.draft.text) {
                    *said.entry(word).or_default() += 1;
                }
            }
            for (_, of) in thread.conversation.iter() {
                if let EntryKind::User { text, .. } = &of.kind {
                    typed.extend(words(text));
                }
            }
        }
        let mut on_phone = BTreeSet::new();
        for thread in self.phone.threads.values() {
            on_phone.extend(words(&thread.desk.draft.text));
        }
        for word in 1..=self.words {
            let times = said.get(&word).copied().unwrap_or_default();
            if self.again.contains(&word) {
                continue;
            }
            if times > 1 {
                return Err(format!("m{word} was said {times} times"));
            }
            if times == 1 && on_phone.contains(&word) {
                return Err(format!("m{word} was said, and is typed on the phone"));
            }
            let is_there = times == 1 || typed.contains(&word) || on_phone.contains(&word);
            if !is_there && !self.dropped.contains(&word) {
                return Err(format!("m{word} is gone"));
            }
        }
        Ok(())
    }

    fn runs(&mut self, steps: usize) -> Result<(), String> {
        self.comes();
        for _ in 0..3 {
            for _ in 0..steps {
                self.step();
            }
            self.gets_quiet()?;
            self.is_same()?;
            self.all_is_said_once()?;
        }
        Ok(())
    }
}

fn sent(id: ThreadId, way: Sent) -> ModelMessage {
    ModelMessage::Threads(match way {
        Sent::Set => ThreadMessage::Sent(id),
        Sent::Other => ThreadMessage::SentOther(id),
    })
}

#[test]
fn whatever_happens_both_show_the_same_once_it_is_quiet() {
    let number = |name: &str| std::env::var(name).ok()?.parse::<u64>().ok();
    let only = number("SEED");
    let seeds = only.map_or(0..number("SEEDS").unwrap_or(250), |seed| seed..seed + 1);
    let mut wrong = Vec::new();
    for seed in seeds {
        let mut both = Both::new(seed);
        if let Err(why) = both.runs(60) {
            if only.is_some() {
                eprintln!("{}", both.log.join("\n"));
                for (name, model) in [("phone", &both.phone), ("desk", &both.desk)] {
                    for of in model.threads.values() {
                        eprintln!(
                            "{name} {} archived {} {:?} draft {:?} known {:?} {:?}",
                            of.id.0, of.archived, of.status, of.desk.draft.text, of.known, of.title
                        );
                    }
                }
            }
            wrong.push(format!("{seed}: {why}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "{} went wrong:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}
