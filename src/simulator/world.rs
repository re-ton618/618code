//! The demo world: a few projects and the threads in them as the app finds
//! them when it starts, in every state a thread can be in. Their histories
//! are told as events, as an agent's own record would be.

use nsh_core::prelude::SharedString;

use super::kits::{KITS, Kit};
use super::script::{self, Call, Step};
use super::{Rng, SEED, question};
use crate::agent::{
    ApprovalRequest, CallId, Decision, Event, Millis, Permission, Provider, RequestId, ThreadId,
    TurnOutcome, Usage, UsageWindow,
};

const MINUTE: Millis = 60_000;
const HOUR: Millis = 60 * MINUTE;
const DAY: Millis = 24 * HOUR;
/// How long a byte of text took to write.
const BYTE_TIME: Millis = 5;

pub(crate) struct World {
    pub(crate) projects: Vec<ProjectSeed>,
    pub(crate) threads: Vec<Seed>,
    pub(crate) usage: Vec<Usage>,
    /// What the agents at work do next.
    pub(super) live: Vec<(ThreadId, Live)>,
    /// The first number no call and no question has.
    pub(super) next_number: u32,
}

pub(crate) struct ProjectSeed {
    pub(crate) name: &'static str,
    pub(crate) folder: &'static str,
    pub(crate) branches: &'static [&'static str],
}

/// A thread, and everything that happened in it.
pub(crate) struct Seed {
    pub(crate) id: ThreadId,
    pub(crate) title: &'static str,
    /// Its place among the projects, and its profile's among the profiles.
    pub(crate) project: usize,
    pub(crate) profile: usize,
    pub(crate) branch: &'static str,
    pub(crate) past: Vec<Past>,
    /// The user has looked at it since.
    pub(crate) seen: bool,
    /// What the user typed and has not sent.
    pub(crate) draft: &'static str,
    pub(super) context: u32,
}

pub(crate) enum Past {
    Prompt {
        at: Millis,
        text: SharedString,
    },
    Event {
        at: Millis,
        event: Event,
    },
    Decided {
        request: RequestId,
        decision: Decision,
    },
}

/// A turn that is under way as the app starts.
pub(super) struct Live {
    pub(super) provider: Provider,
    pub(super) steps: Vec<Step>,
    /// What it waits for: a call to be allowed, or a question's answer.
    pub(super) waits: Option<(RequestId, Option<Call>)>,
}

/// How a thread is found.
#[derive(Clone, Copy, PartialEq)]
enum State {
    /// At rest, and read.
    Read,
    /// Finished, and not looked at yet.
    Unread,
    Running,
    AsksToRun,
    AsksWhich,
    Failed,
}

struct Cast {
    title: &'static str,
    /// Its place in [`KITS`].
    kit: usize,
    branch: usize,
    profile: usize,
    prompt: &'static str,
    /// The turns that finished before the last one.
    earlier: usize,
    state: State,
    /// How long ago it last did something.
    ago: Millis,
    draft: &'static str,
}

/// Whose models each of the app's profiles runs, in their order.
const PROVIDERS: [Provider; 4] = [
    Provider::Anthropic,
    Provider::Google,
    Provider::OpenAi,
    Provider::Anthropic,
];

