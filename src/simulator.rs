//! Agents that are not there: they play scripted turns ([`script`]) in the
//! demo world ([`world`]) and report them through the boundary to the
//! agents ([`crate::agent`]) as real ones would, bit by bit.
//!
//! Everything comes from a seed, and nothing from a clock but how far along
//! it is: whatever the ticks it is asked in, the reports are the same and
//! come in the same order.

mod kits;
mod script;
pub(crate) mod world;

use std::borrow::Cow;
use std::collections::{BTreeMap, VecDeque};

use self::script::{Call, Step};
use crate::agent::{
    ApprovalRequest, CallId, Command, Decision, Event, Millis, Order, Provider, Question, Report,
    RequestId, ThreadId, Tool, TurnOutcome, Usage,
};

const SEED: u64 = 618;
/// How long a chunk of text takes, at least and at most: some thirty of
/// them a second, a word or three each, as a fast model writes.
const CHUNK_TIME: (Millis, Millis) = (18, 46);
/// How many bytes of text a chunk has, before the word it ends in.
const CHUNK_BYTES: (Millis, Millis) = (2, 12);
/// Between two steps of a turn.
const STEP_PAUSE: Millis = 160;
/// Until an agent hears of what the user answered.
const ANSWER_TIME: Millis = 350;
/// What a turn uses up of its provider's shortest limit, and of the rest.
const TURN_SHARE: f32 = 0.013;

/// What the simulator is told that no agent would be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Control {
    /// It is to go this many times as fast as a real one.
    Speed(f64),
    /// Turns are to do nothing but stream text.
    Stress(bool),
    /// The demo world begins again.
    Reset,
}

pub(crate) struct Simulator {
    /// How far the agents are, in milliseconds of theirs, and when that
    /// was: a different speed goes on from here.
    clock: f64,
    synced_at: Millis,
    speed: f64,
    stress: bool,
    runs: BTreeMap<ThreadId, Run>,
    memories: BTreeMap<ThreadId, Memory>,
    usage: Vec<Usage>,
    /// The number of the next call and the next question.
    next: u32,
}

/// A turn under way.
struct Run {
    provider: Provider,
    rng: Rng,
    steps: VecDeque<Step>,
    /// What the step under way still has to tell.
    telling: Option<Telling>,
    /// When it goes on, on the agents' clock.
    at: f64,
    /// It does not, until this is answered.
    waits: Option<Waiting>,
}

enum Telling {
    Text {
        text: Cow<'static, str>,
        from: usize,
        thought: bool,
    },
    /// What a tool prints, a line at a time, `pause` apart.
    Output {
        call: CallId,
        output: &'static str,
        from: usize,
        pause: f64,
        succeeds: bool,
    },
}

enum Waiting {
    Approval(RequestId, Call),
    Answer(RequestId),
}

/// What the agent of a thread knows from one turn to the next.
#[derive(Default)]
struct Memory {
    turns: u32,
    context: u32,
    /// What the user always allows here.
    commands_allowed: bool,
    edits_allowed: bool,
}

impl Memory {
    fn allows(&self, tool: &Tool) -> bool {
        match tool {
            Tool::Command { .. } => self.commands_allowed,
            Tool::Edit(_) => self.edits_allowed,
            Tool::Read { .. } | Tool::Search { .. } => true,
        }
    }

    fn allow(&mut self, tool: &Tool) {
        match tool {
            Tool::Command { .. } => self.commands_allowed = true,
            Tool::Edit(_) => self.edits_allowed = true,
            Tool::Read { .. } | Tool::Search { .. } => {}
        }
    }
}

impl Simulator {
    /// The agents of the demo world, those at work in it going on from
    /// where [`world::demo`] leaves them.
    pub(crate) fn new(now: Millis) -> Self {
        let mut simulator = Self {
            clock: 0.0,
            synced_at: now,
            speed: 1.0,
            stress: false,
            runs: BTreeMap::new(),
            memories: BTreeMap::new(),
            usage: Vec::new(),
            next: 0,
        };
        simulator.begin(now);
        simulator
    }

    fn begin(&mut self, now: Millis) {
        let world = world::demo(now);
        self.runs.clear();
        self.memories.clear();
        self.usage = world.usage;
        self.next = world.next_number;
        for (id, live) in world.live {
            let run = Run {
                provider: live.provider,
                rng: Rng::new(SEED ^ u64::from(id.0)),
                steps: live.steps.into(),
                telling: None,
                at: self.clock,
                waits: live.waits.map(|(request, call)| match call {
                    Some(call) => Waiting::Approval(request, call),
                    None => Waiting::Answer(request),
                }),
            };
            self.runs.insert(id, run);
        }
        for thread in &world.threads {
            let memory = Memory {
                context: thread.context,
                ..Memory::default()
            };
            self.memories.insert(thread.id, memory);
        }
    }

