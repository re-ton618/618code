//! An entry of a conversation as it goes over the line, from the model's and
//! back. What takes much room and is folded away at first can be left out
//! ([`Entry::light`]): commands print megabytes that few look at.

use nsh_core::prelude::SharedString;
use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

use super::Choice;
use crate::agent::{
    self, ApprovalRequest, Brought, CallId, FileDiff, MadeRoom, Millis, RequestId, TurnOutcome,
};
use crate::model::conversation::{self as model, CallState, EntryKind, ToolCall};
use crate::speed::Speed;

/// From how many letters on something is left out that is folded at first, and
/// how many of its first ones are still told, for the row that it is folded to.
const LONG: usize = 400;
const BEGINS: usize = 200;
/// From how many letters on a message of the user's or what a command had to
/// say is cut: they show without being unfolded.
const VERY_LONG: usize = 12_000;
/// The most of what a tool printed that is ever told, its end.
const MOST_PRINTED: usize = 256 * 1024;
const UNKNOWN: &str = "This can only be seen with a newer 618code on this phone.";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Entry {
    pub(crate) at: i64,
    #[serde(deserialize_with = "known")]
    pub(crate) kind: Kind,
    /// How many letters of it were left out, which can be asked for
    /// ([`super::Want::Entry`]).
    #[serde(default, skip_serializing_if = "is_none")]
    pub(crate) left_out: u32,
}

/// What a later app tells of has its place, and says what it is.
fn known<'a, D: Deserializer<'a>>(from: D) -> Result<Kind, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Told {
        Known(Kind),
        Other(IgnoredAny),
    }
    Ok(match Told::deserialize(from)? {
        Told::Known(kind) => kind,
        Told::Other(_) => Kind::Printed(UNKNOWN.to_owned()),
    })
}

fn is_none(left_out: &u32) -> bool {
    *left_out == 0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    User {
        text: String,
        #[serde(default)]
        files: Vec<String>,
        #[serde(default)]
        through_capri: bool,
    },
    Thinking {
        text: String,
        took: Option<i64>,
    },
    Assistant {
        text: String,
        streaming: bool,
    },
    Printed(String),
    MadeRoom {
        before: u32,
        after: Option<u32>,
        summary: String,
    },
    Tool {
        tool: Tool,
        output: String,
        state: State,
    },
    Plan(Vec<Step>),
    Approval {
        asked: Asked,
        answer: Answer<Choice>,
    },
    Question {
        request: u32,
        text: String,
        choices: Vec<String>,
        many: bool,
        answer: Answer<String>,
    },
    TurnEnd {
        outcome: Outcome,
        took: i64,
        spent: Spent,
    },
}

