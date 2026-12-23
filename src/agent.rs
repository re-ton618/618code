//! The boundary to the agents: everything the app asks of one
//! ([`Command`]) and everything one reports ([`Event`]). The model knows
//! nothing else of them, so what is behind it can change without a view
//! noticing.
//!
//! An adapter (ACP, a CLI's JSON) offers [`crate::store`] three functions:
//!
//! - `order(now, order)`: takes a command for a thread. After a
//!   [`Command::Stop`] it reports nothing more of the turn it ended;
//! - `due()`: when it next has something to report, if it knows. One that
//!   reads a pipe wakes the store ([`Store::wake`]) instead;
//! - `collect(now, reports)`: gives up everything reported until `now`.
//!   The store calls it at most once a frame, for all threads together.
//!
//! [`Store::wake`]: crate::store::Store::wake

use std::rc::Rc;

use nsh_core::prelude::SharedString;

/// Milliseconds since the app started; negative for what came before.
pub(crate) type Millis = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ThreadId(pub(crate) u32);

/// Something the agent waits for the user to answer. The agent names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RequestId(pub(crate) u32);

/// A call of a tool. The agent names it, once in a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CallId(pub(crate) u32);

/// Whose models a profile runs, and whose limits it uses up.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Provider {
    Anthropic,
    Google,
    OpenAi,
}

impl Provider {
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Anthropic => "Anthropic",
            Self::Google => "Google",
            Self::OpenAi => "OpenAI",
        }
    }
}

/// How long the model thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Effort {
    Low,
    #[default]
    Medium,
    High,
}

impl Effort {
    pub(crate) const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

/// What the agent may do without asking.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Permission {
    /// Reads; edits and commands are asked for.
    #[default]
    Ask,
    /// Reads and edits; commands are asked for.
    Edit,
    /// Everything.
    Full,
}

impl Permission {
    pub(crate) const ALL: [Self; 3] = [Self::Ask, Self::Edit, Self::Full];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Ask => "Ask first",
            Self::Edit => "Accept edits",
            Self::Full => "Full access",
        }
    }
}

/// What the app asks of the agent of a thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    /// A message of the user's: a turn begins.
    Prompt {
        text: SharedString,
        setup: TurnSetup,
    },
    /// The turn is to end now, whatever it waits for.
    Stop,
    /// The answer to an [`ApprovalRequest`].
    Decide {
        request: RequestId,
        decision: Decision,
    },
    /// The answer to a [`Question`].
    Reply {
        request: RequestId,
        text: SharedString,
    },
}

/// What a turn runs with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TurnSetup {
    /// The folder the agent works in.
    pub(crate) folder: SharedString,
    pub(crate) provider: Provider,
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
}

/// A command and the thread it is for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Order {
    pub(crate) thread: ThreadId,
    pub(crate) command: Command,
}

/// What an agent tells while it works.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// More of what it thinks; the first one begins a thought.
    ThinkingChunk(String),
    /// More of what it says; the first one begins a message.
    TextChunk(String),
    ToolStarted {
        call: CallId,
        tool: Tool,
    },
    /// More of what the tool printed or read.
    ToolOutput {
        call: CallId,
        chunk: String,
    },
    ToolEnded {
        call: CallId,
        succeeded: bool,
    },
    /// The turn's plan, whole, each time it changes.
    PlanChanged(Vec<PlanStep>),
    /// It waits until this is decided.
    ApprovalAsked(ApprovalRequest),
    /// It waits until this is answered.
    QuestionAsked(Question),
    /// How much of the model's context the thread takes, in tokens.
    ContextChanged {
        used: u32,
    },
    /// What is left of a provider's limits.
    UsageChanged(Usage),
    TurnEnded(TurnOutcome),
}

/// An event, whose it is and when it came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Report {
    pub(crate) thread: ThreadId,
    pub(crate) at: Millis,
    pub(crate) event: Event,
}

/// What a tool is called with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tool {
    Command {
        line: SharedString,
    },
    Read {
        path: SharedString,
        /// The first and the last line it read.
        lines: (u32, u32),
    },
    Search {
        query: SharedString,
        path: SharedString,
    },
    Edit(FileDiff),
}

