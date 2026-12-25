//! The boundary to the agents: everything the app asks of one
//! ([`Command`]) and everything one reports ([`Event`]). The model knows
//! nothing else of them, so what is behind it can change without a view
//! noticing. What is behind it is in [`crate::agents`], which also tells what
//! each [`Agent`] can do: whatever hangs on that asks it ([`Agent::can`],
//! [`Agent::permissions`]) and names no agent.
//!
//! After a [`Command::Stop`] an agent reports nothing more of the turn it
//! ended, unless a message was on its way into that ([`Command::Steer`]): then
//! the turn ends as the agent says, once it told what became of each.

use std::ops::AddAssign;
use std::rc::Rc;

use nsh_core::prelude::SharedString;
use serde::{Deserialize, Serialize};

use crate::speed::Speed;

/// Milliseconds since the app started; negative for what came before.
pub(crate) type Millis = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct ThreadId(pub(crate) u32);

/// Which agent answers in a thread, as its profile has it.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Default, Serialize, Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Agent {
    #[default]
    Omp,
    Pi,
}

impl Agent {
    pub(crate) const ALL: [Self; 2] = [Self::Omp, Self::Pi];
    /// The one behind what the app does itself, whatever runs the threads:
    /// it hears, thinks and speaks for Capri, and tells the usage limits.
    pub(crate) const OF_THE_APP: Self = Self::Omp;
}

/// What an agent may be able to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ability {
    /// It takes a message into the turn that runs.
    Steer,
    /// It answers a question about a thread that is not to be a part of it.
    AskOnSide,
    /// It hands work to others, and tells of them ([`Event::Subagent`]).
    Subagents,
    /// It stops, or warns, once a thread has cost so much.
    SpendingLimit,
    /// It has commands that are typed after a slash, and tells which
    /// ([`Event::Slashes`]).
    Commands,
    /// It sums the conversation up when it is told `/compact`.
    Compact,
    /// It tells what fills the model's context, part by part.
    ContextParts,
    /// Its skills and MCP servers can be seen and turned off from outside.
    ManageSkills,
    /// It tells how much is used up of the limits its models count against.
    Limits,
    /// It has a title written for its conversation, which it keeps with that
    /// ([`Command::Title`]).
    Titles,
}

/// Something the agent waits for the user to answer. The agent names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RequestId(pub(crate) u32);

impl RequestId {
    /// Of what is asked about the folder of a thread ([`Event::Brings`]), and
    /// not by its agent: there is one at most.
    pub(crate) const FOLDER: Self = Self(u32::MAX);
}

/// A call of a tool. The agent names it, once in a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct CallId(pub(crate) u32);

/// A message that is on its way into a turn. The app names it, once in a
/// thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct SteerId(pub(crate) u32);

/// How long the model thinks before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Effort {
    Off,
    Minimal,
    Low,
    #[default]
    Medium,
    High,
    XHigh,
    Max,
}

impl Effort {
    pub(crate) const ALL: [Self; 7] = [
        Self::Off,
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Minimal => "Min",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::XHigh => "XHigh",
            Self::Max => "Max",
        }
    }

    /// What the agents call it.
    pub(crate) const fn slug(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
        }
    }

    pub(crate) fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|effort| effort.slug() == slug)
    }

    /// The one of `offered` that is nearest to it, the higher of two; itself
    /// where nothing is known of what there is.
    pub(crate) fn nearest(self, offered: &[Self]) -> Self {
        let far = |of: &Self| (*of as i32 - self as i32).abs() * 2 - i32::from(*of > self);
        offered.iter().copied().min_by_key(far).unwrap_or(self)
    }
}

/// A model that can be chosen.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Offered {
    /// What names it for good: `anthropic/claude-opus-5-6`.
    pub(crate) selector: SharedString,
    pub(crate) name: SharedString,
    /// Whose it is, as it is written: "Anthropic".
    pub(crate) provider: SharedString,
    /// The tokens a conversation with it may take.
    pub(crate) context: u32,
    /// How long it can think; one that cannot has only [`Effort::Off`].
    pub(crate) efforts: Vec<Effort>,
}

/// What the agent may do without asking, the least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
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

    /// The word for it that is typed.
    pub(crate) const fn slug(self) -> &'static str {
        match self {
            Self::Ask => "ask",
            Self::Edit => "edit",
            Self::Full => "full",
        }
    }

    pub(crate) fn from_slug(slug: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|of| of.slug() == slug)
    }
}