/// In the order they were begun; the first is the one the app opens with.
const CAST: [Cast; 12] = [
    Cast {
        title: "Fix login",
        kit: 0,
        branch: 1,
        profile: 0,
        prompt: "After signing in I always land on the start page, even when I came from a link to an order. It should bring me back to where I was.",
        earlier: 1,
        state: State::Running,
        ago: 0,
        draft: "",
    },
    Cast {
        title: "Gapless playback of Opus",
        kit: 1,
        branch: 1,
        profile: 3,
        prompt: "There is a tiny click between two Opus tracks of the same album. MP3 is fine. Find out why and fix it.",
        earlier: 1,
        state: State::AsksToRun,
        ago: 3 * MINUTE,
        draft: "",
    },
    Cast {
        title: "Chart axis",
        kit: 2,
        branch: 1,
        profile: 0,
        prompt: "The labels of the price axis overlap when the chart is short. Give it as many as fit, on round values.",
        earlier: 2,
        state: State::Unread,
        ago: 11 * MINUTE,
        draft: "",
    },
    Cast {
        title: "Rate limit the token endpoint",
        kit: 0,
        branch: 0,
        profile: 2,
        prompt: "The token endpoint needs a rate limit. Ten a minute for each account, and it has to work with several instances.",
        earlier: 0,
        state: State::AsksWhich,
        ago: 6 * MINUTE,
        draft: "",
    },
    Cast {
        title: "Cover art blinks during a scan",
        kit: 1,
        branch: 2,
        profile: 0,
        prompt: "While the library is scanned all covers blink. They should stay as they are unless they changed.",
        earlier: 3,
        state: State::Unread,
        ago: 34 * MINUTE,
        draft: "",
    },
    Cast {
        title: "Crosshair picks the wrong candle",
        kit: 2,
        branch: 0,
        profile: 1,
        prompt: "When the candles are narrow the crosshair is one off. It should be on the one under the pointer.",
        earlier: 0,
        state: State::Running,
        ago: 0,
        draft: "",
    },
    Cast {
        title: "Move sessions to Redis",
        kit: 0,
        branch: 2,
        profile: 3,
        prompt: "Move the sessions from Postgres to Redis. Sessions that are open should survive it.",
        earlier: 4,
        state: State::Failed,
        ago: 2 * HOUR,
        draft: "Try it again, but ",
    },
    Cast {
        title: "Flaky checkout test",
        kit: 0,
        branch: 0,
        profile: 0,
        prompt: "test/checkout.test.ts fails now and then in CI. Make it certain, not just slower.",
        earlier: 30,
        state: State::Read,
        ago: 5 * HOUR,
        draft: "",
    },
    Cast {
        title: "Merge notes edited offline",
        kit: 3,
        branch: 1,
        profile: 0,
        prompt: "When I edit a note on two devices without a connection, one of the edits is lost. Merge them.",
        earlier: 2,
        state: State::Running,
        ago: 0,
        draft: "",
    },
    Cast {
        title: "Split the renderer",
        kit: 2,
        branch: 2,
        profile: 3,
        prompt: "The renderer does too much. Take the layout out of it so that it can be tested without a canvas.",
        earlier: 34,
        state: State::Read,
        ago: 26 * HOUR,
        draft: "",
    },
    Cast {
        title: "How does the audio thread work?",
        kit: 1,
        branch: 0,
        profile: 1,
        prompt: "How do the decoder, the audio callback and the UI work together?",
        earlier: 0,
        state: State::Read,
        ago: 2 * DAY,
        draft: "",
    },
    Cast {
        title: "Release notes for 2.4",
        kit: 3,
        branch: 0,
        profile: 2,
        prompt: "Write the release notes for 2.4. Only what a user would notice.",
        earlier: 1,
        state: State::Read,
        ago: 3 * DAY,
        draft: "",
    },
];

/// The world as it is at `now`. It is the same each time, but for when.
pub(crate) fn demo(now: Millis) -> World {
    let mut next_number = 0;
    let mut live = Vec::new();
    let threads = CAST
        .iter()
        .zip(1..)
        .map(|(cast, id)| {
            let id = ThreadId(id);
            let mut history = History {
                past: Vec::new(),
                at: 0,
                context: 14_000,
                next_number,
                rng: Rng::new(SEED.wrapping_mul(u64::from(id.0) + 7)),
            };
            if let Some(turn) = history.thread(cast) {
                live.push((id, turn));
            }
            next_number = history.next_number;
            Seed {
                id,
                title: cast.title,
                project: cast.kit,
                profile: cast.profile,
                branch: KITS[cast.kit].branches[cast.branch],
                context: history.context,
                past: history.ending(now - cast.ago),
                seen: cast.state != State::Unread,
                draft: cast.draft,
            }
        })
        .collect();
    World {
        projects: KITS
            .iter()
            .map(|kit| ProjectSeed {
                name: kit.name,
                folder: kit.folder,
                branches: kit.branches,
            })
            .collect(),
        threads,
        usage: usage(now),
        live,
        next_number,
    }
}

fn usage(now: Millis) -> Vec<Usage> {
    let window = |label: &'static str, used, resets_in| UsageWindow {
        label: label.into(),
        used,
        resets_at: now + resets_in,
    };
    vec![
        Usage {
            provider: Provider::Anthropic,
            windows: vec![
                window("5 hours", 0.62, HOUR + 48 * MINUTE),
                window("Week", 0.34, 4 * DAY + 3 * HOUR),
            ],
        },
        Usage {
            provider: Provider::Google,
            windows: vec![window("Day", 0.21, 9 * HOUR + 12 * MINUTE)],
        },
        Usage {
            provider: Provider::OpenAi,
            windows: vec![
                window("5 hours", 0.87, 41 * MINUTE),
                window("Week", 0.58, 2 * DAY + 6 * HOUR),
            ],
        },
    ]
}

/// A thread's past as it is written, its times counted from its start.
struct History {
    past: Vec<Past>,
    at: Millis,
    context: u32,
    next_number: u32,
    rng: Rng,
}