/// What waits for the user to be allowed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Asked {
    pub(crate) request: u32,
    pub(crate) tool: Tool,
    pub(crate) reason: String,
    pub(crate) always: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Answer<T> {
    Awaited,
    Given(T),
    Withdrawn,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum State {
    Running,
    Ended { succeeded: bool, took: i64 },
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Tool {
    Command(String),
    Read {
        path: String,
        lines: Option<(u32, u32)>,
    },
    Search {
        query: String,
        path: String,
        found: Option<u32>,
    },
    Edit(Vec<Diff>),
    Write(Vec<Diff>),
    Other {
        name: String,
        about: String,
    },
    Brought {
        files: String,
        mark: String,
        why: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Diff {
    path: String,
    added: u32,
    removed: u32,
    /// The change, the number and the text of each line.
    #[serde(default)]
    lines: Vec<(Change, u32, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub(crate) enum Change {
    #[serde(rename = "=")]
    Same,
    #[serde(rename = "+")]
    Added,
    #[serde(rename = "-")]
    Removed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Step {
    text: String,
    state: Progress,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Progress {
    Waiting,
    Doing,
    Done,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Finished,
    Stopped,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Spent {
    given: u64,
    cached: u64,
    written: u64,
    cost: f64,
    speed: Speed,
}

fn shared(text: String) -> SharedString {
    text.into()
}

fn all(texts: Vec<String>) -> Vec<SharedString> {
    texts.into_iter().map(Into::into).collect()
}

fn strings(texts: &[SharedString]) -> Vec<String> {
    texts.iter().map(ToString::to_string).collect()
}

impl Entry {
    /// An entry of an app that started at `epoch`.
    pub(crate) fn of(entry: &model::Entry, epoch: Millis) -> Self {
        let kind = match &entry.kind {
            EntryKind::User {
                text,
                files,
                through_capri,
            } => Kind::User {
                text: text.to_string(),
                files: strings(files),
                through_capri: *through_capri,
            },
            EntryKind::Thinking { text, took } => Kind::Thinking {
                text: text.clone(),
                took: *took,
            },
            EntryKind::Assistant { text, streaming } => Kind::Assistant {
                text: text.clone(),
                streaming: *streaming,
            },
            EntryKind::Printed(text) => Kind::Printed(text.to_string()),
            EntryKind::MadeRoom(room) => Kind::MadeRoom {
                before: room.before,
                after: room.after,
                summary: room.summary.to_string(),
            },
            EntryKind::Tool(call) => Kind::Tool {
                tool: Tool::of(&call.tool),
                output: the_end(&call.output, MOST_PRINTED).to_owned(),
                state: match call.state {
                    CallState::Running => State::Running,
                    CallState::Ended { succeeded, took } => State::Ended { succeeded, took },
                    CallState::Stopped => State::Stopped,
                },
            },
            EntryKind::Plan(steps) => Kind::Plan(steps.iter().map(Step::of).collect()),
            EntryKind::Approval { asked, answer } => Kind::Approval {
                asked: Asked::of(asked),
                answer: Answer::of(answer, |decision| Choice::from(*decision)),
            },
            EntryKind::Question { asked, answer } => Kind::Question {
                request: asked.request.0,
                text: asked.text.to_string(),
                choices: strings(&asked.choices),
                many: asked.many,
                answer: Answer::of(answer, ToString::to_string),
            },
            EntryKind::TurnEnd {
                outcome,
                took,
                spent,
            } => Kind::TurnEnd {
                outcome: match outcome {
                    TurnOutcome::Finished => Outcome::Finished,
                    TurnOutcome::Stopped => Outcome::Stopped,
                    TurnOutcome::Failed(why) => Outcome::Failed(why.to_string()),
                },
                took: *took,
                spent: Spent {
                    given: spent.given,
                    cached: spent.cached,
                    written: spent.written,
                    cost: spent.cost,
                    speed: spent.speed,
                },
            },
        };
        Self {
            at: entry.at + epoch,
            kind,
            left_out: 0,
        }
    }

    /// The same without what is much and folded away at first. What waits for
    /// the user has all that they decide by.
    pub(crate) fn light(mut self) -> Self {
        let mut left_out = 0;
        let mut leave = |text: &mut String, long: usize, begins: usize| {
            if text.len() > long {
                let whole = text.len();
                text.truncate(text.floor_char_boundary(begins));
                left_out += whole - text.len();
            }
        };
        match &mut self.kind {
            Kind::Thinking {
                text,
                took: Some(_),
            }
            | Kind::MadeRoom { summary: text, .. } => leave(text, LONG, BEGINS),
            Kind::User { text, .. } | Kind::Printed(text) => {
                leave(text, VERY_LONG, VERY_LONG / 2);
            }
            Kind::Tool { tool, output, .. } => {
                leave(output, LONG, 0);
                if let Tool::Edit(files) | Tool::Write(files) = tool {
                    for (.., text) in files.iter_mut().flat_map(|file| file.lines.drain(..)) {
                        left_out += text.len() + 1;
                    }
                }
            }
            _ => {}
        }
        self.left_out = left_out as u32;
        self
    }

    /// The entry for an app that started at `epoch`.
    pub(crate) fn into_entry(self, epoch: Millis) -> model::Entry {
        let kind = match self.kind {
            Kind::User {
                text,
                files,
                through_capri,
            } => EntryKind::User {
                text: text.into(),
                files: all(files),
                through_capri,
            },
            Kind::Thinking { text, took } => EntryKind::Thinking { text, took },
            Kind::Assistant { text, streaming } => EntryKind::Assistant { text, streaming },
            Kind::Printed(text) => EntryKind::Printed(text.into()),
            Kind::MadeRoom {
                before,
                after,
                summary,
            } => EntryKind::MadeRoom(MadeRoom {
                before,
                after,
                summary: summary.into(),
            }),
            Kind::Tool {
                tool,
                output,
                state,
            } => EntryKind::Tool(ToolCall {
                // Only what an agent tells goes by it.
                call: CallId(0),
                tool: tool.into_tool(),
                output,
                state: match state {
                    State::Running => CallState::Running,
                    State::Ended { succeeded, took } => CallState::Ended { succeeded, took },
                    State::Stopped => CallState::Stopped,
                },
            }),
            Kind::Plan(steps) => EntryKind::Plan(steps.into_iter().map(Step::into_step).collect()),
            Kind::Approval { asked, answer } => EntryKind::Approval {
                asked: asked.into_request(),
                answer: answer.into_answer(Into::into),
            },
            Kind::Question {
                request,
                text,
                choices,
                many,
                answer,
            } => EntryKind::Question {
                asked: agent::Question {
                    request: RequestId(request),
                    text: text.into(),
                    choices: all(choices),
                    many,
                },
                answer: answer.into_answer(shared),
            },
            Kind::TurnEnd {
                outcome,
                took,
                spent,
            } => EntryKind::TurnEnd {
                outcome: match outcome {
                    Outcome::Finished => TurnOutcome::Finished,
                    Outcome::Stopped => TurnOutcome::Stopped,
                    Outcome::Failed(why) => TurnOutcome::Failed(why.into()),
                },
                took,
                spent: agent::Spent {
                    given: spent.given,
                    cached: spent.cached,
                    written: spent.written,
                    cost: spent.cost,
                    speed: spent.speed,
                },
            },
        };
        model::Entry {
            at: self.at - epoch,
            kind,
        }
    }
}

/// The end of `text`, no longer than `most`.
fn the_end(text: &str, most: usize) -> &str {
    let from = text.len().saturating_sub(most);
    &text[text.ceil_char_boundary(from)..]
}

impl<T> Answer<T> {
    fn of<M>(answer: &model::Answer<M>, given: impl Fn(&M) -> T) -> Self {
        match answer {
            model::Answer::Awaited => Self::Awaited,
            model::Answer::Given(answer) => Self::Given(given(answer)),
            model::Answer::Withdrawn => Self::Withdrawn,
        }
    }

    fn into_answer<M>(self, given: impl Fn(T) -> M) -> model::Answer<M> {
        match self {
            Self::Awaited => model::Answer::Awaited,
            Self::Given(answer) => model::Answer::Given(given(answer)),
            Self::Withdrawn => model::Answer::Withdrawn,
        }
    }
}

impl Asked {
    pub(crate) fn of(asked: &ApprovalRequest) -> Self {
        Self {
            request: asked.request.0,
            tool: Tool::of(&asked.tool),
            reason: asked.reason.to_string(),
            always: asked.always,
        }
    }

    pub(crate) fn into_request(self) -> ApprovalRequest {
        ApprovalRequest {
            request: RequestId(self.request),
            call: None,
            tool: self.tool.into_tool(),
            reason: self.reason.into(),
            always: self.always,
        }
    }
}

impl Step {
    fn of(step: &agent::PlanStep) -> Self {
        Self {
            text: step.text.to_string(),
            state: match step.state {
                agent::StepState::Waiting => Progress::Waiting,
                agent::StepState::Doing => Progress::Doing,
                agent::StepState::Done => Progress::Done,
            },
        }
    }

    fn into_step(self) -> agent::PlanStep {
        agent::PlanStep {
            text: self.text.into(),
            state: match self.state {
                Progress::Waiting => agent::StepState::Waiting,
                Progress::Doing => agent::StepState::Doing,
                Progress::Done => agent::StepState::Done,
            },
        }
    }
}

impl Tool {
    fn of(tool: &agent::Tool) -> Self {
        let diffs = |files: &[FileDiff]| files.iter().map(Diff::of).collect();
        match tool {
            agent::Tool::Command { line } => Self::Command(line.to_string()),
            agent::Tool::Read { path, lines } => Self::Read {
                path: path.to_string(),
                lines: *lines,
            },
            agent::Tool::Search { query, path, found } => Self::Search {
                query: query.to_string(),
                path: path.to_string(),
                found: *found,
            },
            agent::Tool::Edit(files) => Self::Edit(diffs(files)),
            agent::Tool::Write(files) => Self::Write(diffs(files)),
            agent::Tool::Other { name, about } => Self::Other {
                name: name.to_string(),
                about: about.to_string(),
            },
            agent::Tool::Brought(brought) => Self::Brought {
                files: brought.files.to_string(),
                mark: brought.mark.to_string(),
                why: brought.why.to_string(),
            },
        }
    }

    fn into_tool(self) -> agent::Tool {
        let diffs = |files: Vec<Diff>| files.into_iter().map(Diff::into_diff).collect();
        match self {
            Self::Command(line) => agent::Tool::Command { line: line.into() },
            Self::Read { path, lines } => agent::Tool::Read {
                path: path.into(),
                lines,
            },
            Self::Search { query, path, found } => agent::Tool::Search {
                query: query.into(),
                path: path.into(),
                found,
            },
            Self::Edit(files) => agent::Tool::Edit(diffs(files)),
            Self::Write(files) => agent::Tool::Write(diffs(files)),
            Self::Other { name, about } => agent::Tool::Other {
                name: name.into(),
                about: about.into(),
            },
            Self::Brought { files, mark, why } => agent::Tool::Brought(Brought {
                files: files.into(),
                mark: mark.into(),
                why: why.into(),
            }),
        }
    }
}

impl Diff {
    fn of(diff: &FileDiff) -> Self {
        let lines = diff.lines.iter().map(|line| {
            let change = match line.change {
                agent::Change::Same => Change::Same,
                agent::Change::Added => Change::Added,
                agent::Change::Removed => Change::Removed,
            };
            (change, line.number, line.text.to_string())
        });
        Self {
            path: diff.path.to_string(),
            added: diff.added,
            removed: diff.removed,
            lines: lines.collect(),
        }
    }

    fn into_diff(self) -> FileDiff {
        let lines = self.lines.into_iter().map(|(change, number, text)| {
            let change = match change {
                Change::Same => agent::Change::Same,
                Change::Added => agent::Change::Added,
                Change::Removed => agent::Change::Removed,
            };
            agent::DiffLine {
                change,
                number,
                text: text.into(),
            }
        });
        FileDiff {
            path: self.path.into(),
            added: self.added,
            removed: self.removed,
            lines: lines.collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HERE: Millis = 1_700_000_000_000;
    const THERE: Millis = HERE + 5_000;

    /// As it is on the phone, which started 5 seconds later.
    fn over_the_line(entry: Entry) -> model::Entry {
        let line = serde_json::to_string(&entry).unwrap();
        let entry: Entry = serde_json::from_str(&line).unwrap();
        entry.into_entry(THERE)
    }

    #[test]
    fn every_entry_of_every_thread_is_on_the_phone_what_it_is_on_the_computer() {
        let world = crate::testing::world();
        let entries = world.threads.values().flat_map(|of| of.conversation.iter());
        let mut kinds = std::collections::HashSet::new();
        for (_, entry) in entries {
            kinds.insert(std::mem::discriminant(&entry.kind));
            let there = over_the_line(Entry::of(entry, HERE));
            assert_eq!(there.at + THERE, entry.at + HERE);
            let told = |entry: &model::Entry| {
                let mut told = entry.as_told();
                told.at = 0;
                // Only the agent goes by the call that waits.
                if let EntryKind::Approval { asked, .. } = &mut told.kind {
                    asked.call = None;
                }
                told
            };
            assert_eq!(told(&there), told(entry));
        }
        assert!(kinds.len() >= 7, "{}", kinds.len());
    }

    #[test]
    fn what_a_later_app_tells_has_its_place_and_what_it_wants_is_answered() {
        use crate::remote::wire::{Act, Said, ToComputer};
        let told = r#"{"thread": 1, "length": 2, "entries": [
            [0, {"at": 5, "kind": {"dance": {"steps": 3}}}],
            [1, {"at": 5, "kind": {"assistant": {"text": "So.", "streaming": false}}}]]}"#;
        let said: Said = serde_json::from_str(told).unwrap();
        assert_eq!(said.entries[0].1.kind, Kind::Printed(UNKNOWN.to_owned()));
        assert!(matches!(said.entries[1].1.kind, Kind::Assistant { .. }));
        let told = r#"{"do": {"number": 7, "run": 1, "what": {"dance": {"thread": 1}}}}"#;
        let ToComputer::Do { number, what, .. } = serde_json::from_str(told).unwrap() else {
            panic!("it is heard");
        };
        assert_eq!((number, what), (7, Act::Unknown));
    }

    #[test]
    fn a_light_entry_says_how_much_is_missing_and_what_waits_misses_nothing() {
        let printed = |output: String| {
            let tool = agent::Tool::Write([FileDiff::written("a.rs", "one\ntwo")].into());
            Entry::of(
                &model::Entry {
                    at: 0,
                    kind: EntryKind::Tool(ToolCall {
                        call: CallId(7),
                        tool,
                        output,
                        state: CallState::Running,
                    }),
                },
                HERE,
            )
        };
        let light = printed("é".repeat(1_000)).light();
        assert_eq!(light.left_out, 2_000 + 8);
        let EntryKind::Tool(call) = over_the_line(light).kind else {
            panic!("it is still a tool");
        };
        let [file] = call.tool.files() else {
            panic!("it still tells which file");
        };
        assert_eq!((file.added, file.lines.len(), call.output.len()), (2, 0, 0));
        // Never more than so much, and its end.
        let most = printed("é".repeat(MOST_PRINTED));
        let Kind::Tool { output, .. } = most.kind else {
            unreachable!()
        };
        assert!(output.len() <= MOST_PRINTED && output.starts_with('é'));

        let asked = ApprovalRequest {
            request: RequestId(3),
            call: Some(CallId(1)),
            tool: agent::Tool::Edit([FileDiff::written("a.rs", &"x\n".repeat(300))].into()),
            reason: "r".repeat(5_000).into(),
            always: true,
        };
        let kind = EntryKind::Approval {
            asked,
            answer: model::Answer::Awaited,
        };
        let whole = Entry::of(&model::Entry { at: 0, kind }, HERE);
        assert_eq!(whole.clone().light(), whole);
    }
}