/// What the app asks of the agent of a thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Command {
    /// What was said and done in the thread before this run of the app is
    /// to be told ([`Event::Remembered`]).
    Remember(TurnSetup),
    /// The user begins to write to it: what carries that out is to be there as it
    /// is sent, and goes again if it is not. Where it cannot be nobody is told:
    /// that is for the message. Told with [`Event::Abreast`] or, where another
    /// program went on with the conversation, [`Event::Changed`]: the agent does
    /// not begin then.
    Ready(TurnSetup),
    /// A message of the user's: a turn begins.
    Prompt {
        text: SharedString,
        /// Where the files are that go with it.
        files: Vec<SharedString>,
        setup: TurnSetup,
    },
    /// A message of the user's for the turn that runs, of an agent that can
    /// take one ([`Ability::Steer`]). What becomes of it is told once:
    /// [`Event::Steered`] or [`Event::NotSteered`].
    Steer {
        message: SteerId,
        text: SharedString,
        files: Vec<SharedString>,
    },
    /// That message is not to go into the turn, if it is not in it yet. What
    /// became of it is told as ever.
    TakeBack(SteerId),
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
    /// Something for an agent it handed work to, by that one's name.
    Subagent {
        name: SharedString,
        order: SubagentOrder,
    },
    /// Of the questions about the thread that are not to be a part of it, of
    /// an agent that answers them ([`Ability::AskOnSide`]). What comes of it is
    /// told as [`Event::Side`].
    Side(SideOrder),
    /// The user chose what it may do without asking, and it was given something
    /// else. Less than that binds at once: nothing begins with more any more, and
    /// what works with it is told of ([`Event::RunsWith`]).
    Permit(TurnSetup),
    /// The user said whether code of its folder may run, which it asked
    /// ([`Event::Brings`]).
    Trust(Trust),
    /// The user is done with the thread.
    Leave,
    /// It is to tell what fills the model's context, of an agent that can
    /// ([`Ability::ContextParts`]). It is told once: [`Event::ContextTold`].
    TellContext(TurnSetup),
    /// It is to have a title written for the conversation, by what was said so
    /// far, of an agent that can ([`Ability::Titles`]). What comes of it is
    /// told as [`Event::Titled`], and nothing where nothing does.
    Title,
}

/// What the app asks of an agent that another one handed work to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SubagentOrder {
    /// All it says and does is to be told: what it did so far
    /// ([`Event::Remembered`]), then the rest as it goes on.
    Follow,
    /// Nobody looks at it any more.
    Leave,
    /// A message of the user's, to be read while it works.
    Tell(SharedString),
    /// It is to end now. The one that started it goes on.
    Stop,
}

/// What the app asks of an agent beside its thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SideOrder {
    /// What was asked before is to be told ([`Event::Remembered`]).
    Remember(TurnSetup),
    /// A question: a turn of its own, which goes on from the last one. There
    /// is none under way.
    Ask {
        question: SharedString,
        files: Vec<SharedString>,
        setup: TurnSetup,
    },
    /// The answer is to end now.
    Stop,
}

/// What a turn runs with.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TurnSetup {
    pub(crate) agent: Agent,
    /// The folder the agent works in.
    pub(crate) folder: SharedString,
    /// What the agent knows the conversation by; none before it has one.
    pub(crate) session: Option<SharedString>,
    /// The model's selector; empty for the agent's own default.
    pub(crate) model: SharedString,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
    /// None where the agent knows no such thing ([`Ability::SpendingLimit`]).
    pub(crate) limits: Limits,
    /// What the user said of the code that the folder brings, if anything.
    pub(crate) trust: Option<Trust>,
}

/// What a thread may cost, with all that works for it, in dollars. Each is
/// none where nothing comes of it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Limits {
    /// The user is told once it cost so much.
    pub(crate) warn: Option<f64>,
    /// Nothing more is asked of a model from here on.
    pub(crate) stop: Option<f64>,
}

/// A command and the thread it is for.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Order {
    pub(crate) thread: ThreadId,
    pub(crate) command: Command,
}