impl History {
    /// Everything `cast` tells of, and what its turn does next if it is
    /// under way.
    fn thread(&mut self, cast: &Cast) -> Option<Live> {
        let kit = &KITS[cast.kit];
        let mut prompt = cast.prompt;
        for turn in 0..cast.earlier {
            self.prompt(prompt);
            let steps = script::turn(kit, prompt, Permission::Ask, &mut self.rng);
            self.play(steps);
            self.event(Event::TurnEnded(TurnOutcome::Finished));
            self.at += self.rng.between(MINUTE / 2, 20 * MINUTE);
            prompt = kit.follow_ups[turn % kit.follow_ups.len()];
        }

        self.prompt(prompt);
        let provider = PROVIDERS[cast.profile];
        match cast.state {
            State::Read | State::Unread => {
                let steps = script::turn(kit, prompt, Permission::Full, &mut self.rng);
                self.play(steps);
                self.event(Event::TurnEnded(TurnOutcome::Finished));
                None
            }
            State::Failed => {
                self.look_around(kit);
                self.event(Event::TurnEnded(TurnOutcome::Failed(
                    script::OVERLOADED.into(),
                )));
                None
            }
            State::Running => {
                let mut steps = script::long_turn(kit, &mut self.rng);
                let rest = steps.split_off(5);
                self.play(steps);
                Some(Live {
                    provider,
                    steps: rest,
                    waits: None,
                })
            }
            State::AsksToRun => {
                self.look_around(kit);
                self.play(vec![script::edit(&kit.edits[1], false)]);
                let Step::Ask { call, reason } = script::command(&kit.commands[0], true) else {
                    return None;
                };
                let request = RequestId(self.number());
                self.event(Event::ApprovalAsked(ApprovalRequest {
                    request,
                    tool: call.tool.clone(),
                    reason: reason.into(),
                }));
                Some(Live {
                    provider,
                    steps: vec![Step::Say(kit.answers[1].into())],
                    waits: Some((request, Some(call))),
                })
            }
            State::AsksWhich => {
                self.look_around(kit);
                let request = RequestId(self.number());
                let ask = &kit.questions[0];
                self.event(Event::QuestionAsked(question(
                    request,
                    ask.text,
                    ask.choices,
                )));
                Some(Live {
                    provider,
                    steps: vec![
                        script::edit(&kit.edits[1], false),
                        script::command(&kit.commands[0], false),
                        Step::Say(kit.answers[3].into()),
                    ],
                    waits: Some((request, None)),
                })
            }
        }
    }

    /// How a turn begins.
    fn look_around(&mut self, kit: &'static Kit) {
        self.play(vec![
            Step::Think(kit.thoughts[1].into()),
            Step::Say(kit.openings[1].into()),
            script::search(&kit.searches[0]),
            script::read(&kit.reads[0]),
        ]);
    }

    fn prompt(&mut self, text: &'static str) {
        self.past.push(Past::Prompt {
            at: self.at,
            text: text.into(),
        });
        self.at += 900;
    }

    fn event(&mut self, event: Event) {
        self.past.push(Past::Event { at: self.at, event });
    }

    fn number(&mut self) -> u32 {
        self.next_number += 1;
        self.next_number
    }

    /// Writes down what `steps` did. The user allowed what was asked for
    /// and was asked no question.
    fn play(&mut self, steps: Vec<Step>) {
        for step in steps {
            match step {
                Step::Pause(time) => self.at += time,
                Step::Think(text) => {
                    self.event(Event::ThinkingChunk(text.clone().into_owned()));
                    self.at += text.len() as Millis * BYTE_TIME;
                }
                Step::Say(text) => {
                    self.event(Event::TextChunk(text.clone().into_owned()));
                    self.at += text.len() as Millis * BYTE_TIME;
                }
                Step::Call(call) => self.call(call),
                Step::Ask { call, reason } => {
                    let request = RequestId(self.number());
                    self.event(Event::ApprovalAsked(ApprovalRequest {
                        request,
                        tool: call.tool.clone(),
                        reason: reason.into(),
                    }));
                    self.at += self.rng.between(3_000, 40_000);
                    self.past.push(Past::Decided {
                        request,
                        decision: Decision::AllowOnce,
                    });
                    self.call(call);
                }
                Step::Plan { steps, done } => {
                    self.event(Event::PlanChanged(script::plan(steps, done)));
                }
                Step::Context(more) => {
                    self.context += more;
                    self.event(Event::ContextChanged { used: self.context });
                }
                Step::Question { .. } | Step::Fail(_) => {}
            }
        }
    }

    fn call(&mut self, call: Call) {
        let id = CallId(self.number());
        self.event(Event::ToolStarted {
            call: id,
            tool: call.tool,
        });
        if !call.output.is_empty() {
            self.event(Event::ToolOutput {
                call: id,
                chunk: call.output.to_owned(),
            });
        }
        self.at += call.took;
        self.event(Event::ToolEnded {
            call: id,
            succeeded: call.succeeds,
        });
    }

    /// The past as it is when it ends at `end`.
    fn ending(self, end: Millis) -> Vec<Past> {
        let by = end - self.at;
        let mut past = self.past;
        for past in &mut past {
            match past {
                Past::Prompt { at, .. } | Past::Event { at, .. } => *at += by,
                Past::Decided { .. } => {}
            }
        }
        past
    }
}