    pub(crate) fn control(&mut self, now: Millis, control: Control) {
        self.sync(now);
        match control {
            Control::Speed(speed) => self.speed = speed,
            Control::Stress(on) => self.stress = on,
            Control::Reset => self.begin(now),
        }
    }

    /// Takes a command for the agent of a thread.
    pub(crate) fn order(&mut self, now: Millis, order: Order) {
        self.sync(now);
        let Order { thread, command } = order;
        match command {
            Command::Prompt { text, setup } => {
                let memory = self.memories.entry(thread).or_default();
                memory.turns += 1;
                let seed = SEED ^ u64::from(thread.0) << 32 ^ u64::from(memory.turns);
                let mut rng = Rng::new(seed);
                let kit = kits::of(&setup.folder);
                let steps = if self.stress {
                    script::stream(kit, &mut rng)
                } else {
                    script::turn(kit, &text, setup.permission, &mut rng)
                };
                let run = Run {
                    provider: setup.provider,
                    rng,
                    steps: steps.into(),
                    telling: None,
                    at: self.clock,
                    waits: None,
                };
                self.runs.insert(thread, run);
            }
            Command::Stop => {
                self.runs.remove(&thread);
            }
            Command::Decide { request, decision } => {
                let Some(run) = self.runs.get_mut(&thread) else {
                    return;
                };
                let call = match run.waits.take() {
                    Some(Waiting::Approval(of, call)) if of == request => call,
                    other => {
                        run.waits = other;
                        return;
                    }
                };
                run.at = self.clock + ANSWER_TIME as f64;
                if decision == Decision::Deny {
                    run.steps = VecDeque::from([script::refused()]);
                    return;
                }
                if decision == Decision::AllowAlways {
                    self.memories.entry(thread).or_default().allow(&call.tool);
                }
                run.steps.push_front(Step::Call(call));
            }
            Command::Reply { request, text } => {
                let Some(run) = self.runs.get_mut(&thread) else {
                    return;
                };
                if !matches!(run.waits, Some(Waiting::Answer(of)) if of == request) {
                    return;
                }
                run.waits = None;
                run.at = self.clock + ANSWER_TIME as f64;
                run.steps.push_front(script::answered(&text));
            }
        }
    }

    /// When an agent has something to report next; none while all of them
    /// rest or wait for the user.
    pub(crate) fn due(&self) -> Option<Millis> {
        let next = self.next_run()?.1;
        Some(self.app_time(next).ceil() as Millis)
    }

    /// Gives up what the agents report until `now`, in the order they do.
    pub(crate) fn collect(&mut self, now: Millis, reports: &mut Vec<Report>) {
        let until = self.clock + (now - self.synced_at).max(0) as f64 * self.speed;
        while let Some((thread, at)) = self.next_run()
            && at <= until
        {
            let time = self.app_time(at).round() as Millis;
            self.step(thread, |event| {
                reports.push(Report {
                    thread,
                    at: time,
                    event,
                });
            });
        }
        self.sync(now);
    }

    /// The agents' clock is as far as `now`.
    fn sync(&mut self, now: Millis) {
        self.clock += (now - self.synced_at).max(0) as f64 * self.speed;
        self.synced_at = self.synced_at.max(now);
    }

    /// The app's time of `at` on the agents' clock.
    fn app_time(&self, at: f64) -> f64 {
        self.synced_at as f64 + (at - self.clock) / self.speed
    }

    /// The turn that goes on first, and when.
    fn next_run(&self) -> Option<(ThreadId, f64)> {
        self.runs
            .iter()
            .filter(|(_, run)| run.waits.is_none())
            .map(|(&id, run)| (id, run.at))
            .min_by(|(_, one), (_, other)| one.total_cmp(other))
    }