/// What an agent tells.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Event {
    /// What it knows the conversation by from now on.
    SessionNamed(SharedString),
    /// The title its conversation has, in one line: one that was written now, or
    /// that it had before this run of the app.
    Titled(SharedString),
    /// The model it runs, by its selector, where it was given none.
    ModelNamed(SharedString),
    /// What its process may do without asking, and cost, as that is less from
    /// now on: what still works in it has that until it ends. The same as one
    /// begins that no message began. None as there is none any more: the next one
    /// gets what is chosen then.
    RunsWith(Option<(Permission, Limits)>),
    /// Nothing runs for the thread, and all that was said in it was told. Another
    /// program may go on with it from now on.
    Rests,
    /// The answer to [`Command::Ready`]: what was told is all that was said.
    Abreast,
    /// The other: more was said, it went on from an earlier place, or that cannot
    /// be told, as of one that once went on in another file.
    Changed,
    /// The answer to [`Command::Remember`], or why there is none.
    Remembered(Result<Vec<Past>, SharedString>),
    /// What can be typed after a slash in the thread's folder, each time
    /// that may be something else.
    Slashes(Slashes),
    /// The folder brings code that would run as the agent starts there, and the
    /// user said nothing to that yet: it does not start before
    /// [`Command::Trust`]. Told anew with all that waits for it.
    Brings(Brought),
    /// It began a turn by itself: something it left running ended.
    Woke,
    /// It took the message, which is a part of the turn from here on. After a
    /// turn that ended it begins one of its own.
    Steered(SteerId),
    /// It did not take the message, and will not.
    NotSteered(SteerId),
    /// What began the turn went to the model in other words, in a message of
    /// this time: a past has it so.
    Reworded {
        at: Millis,
    },
    /// The message that began the turn, which now ends, never came to the
    /// conversation: the agent keeps nothing of it.
    NotTaken,
    /// What a command that the agent carried out itself has to say, whole.
    Printed(String),
    /// It made room in the model's context.
    MadeRoom(MadeRoom),
    /// More of what it thinks; the first one begins a thought.
    ThinkingChunk(String),
    /// More of what it says; the first one begins a message.
    TextChunk(String),
    /// The thought or the message is whole.
    TextEnded,
    ToolStarted {
        call: CallId,
        tool: Tool,
    },
    /// More is known of what the tool does, or of what came of it.
    ToolChanged {
        call: CallId,
        tool: Tool,
    },
    /// What the tool printed or read so far, all of it.
    ToolOutput {
        call: CallId,
        output: String,
    },
    ToolEnded {
        call: CallId,
        succeeded: bool,
    },
    /// The turn's plan, whole, each time it changes.
    PlanChanged(Vec<PlanStep>),
    /// It waits until this is decided. It may ask for several at once.
    ApprovalAsked(ApprovalRequest),
    /// It waits until this is answered.
    QuestionAsked(Question),
    /// It no longer waits for the answer to this.
    Withdrawn(RequestId),
    /// What it does that shows nowhere else: it tries again, or makes room.
    Doing(SharedString),
    /// How much of the model's context the thread takes, in tokens.
    ContextChanged {
        used: u32,
    },
    /// News of an agent it handed work to, whose name is given once in a
    /// thread. Those that this one hands work to in turn are told of in the
    /// same way: as the thread's.
    Subagent {
        name: SharedString,
        news: News,
    },
    /// What is told of the questions beside the thread: what was asked before,
    /// or how the last one is answered and ends.
    Side(Box<Self>),
    /// The thread cost as much as the user wants to be told of.
    LimitNear,
    /// It cost as much as the process it has may let it, and `spent` where that
    /// is known: its turn ends for that, as it tells next. After
    /// [`Event::NotTaken`] the message was not even taken in, and there is no
    /// turn to end. In [`Event::Side`] a question on the side came to it, and a
    /// turn that runs goes on.
    LimitReached {
        spent: Option<f64>,
    },
    /// What one more request of the turn to its model took.
    Spent(Spent),
    TurnEnded(TurnOutcome),
    /// The answer to [`Command::TellContext`], or why there is none.
    ContextTold(Result<ContextParts, SharedString>),
}

/// What fills the model's context in a thread, as its agent counts it.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct ContextParts {
    /// The tokens the model's context has room for.
    pub(crate) room: u32,
    /// Those there are any tokens of, by name.
    pub(crate) parts: Vec<(SharedString, u32)>,
    /// The tokens that are to stay free: before they are used the agent sums
    /// the conversation up.
    pub(crate) kept_free: u32,
    /// Why the sum may be another than what the last request took
    /// ([`Event::ContextChanged`]), in a sentence.
    pub(crate) counts: &'static str,
}

