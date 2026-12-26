//! What is said over the app's socket: what it can be asked, and what it
//! tells. The names in it are those `618code --json` prints, so scripts of the
//! user's hang on them: one may be added, none renamed.
//!
//! A [`Request`] is all that can be asked, whoever asks. Nothing in it allows
//! or denies what an agent asks for, answers a question, or changes a setting,
//! a profile or a permission.

#[cfg(any(test, unix))]
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent::{Agent, Effort, Permission};
use crate::model::settings::Sending;

/// What the app that runs can be asked for. A thread is named by its number,
/// or by how its title begins.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub(crate) enum Request {
    /// Its windows are to be there, and in front, with the thread. It tells
    /// [`One`] of that, or nothing.
    Open {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<String>,
    },
    /// The user's threads, out of the way or not, the archived ones too if
    /// `all`: [`List`].
    List {
        #[serde(default)]
        all: bool,
    },
    /// How a thread is: [`One`]. Without one, how the app is: [`Whole`].
    Status {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<String>,
    },
    /// The thread is to be told this, in the way of Settings or in this one:
    /// [`Sent`].
    Send {
        thread: String,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        way: Option<Sending>,
    },
    /// The thread of this number is to come to rest, with its subagents, or to
    /// need the user: [`One`], and not before that. Who asks keeps the connection open.
    Wait { thread: u32 },
    /// A code is to be there that pairs a phone, for ten minutes: [`Pairing`].
    /// Only the user is told one.
    Pair,
}

/// The answer to one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Answer {
    pub(super) ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) why: Option<Why>,
    /// What was asked for, where that is something.
    #[serde(default, skip_serializing_if = "Value::is_null")]
    told: Value,
}

impl Answer {
    pub(super) fn told(told: &impl Serialize) -> Self {
        match serde_json::to_value(told) {
            Ok(told) => Self {
                ok: true,
                error: None,
                why: None,
                told,
            },
            Err(error) => Self::refused(&error),
        }
    }

    pub(super) fn refused(error: &dyn std::fmt::Display) -> Self {
        Refusal::new(Why::Refused, error.to_string()).into()
    }

    /// What it tells, for who asked.
    #[cfg(any(test, unix))]
    pub(crate) fn read<T: DeserializeOwned>(self) -> Result<T, Refusal> {
        if self.ok {
            let other = |_| Refusal::new(Why::Refused, "The app that runs is of another version.");
            return serde_json::from_value(self.told).map_err(other);
        }
        Err(Refusal {
            why: self.why.unwrap_or_default(),
            error: self.error.unwrap_or_default(),
        })
    }
}

impl From<Refusal> for Answer {
    fn from(Refusal { why, error }: Refusal) -> Self {
        Self {
            ok: false,
            error: Some(error),
            why: Some(why),
            told: Value::Null,
        }
    }
}

/// Why something was not done, for the user and for a script.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Refusal {
    pub(crate) why: Why,
    pub(crate) error: String,
}

impl Refusal {
    pub(crate) fn new(why: Why, error: impl Into<String>) -> Self {
        let error = error.into();
        Self { why, error }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Why {
    /// No thread is called so.
    NoThread,
    /// Several are.
    SeveralThreads,
    /// The thread waits for the user, who has to answer.
    NeedsUser,
    Archived,
    /// What was to be sent is a command, not a message.
    IsCommand,
    /// An agent asked, or nobody can tell who, for what only the user does.
    OnlyUser,
    /// An agent asked, for its own thread.
    OwnThread,
    /// An agent asked, for a thread that may do more than its own.
    MorePermission,
    /// Any other reason.
    #[default]
    #[serde(other)]
    Refused,
}

/// A thread, as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Line {
    /// Its number, for good.
    pub(crate) id: u32,
    pub(crate) title: String,
    pub(crate) state: State,
    /// How its last turn ended; none while it works, and where the app has
    /// not read that yet.
    pub(crate) outcome: Option<Outcome>,
    /// What it does now, wants to do or asks, or why it failed.
    pub(crate) doing: String,
    /// Since when, in seconds of the system's clock.
    pub(crate) since: i64,
    /// It ended, and the user has not looked since.
    pub(crate) unread: bool,
    /// How many messages wait to be sent, or are on their way.
    pub(crate) queued: usize,
    /// How many of its subagents work.
    pub(crate) subagents: usize,
    pub(crate) archived: bool,
    /// The user put it out of the way: until something new happens in it, or
    /// until this time, in seconds of the system's clock.
    pub(crate) settled: bool,
    pub(crate) snoozed_until: Option<i64>,
    /// The user is not told of what is new in it.
    pub(crate) muted: bool,
    pub(crate) project: String,
    pub(crate) folder: String,
    pub(crate) agent: Agent,
    /// None where that is gone.
    pub(crate) profile: Option<String>,
    pub(crate) model: String,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    /// Nothing goes on in it, and nothing waits to be sent.
    Idle,
    /// No turn runs yet, but a message waits to begin one.
    Waiting,
    /// Its turn ended, but its subagents work, or what came of them is still
    /// to be taken in: it may go on by itself.
    Subagents,
    Running,
    NeedsApproval,
    NeedsAnswer,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Outcome {
    Finished,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct List {
    pub(crate) threads: Vec<Line>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct One {
    pub(crate) thread: Line,
    /// What its agent said last, in Markdown; none where it said nothing, or
    /// the app has not read it yet.
    pub(crate) said: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Whole {
    /// How many threads there are, without the archived ones, how many of
    /// them work and how many wait for the user.
    pub(crate) threads: usize,
    pub(crate) running: usize,
    pub(crate) needs_user: usize,
    /// A window is open.
    pub(crate) window: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Sent {
    pub(crate) went: Went,
    pub(crate) thread: Line,
}

/// What pairs a phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Pairing {
    /// As the phone takes it, scanned or pasted.
    pub(crate) code: String,
    /// It holds until then, in seconds of the system's clock.
    pub(crate) until: i64,
}

/// Where a message went.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Went {
    /// It began a turn.
    Now,
    /// It is on its way into the turn that runs. If the agent does not take
    /// it, it is queued.
    Steer,
    /// It goes out once nothing keeps it.
    Queue,
    /// The same, but the thread is at its spending limit: only the user can
    /// raise that.
    AtLimit,
}
