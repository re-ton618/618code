//! What a phone and the computer tell each other, in the order it is told, as
//! JSON. The types are the line's own and not the model's, but for the plain ones,
//! which say what they are called here: either app can change without the other. A
//! field that is new has a default, and what one does not know it passes over.
//!
//! Every time is the system clock's, in milliseconds, as each app counts its own
//! from when it started. A thread, a project and an entry go by their numbers on
//! the computer.
//!
//! # A line
//!
//! Both begin with a hello. The computer then tells all documents
//! ([`super::docs`]), says so ([`ToPhone::Whole`]), and from then on what is new.
//! What was said in a thread is told from [`ToComputer::Open`] on, until another
//! is opened.

pub(crate) mod said;

use serde::de::IgnoredAny;
use serde::{Deserialize, Deserializer, Serialize};

use super::docs::Change;
use crate::agent::{Agent, Decision, Effort, Limits, Permission};
use crate::model::{news, settings::ProfileId, thread};
pub(crate) use said::Entry;

/// How far the two understand each other, told in the hello. It goes up with what
/// an earlier app cannot just pass over: the phone then says which is to be
/// updated.
pub(crate) const SPEAKS: u32 = 1;

/// What a phone tells the computer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ToComputer {
    Hello {
        /// The app's version, and what the phone is called.
        app: String,
        name: String,
        speaks: u32,
    },
    /// What the user has before them: the thread whose page shows, and
    /// whether they look at the app at all. While they do not, only what they may
    /// be notified of is told.
    Looks { at: Option<u32>, in_front: bool },
    /// What was said in the thread is to be told from now on, in place of
    /// what was opened before.
    Open {
        thread: u32,
        /// What the phone has of it already.
        has: Option<Has>,
    },
    /// More of what was said in the thread that is open, before what the phone
    /// has.
    Earlier { thread: u32 },
    /// The user wants something done. Told again by the same number until
    /// [`ToPhone::Done`] tells what came of it.
    Do {
        number: u64,
        /// The run of the computer's app that the user saw as they did it
        /// ([`ToPhone::Hello`]): what a question was called in one is another's in
        /// the next.
        run: u64,
        #[serde(deserialize_with = "known")]
        what: Act,
    },
}

/// An act of a later app is answered too: the phone would wait for that for ever.
fn known<'a, D: Deserializer<'a>>(from: D) -> Result<Act, D::Error> {
    Ok(if_known(from)?.unwrap_or(Act::Unknown))
}

/// What is told, unless only a later app knows it.
fn if_known<'a, D: Deserializer<'a>, T: Deserialize<'a>>(from: D) -> Result<Option<T>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Told<T> {
        Known(T),
        Other(IgnoredAny),
    }
    Ok(match Told::deserialize(from)? {
        Told::Known(told) => Some(told),
        Told::Other(_) => None,
    })
}

/// How much of a conversation a phone has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Has {
    pub(crate) run: u64,
    /// The first entry it has, and up to which change it knows them
    /// ([`Said::changes`]).
    pub(crate) from: u32,
    pub(crate) changes: u64,
}

/// What the computer tells a phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ToPhone {
    Hello {
        app: String,
        /// What the computer is called.
        name: String,
        speaks: u32,
        /// Another each time its app starts.
        run: u64,
        /// The system's clock as this is told: that of the phone may be another.
        #[serde(default)]
        clock: Option<i64>,
    },
    /// What is new of the documents.
    Is(Vec<Change>),
    /// All of them were told: what the phone has of others is no more.
    Whole,
    Said(Said),
    /// What came of [`ToComputer::Do`], once all it changed was told: the number
    /// of the thread it began or of the folder it added, if it did, or why it was
    /// not done.
    Done {
        number: u64,
        came: Result<Option<u32>, String>,
    },
    /// The user is to be told, though they look at something else.
    News(News),
    /// The user took the phone off the list: the pairing is over.
    Unpaired,
}

/// What is new of what was said in a thread.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Said {
    pub(crate) thread: u32,
    /// The phone is to have the entries from this one on.
    pub(crate) from: u32,
    /// How many there are, with those before.
    pub(crate) length: u32,
    /// Up to which change of the conversation this tells.
    pub(crate) changes: u64,
    /// The phone is to forget what it has of them: these are all.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) anew: bool,
    /// Those that are new or others, by their numbers.
    pub(crate) entries: Vec<(u32, Entry)>,
    /// Those that only got longer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub(crate) grew: Vec<Grew>,
}

/// More at the end of the text of an entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Grew {
    pub(crate) entry: u32,
    /// How long it was before, in bytes.
    pub(crate) at: u32,
    pub(crate) more: String,
}