impl ContextParts {
    pub(crate) fn used(&self) -> u32 {
        self.parts.iter().map(|(_, tokens)| tokens).sum()
    }

    /// The tokens there are left before the agent sums up.
    pub(crate) fn free(&self) -> u32 {
        self.room.saturating_sub(self.used() + self.kept_free)
    }
}

/// What an agent goes on with after its conversation was summed up.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct MadeRoom {
    /// The tokens the conversation took of the model's context, and those
    /// it takes since, where that is known.
    pub(crate) before: u32,
    pub(crate) after: Option<u32>,
    /// In Markdown.
    pub(crate) summary: SharedString,
}

/// What can be typed after a slash in a message to an agent.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Slashes {
    pub(crate) offered: Vec<Slash>,
}

/// What the agent knows too and is not to be told, as the app does not hear
/// of what it changes: the names of it, and what to do instead.
pub(crate) type Refused = &'static [(&'static [&'static str], &'static str)];

/// What the names of skills begin with.
pub(crate) const SKILLS: &str = "skill:";

/// The name of the command `text` begins with, without its slash, and what
/// follows it; empty where it begins with none. A name ends at a colon as it
/// does at white space, but for a skill's. The agents have that as JavaScript
/// does, and what is one name to them is to be one here.
pub(crate) fn command_in(text: &str) -> (&str, &str) {
    let Some(text) = text.strip_prefix('/') else {
        return ("", "");
    };
    let is_skill = text.starts_with(SKILLS);
    let is_space = |letter: char| match letter {
        '\u{feff}' => true,
        '\u{85}' => false,
        _ => letter.is_whitespace(),
    };
    let ends = |letter: char| is_space(letter) || (letter == ':' && !is_skill);
    text.split_once(ends).unwrap_or((text, ""))
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Slash {
    pub(crate) name: SharedString,
    /// What it does, in a line.
    pub(crate) about: SharedString,
    /// What may follow it; empty for nothing.
    pub(crate) takes: SharedString,
    pub(crate) skill: bool,
}

/// What requests to a model took. The one that was under way as the user
/// stopped a turn is missing, as nothing more is told of that turn; a past
/// may have it.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Spent {
    /// The tokens the model was given. Each request gives it the whole
    /// conversation again, so what a turn of five was given has it five
    /// times.
    pub(crate) given: u64,
    /// How many of those it had in its cache.
    pub(crate) cached: u64,
    /// The tokens it wrote, its thoughts among them.
    pub(crate) written: u64,
    /// In dollars; 0 where nobody says.
    pub(crate) cost: f64,
    /// Of those whose agent tells their time, and that were not cut off.
    pub(crate) speed: Speed,
}

impl AddAssign for Spent {
    fn add_assign(&mut self, more: Self) {
        self.given += more.given;
        self.cached += more.cached;
        self.written += more.written;
        self.cost += more.cost;
        self.speed += more.speed;
    }
}

/// What is told of an agent that another one handed work to.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum News {
    /// It works from now on. One that ended may begin again.
    Began,
    /// What it is to do, each time more of that is known.
    Tasked(Task),
    /// It has this message of the user's.
    Told(SharedString),
    /// It does not get this one, and why.
    Refused {
        text: SharedString,
        why: SharedString,
    },
    /// A tool of its ended, followed or not: files may be others now.
    Used,
    /// What it says and does, while it is followed. That its turn ended is
    /// told in any case.
    Did(Box<Event>),
}

/// What an agent is to do for another.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Task {
    /// In a few words; empty while nobody found them.
    pub(crate) about: SharedString,
    /// As it was given.
    pub(crate) whole: SharedString,
}

/// Something of a conversation's past.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Past {
    Prompt {
        at: Millis,
        text: SharedString,
    },
    /// The user was asked, and answered.
    Answered {
        at: Millis,
        question: SharedString,
        answer: SharedString,
    },
    Event {
        at: Millis,
        event: Event,
    },
}

/// An event, whose it is and when it came.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Report {
    pub(crate) thread: ThreadId,
    pub(crate) at: Millis,
    pub(crate) event: Event,
}