    /// Does the next bit of the thread's turn, and says when the one after
    /// it is due.
    fn step(&mut self, thread: ThreadId, mut report: impl FnMut(Event)) {
        let Some(run) = self.runs.get_mut(&thread) else {
            return;
        };
        let memory = self.memories.entry(thread).or_default();
        if let Some(telling) = &mut run.telling {
            let (event, done, pause) = telling.next(&mut run.rng);
            report(event);
            run.at += pause;
            if done {
                run.telling = None;
            }
            return;
        }
        let Some(step) = run.steps.pop_front() else {
            for usage in &mut self.usage {
                if usage.provider == run.provider {
                    for (at, window) in usage.windows.iter_mut().enumerate() {
                        window.used = (window.used + TURN_SHARE / (1 + 4 * at) as f32).min(1.0);
                    }
                    report(Event::UsageChanged(usage.clone()));
                }
            }
            report(Event::TurnEnded(TurnOutcome::Finished));
            self.runs.remove(&thread);
            return;
        };
        run.at += STEP_PAUSE as f64;
        match step {
            Step::Pause(time) => run.at += time as f64,
            Step::Think(text) => {
                run.telling = Some(Telling::Text {
                    text,
                    from: 0,
                    thought: true,
                });
            }
            Step::Say(text) => {
                run.telling = Some(Telling::Text {
                    text,
                    from: 0,
                    thought: false,
                });
            }
            Step::Call(call) => {
                self.next += 1;
                let id = CallId(self.next);
                // Its lines, and the end after them.
                let parts = call.output.lines().count() + 1;
                run.telling = Some(Telling::Output {
                    call: id,
                    output: call.output,
                    from: 0,
                    pause: call.took as f64 / parts as f64,
                    succeeds: call.succeeds,
                });
                run.at += call.took as f64 / parts as f64;
                report(Event::ToolStarted {
                    call: id,
                    tool: call.tool,
                });
            }
            Step::Ask { call, .. } if memory.allows(&call.tool) => {
                run.steps.push_front(Step::Call(call));
            }
            Step::Ask { call, reason } => {
                self.next += 1;
                let request = RequestId(self.next);
                report(Event::ApprovalAsked(ApprovalRequest {
                    request,
                    tool: call.tool.clone(),
                    reason: reason.into(),
                }));
                run.waits = Some(Waiting::Approval(request, call));
            }
            Step::Plan { steps, done } => report(Event::PlanChanged(script::plan(steps, done))),
            Step::Question { text, choices } => {
                self.next += 1;
                let request = RequestId(self.next);
                report(Event::QuestionAsked(question(request, text, choices)));
                run.waits = Some(Waiting::Answer(request));
            }
            Step::Context(more) => {
                memory.context += more;
                report(Event::ContextChanged {
                    used: memory.context,
                });
            }
            Step::Fail(why) => {
                report(Event::TurnEnded(TurnOutcome::Failed(why.into())));
                self.runs.remove(&thread);
            }
        }
    }
}

impl Telling {
    /// The next bit of it, whether that was the last, and how long until
    /// what comes after.
    fn next(&mut self, rng: &mut Rng) -> (Event, bool, f64) {
        match self {
            Self::Text {
                text,
                from,
                thought,
            } => {
                let least = *from + rng.between(CHUNK_BYTES.0, CHUNK_BYTES.1) as usize;
                let end = text
                    .char_indices()
                    .find(|&(at, letter)| at >= least && letter.is_whitespace())
                    .map_or(text.len(), |(at, _)| at);
                let chunk = text[*from..end].to_owned();
                *from = end;
                let event = if *thought {
                    Event::ThinkingChunk(chunk)
                } else {
                    Event::TextChunk(chunk)
                };
                let pause = rng.between(CHUNK_TIME.0, CHUNK_TIME.1);
                (event, end == text.len(), pause as f64)
            }
            Self::Output {
                call,
                output,
                from,
                pause,
                succeeds,
            } => {
                let rest = &output[*from..];
                if rest.is_empty() {
                    let ended = Event::ToolEnded {
                        call: *call,
                        succeeded: *succeeds,
                    };
                    return (ended, true, 0.0);
                }
                let end = rest.find('\n').map_or(rest.len(), |at| at + 1);
                *from += end;
                let event = Event::ToolOutput {
                    call: *call,
                    chunk: rest[..end].to_owned(),
                };
                (event, false, *pause)
            }
        }
    }
}

fn question(request: RequestId, text: &'static str, choices: &'static [&'static str]) -> Question {
    Question {
        request,
        text: text.into(),
        choices: choices.iter().map(|&choice| choice.into()).collect(),
    }
}

/// Numbers that look like chance and are the same each time (SplitMix64).
#[derive(Debug, Clone)]
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    /// A number from `least` to `most`, both among them.
    fn between(&mut self, least: i64, most: i64) -> i64 {
        least + (self.next() % (most - least + 1) as u64) as i64
    }

    fn chance(&mut self, percent: i64) -> bool {
        self.between(1, 100) <= percent
    }

    fn pick<T>(&mut self, from: &'static [T]) -> &'static T {
        &from[self.next() as usize % from.len()]
    }

    /// From `least` to `most` of them, in their order, each once.
    fn some<T>(&mut self, from: &'static [T], least: i64, most: i64) -> Vec<&'static T> {
        let count = (self.between(least, most) as usize).min(from.len());
        let first = self.next() as usize % (from.len() - count + 1);
        from[first..first + count].iter().collect()
    }
}

#[cfg(test)]
mod tests;