impl Tool {
    /// What it does, as the row of a finished call begins.
    pub(crate) const fn verb(&self) -> &'static str {
        match self {
            Self::Command { .. } => "Ran",
            Self::Read { .. } => "Read",
            Self::Search { .. } => "Searched",
            Self::Edit(_) => "Edited",
        }
    }

    /// The same while it runs.
    pub(crate) const fn doing(&self) -> &'static str {
        match self {
            Self::Command { .. } => "Running",
            Self::Read { .. } => "Reading",
            Self::Search { .. } => "Searching",
            Self::Edit(_) => "Editing",
        }
    }

    /// What it does it to: a command line, a path, what is looked for.
    pub(crate) fn target(&self) -> &SharedString {
        match self {
            Self::Command { line } => line,
            Self::Read { path, .. } => path,
            Self::Search { query, .. } => query,
            Self::Edit(diff) => &diff.path,
        }
    }
}

/// What an edit changed in a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FileDiff {
    pub(crate) path: SharedString,
    pub(crate) added: u32,
    pub(crate) removed: u32,
    /// Shared: the approval of an edit and its call show the same lines.
    pub(crate) lines: Rc<[DiffLine]>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct DiffLine {
    pub(crate) change: Change,
    /// Its number in the file: the old one of a removed line, else the new.
    pub(crate) number: u32,
    pub(crate) text: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Change {
    Same,
    Added,
    Removed,
}

impl FileDiff {
    /// The diff of the lines of `patch`, the first of which is line `from`
    /// of `path`: a line that begins with `+` was added, with `-` removed,
    /// with a space neither.
    pub(crate) fn parse(path: &str, from: u32, patch: &str) -> Self {
        let (mut old, mut new) = (from, from);
        let lines: Rc<[DiffLine]> = patch
            .lines()
            .map(|line| {
                let (change, text) = match line.as_bytes().first() {
                    Some(b'+') => (Change::Added, &line[1..]),
                    Some(b'-') => (Change::Removed, &line[1..]),
                    Some(b' ') => (Change::Same, &line[1..]),
                    _ => (Change::Same, line),
                };
                let number = if change == Change::Removed { old } else { new };
                old += u32::from(change != Change::Added);
                new += u32::from(change != Change::Removed);
                DiffLine {
                    change,
                    number,
                    text: SharedString::from(text.to_owned()),
                }
            })
            .collect();
        let count = |change| lines.iter().filter(|line| line.change == change).count() as u32;
        Self {
            path: SharedString::from(path.to_owned()),
            added: count(Change::Added),
            removed: count(Change::Removed),
            lines,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlanStep {
    pub(crate) text: SharedString,
    pub(crate) state: StepState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StepState {
    Waiting,
    Doing,
    Done,
}

/// What the agent may not do before the user says so.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ApprovalRequest {
    pub(crate) request: RequestId,
    pub(crate) tool: Tool,
    /// Why it wants to, in a sentence.
    pub(crate) reason: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Decision {
    AllowOnce,
    /// This and everything of its kind in the thread from now on.
    AllowAlways,
    Deny,
}

/// What the agent cannot decide for itself.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Question {
    pub(crate) request: RequestId,
    pub(crate) text: SharedString,
    /// Answers to pick from; any other may be typed.
    pub(crate) choices: Vec<SharedString>,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum TurnOutcome {
    Finished,
    /// By the user.
    Stopped,
    /// What went wrong.
    Failed(SharedString),
}

/// How much of a provider's limits is used up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Usage {
    pub(crate) provider: Provider,
    pub(crate) windows: Vec<UsageWindow>,
}

/// A limit that starts over after a while.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UsageWindow {
    /// How long it lasts: "5 hours".
    pub(crate) label: SharedString,
    /// From 0 to 1.
    pub(crate) used: f32,
    pub(crate) resets_at: Millis,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_patch_numbers_its_lines_by_the_file_they_are_in() {
        let diff = FileDiff::parse("a.rs", 10, " one\n-two\n+2\n+3\n four");
        assert_eq!((diff.added, diff.removed), (2, 1));
        let numbers: Vec<_> = diff
            .lines
            .iter()
            .map(|line| (line.change, line.number, line.text.as_str()))
            .collect();
        assert_eq!(
            numbers,
            [
                (Change::Same, 10, "one"),
                (Change::Removed, 11, "two"),
                (Change::Added, 11, "2"),
                (Change::Added, 12, "3"),
                (Change::Same, 13, "four"),
            ]
        );
    }
}