/// Something the user is told of, in place of what they were told of this
/// thread before; or that is over, where it says nothing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct News {
    pub(crate) thread: u32,
    pub(crate) notice: Option<Notice>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Notice {
    pub(crate) kind: news::Kind,
    pub(crate) title: String,
    pub(crate) says: String,
}

/// What a thread runs with, or is to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Setup {
    pub(crate) profile: u32,
    pub(crate) agent: Agent,
    pub(crate) model: String,
    pub(crate) effort: Effort,
    pub(crate) permission: Permission,
    #[serde(default)]
    pub(crate) limits: Limits,
}

impl From<&thread::Setup> for Setup {
    fn from(of: &thread::Setup) -> Self {
        Self {
            profile: of.profile.0,
            agent: of.agent,
            model: of.model.to_string(),
            effort: of.effort,
            permission: of.permission,
            limits: of.limits,
        }
    }
}

impl From<Setup> for thread::Setup {
    fn from(of: Setup) -> Self {
        Self {
            profile: ProfileId(of.profile),
            agent: of.agent,
            model: of.model.into(),
            effort: of.effort,
            permission: of.permission,
            limits: of.limits,
        }
    }
}

/// Everything a phone can have done. A list of its own and not the model's
/// messages: what is not here a phone cannot do.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Act {
    /// A message of the user's to the agent. Never the answer to a question:
    /// that is [`Act::Reply`].
    Send {
        thread: u32,
        text: String,
        /// Where the files are that go with it, on the computer
        /// ([`super::link`] tells as they were put there).
        files: Vec<String>,
        /// Where a turn runs: the other way than Settings has it.
        other_way: bool,
    },
    /// A thread begins with this message.
    Start {
        project: u32,
        setup: Setup,
        text: String,
        files: Vec<String>,
    },
    Stop {
        thread: u32,
    },
    /// The answer to what the agent wants to be allowed, which has this
    /// number.
    Decide {
        thread: u32,
        request: u32,
        decision: Decision,
    },
    /// The answer to its question of this number.
    Reply {
        thread: u32,
        request: u32,
        text: String,
    },
    /// The message of this number that waits is not to be sent; is to go into
    /// the turn that runs; or, on its way there, is not to after all.
    Unqueue {
        thread: u32,
        message: u32,
    },
    SteerQueued {
        thread: u32,
        message: u32,
    },
    TakeBack {
        thread: u32,
        message: u32,
    },
    /// These came back ([`super::told::Thread::returned`]) and are in the phone's
    /// message box.
    TypedAgain {
        thread: u32,
        messages: Vec<u32>,
    },
    /// The thread is to run with this.
    SetUp {
        thread: u32,
        setup: Setup,
    },
    /// The user read what was told of what the thread cost.
    PutLimitAway {
        thread: u32,
    },
    Archive {
        thread: u32,
    },
    Settle {
        thread: u32,
    },
    /// Until this time.
    Snooze {
        thread: u32,
        until: i64,
    },
    BringBack {
        thread: u32,
    },
    Mute {
        thread: u32,
        muted: bool,
    },
    /// The agent is to be asked once more for what it could not tell.
    ReadAgain {
        thread: u32,
    },
    /// This folder of the computer's is to be in the list
    /// ([`Folders::folder`]). What came of it is its number there.
    AddFolder {
        path: String,
    },
    /// Something that this app does not know yet.
    Unknown,
}

/// What a phone asks for beside the line, each on a stream of its own, so that
/// it holds up nothing else. The answer is its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Want {
    /// All of an entry of which much was left out, as an [`Entry`] in JSON.
    Entry { thread: u32, entry: u32 },
    /// The picture at this address in a text of the thread's, as it was when that
    /// was written, its longer side no longer than `most`: the bytes of a file.
    Picture {
        thread: u32,
        entry: u32,
        address: String,
        most: u32,
    },
    /// The names of files in the folder of the project that fit what is typed
    /// after an `@`, as a list of paths in JSON.
    Names { project: u32, typed: String },
    /// The folders of the computer that fit a path as far as it is typed, as
    /// [`Folders`] in JSON.
    Folders { typed: String },
}

/// The answer to [`Want::Folders`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Folders {
    /// The one that is typed, from the root on, where there is one.
    pub(crate) folder: Option<String>,
    /// Those that fit in the folder that the path leads to so far.
    pub(crate) found: Vec<Folder>,
    /// How many more there are.
    pub(crate) more: u32,
    /// Why that folder cannot be looked into.
    pub(crate) why: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Folder {
    pub(crate) name: String,
    /// What is checked out there, of a git repository.
    #[serde(default)]
    pub(crate) branch: Option<String>,
}