/// What a tool is called with, and what is known of what came of it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tool {
    Command {
        line: SharedString,
    },
    Read {
        path: SharedString,
        /// The first and the last line it read, of a file.
        lines: Option<(u32, u32)>,
    },
    Search {
        query: SharedString,
        /// Where; empty for everywhere.
        path: SharedString,
        found: Option<u32>,
    },
    /// Changes files, each with what is known of its change.
    Edit(Rc<[FileDiff]>),
    /// Writes whole files.
    Write(Rc<[FileDiff]>),
    /// Any other, by its name.
    Other {
        name: SharedString,
        about: SharedString,
    },
    /// The code that the folder brings, as the agent starts there.
    Brought(Brought),
}

impl Tool {
    /// What it does, as the row of a finished call begins.
    pub(crate) const fn verb(&self) -> &'static str {
        match self {
            Self::Command { .. } | Self::Brought(_) => "Ran",
            Self::Read { .. } => "Read",
            Self::Search { .. } => "Searched",
            Self::Edit(_) => "Edited",
            Self::Write(_) => "Wrote",
            Self::Other { .. } => "Used",
        }
    }

    /// The same while it runs.
    pub(crate) const fn doing(&self) -> &'static str {
        match self {
            Self::Command { .. } | Self::Brought(_) => "Running",
            Self::Read { .. } => "Reading",
            Self::Search { .. } => "Searching",
            Self::Edit(_) => "Editing",
            Self::Write(_) => "Writing",
            Self::Other { .. } => "Using",
        }
    }

    /// What it does it to: a command line, a path, what is looked for.
    pub(crate) fn target(&self) -> SharedString {
        match self {
            Self::Command { line } => line.clone(),
            Self::Read { path, .. } => path.clone(),
            Self::Search { query, .. } => query.clone(),
            Self::Edit(files) | Self::Write(files) => match &files[..] {
                [] => "files".into(),
                [file] => file.path.clone(),
                [file, more @ ..] => format!("{} and {} more", file.path, more.len()).into(),
            },
            Self::Other { name, .. } => name.clone(),
            Self::Brought(_) => "the folder's own code".into(),
        }
    }

    /// Whether files may be others once it ended.
    pub(crate) const fn changes_files(&self) -> bool {
        !matches!(self, Self::Read { .. } | Self::Search { .. })
    }

    /// The files it changes.
    pub(crate) fn files(&self) -> &[FileDiff] {
        match self {
            Self::Edit(files) | Self::Write(files) => files,
            _ => &[],
        }
    }
}

/// Why an agent did not tell what it was asked.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Untold {
    /// The user has to say first whether code of the folder may run.
    Brings(Brought),
    Failed(String),
}

/// Code in a folder that an agent would run by itself as it starts there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Brought {
    /// What it is, each file or folder in a line.
    pub(crate) files: SharedString,
    /// Tells it from what is there once any of it changed.
    pub(crate) mark: SharedString,
    /// What comes of an answer.
    pub(crate) why: SharedString,
}

impl Brought {
    /// As the user is asked about it.
    pub(crate) fn asked(self) -> ApprovalRequest {
        ApprovalRequest {
            request: RequestId::FOLDER,
            call: None,
            reason: self.why.clone(),
            tool: Tool::Brought(self),
            always: false,
        }
    }
}

/// What the user said to that: it holds for nothing else.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Trust {
    /// It may run.
    pub(crate) runs: bool,
    pub(crate) mark: String,
}

/// What an edit changed in a file.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct FileDiff {
    pub(crate) path: SharedString,
    pub(crate) added: u32,
    pub(crate) removed: u32,
    /// No more than [`FileDiff::MOST_LINES`] of them.
    pub(crate) lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DiffLine {
    pub(crate) change: Change,
    /// Its number in the file: the old one of a removed line, else the new;
    /// 0 for what is no line of it.
    pub(crate) number: u32,
    pub(crate) text: SharedString,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum Change {
    #[serde(rename = "=")]
    Same,
    #[serde(rename = "+")]
    Added,
    #[serde(rename = "-")]
    Removed,
}

impl FileDiff {
    /// The most lines it keeps to be shown: each is drawn, seen or not.
    const MOST_LINES: usize = 400;

    pub(crate) fn new(path: SharedString, mut lines: Vec<DiffLine>) -> Self {
        let count = |change| lines.iter().filter(|line| line.change == change).count() as u32;
        let (added, removed) = (count(Change::Added), count(Change::Removed));
        let left = lines.len().saturating_sub(Self::MOST_LINES);
        if left > 0 {
            lines.truncate(Self::MOST_LINES);
            lines.push(DiffLine {
                change: Change::Same,
                number: 0,
                text: format!("\u{2026} {left} more lines").into(),
            });
        }
        Self {
            path,
            added,
            removed,
            lines,
        }
    }

    /// A file of which only the name is known yet.
    pub(crate) fn named(path: impl Into<SharedString>) -> Self {
        Self::new(path.into(), Vec::new())
    }

    /// A file that is written whole.
    pub(crate) fn written(path: impl Into<SharedString>, contents: &str) -> Self {
        let lines = contents.lines().zip(1..).map(|(text, number)| DiffLine {
            change: Change::Added,
            number,
            text: text.to_owned().into(),
        });
        Self::new(path.into(), lines.collect())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PlanStep {
    pub(crate) text: SharedString,
    pub(crate) state: StepState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum StepState {
    Waiting,
    Doing,
    Done,
}

/// What the agent may not do before the user says so.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ApprovalRequest {
    pub(crate) request: RequestId,
    /// The call that waits for it: what is learned of that call
    /// ([`Event::ToolChanged`]) is so of what is asked for.
    pub(crate) call: Option<CallId>,
    pub(crate) tool: Tool,
    /// Why it is asked for, in a sentence, where there is more to say.
    pub(crate) reason: SharedString,
    /// It can be allowed for good.
    pub(crate) always: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Decision {
    #[serde(rename = "once")]
    AllowOnce,
    /// This and everything of its kind in the thread from now on.
    #[serde(rename = "always")]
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
    /// Several may be picked: the answer has a line for each.
    pub(crate) many: bool,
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
    /// As it is written: "Anthropic".
    pub(crate) provider: SharedString,
    pub(crate) windows: Vec<UsageWindow>,
}

/// A limit that starts over after a while.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct UsageWindow {
    /// What its provider calls it: "Claude 7 Day (Fable)".
    pub(crate) label: SharedString,
    /// How long it lasts: "7 day".
    pub(crate) lasts: SharedString,
    /// What the models it is for have in their names, the one it is called
    /// after first; none where it is for all of its provider's.
    pub(crate) models: Vec<SharedString>,
    /// From 0 to 1.
    pub(crate) used: f32,
    /// When it starts over, where that is known.
    pub(crate) resets_at: Option<Millis>,
    /// How long it lasts, where that is told in more than words.
    pub(crate) length: Option<Millis>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_file_keeps_its_count_and_not_all_of_its_lines() {
        let diff = FileDiff::written("a.txt", &"line\n".repeat(1_000));
        assert_eq!(diff.added, 1_000);
        assert_eq!(diff.lines.len(), FileDiff::MOST_LINES + 1);
        let last = diff.lines.last().unwrap();
        assert_eq!(last.text.as_str(), "\u{2026} 600 more lines");
        assert_eq!(last.number, 0);
    }

    #[test]
    fn an_effort_a_model_lacks_becomes_the_nearest_it_has() {
        use Effort::{High, Low, Max, Medium, Off};
        assert_eq!(Medium.nearest(&[Off, Low, High, Max]), High);
        assert_eq!(Max.nearest(&[Off, Low, High]), High);
        assert_eq!(High.nearest(&[Off]), Off);
        assert_eq!(High.nearest(&[]), High);
    }
    #[test]
    fn a_name_ends_where_the_agents_end_it() {
        // What `\s` matches in JavaScript: OMP's own commands end there, or at
        // a colon. Pi ends a template's there, and an extension's command, as
        // OMP does too, at a space alone.
        let mut ends: Vec<char> = "\t\n\u{b}\u{c}\r \u{a0}\u{1680}\u{2028}\u{2029}\u{202f}\u{205f}\
                                   \u{3000}\u{feff}"
            .chars()
            .chain('\u{2000}'..='\u{200a}')
            .collect();
        ends.push(':');
        for letter in '\0'..=char::MAX {
            let text = format!("/move{letter}/../tmp");
            let (name, _) = command_in(&text);
            assert_eq!(name == "move", ends.contains(&letter), "{letter:?}");
        }
    }
}
