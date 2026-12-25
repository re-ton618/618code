//! The documents a phone is told ([`super::docs`]): how the computer's app is but
//! for what was said in the threads. The computer makes them of its model
//! (`model/phones/tells.rs`), the phone its model of them
//! (`model/computer/takes.rs`).
//!
//! All but what a document is nothing without has a default: a later app may
//! leave it out.

use serde::{Deserialize, Serialize};

use super::wire::Setup;
use super::wire::said::{Asked, Entry};
use crate::agent::{Agent, Effort};
use crate::model::Status;
use crate::model::aside::Aside;
use crate::model::settings::{Figures, Sending};
use crate::model::spending::CameTo;

/// The names of the documents; each of these but the first two is followed by
/// what it is of: a thread's or a project's number, an agent's name
/// ([`Agent`] as it is kept), or a project's number and that, with a `/`.
pub(crate) const APP: &str = "app";
pub(crate) const USAGE: &str = "usage";
pub(crate) const PROJECT: &str = "project/";
pub(crate) const THREAD: &str = "thread/";
pub(crate) const MODELS: &str = "models/";
pub(crate) const SLASHES: &str = "slashes/";

/// [`APP`]: what the user set there that a phone goes by.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct App {
    pub(crate) profiles: Vec<Profile>,
    pub(crate) default_profile: u32,
    pub(crate) sending: Sending,
    pub(crate) figures: Figures,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Profile {
    pub(crate) name: String,
    /// Its own number is in it.
    pub(crate) setup: Setup,
}

/// [`PROJECT`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Project {
    /// Its place among them.
    #[serde(default)]
    pub(crate) place: u32,
    pub(crate) folder: String,
    #[serde(default)]
    pub(crate) branch: Option<String>,
}

/// [`THREAD`]: how it is, whether or not it is open on the phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Thread {
    pub(crate) project: u32,
    pub(crate) title: String,
    pub(crate) setup: Setup,
    pub(crate) status: Status,
    #[serde(default)]
    pub(crate) doing: String,
    #[serde(default)]
    pub(crate) turn_began: Option<i64>,
    #[serde(default)]
    pub(crate) changed_at: i64,
    /// Something was said in it.
    #[serde(default)]
    pub(crate) begun: bool,
    #[serde(default)]
    pub(crate) context_used: u32,
    #[serde(default)]
    pub(crate) archived: bool,
    #[serde(default)]
    pub(crate) muted: bool,
    #[serde(default)]
    pub(crate) aside: Option<Aside>,
    #[serde(default)]
    pub(crate) aside_at: i64,
    /// The messages that wait to be sent, and those on their way into the turn.
    #[serde(default)]
    pub(crate) queue: Vec<Waits>,
    #[serde(default)]
    pub(crate) steered: Vec<Waits>,
    /// Those that were written on a phone and are not to be sent any more: they are
    /// typed again there ([`super::wire::Act::TypedAgain`]).
    #[serde(default)]
    pub(crate) returned: Vec<Waits>,
    /// The turn is to end, once the agent told of those.
    #[serde(default)]
    pub(crate) stopping: bool,
    #[serde(default)]
    pub(crate) limit: Option<CameTo>,
    #[serde(default)]
    pub(crate) cost: Option<f64>,
    /// What is asked of its folder while it has no turn.
    #[serde(default)]
    pub(crate) of_folder: Option<Asked>,
    /// Why its agent could not tell what was said in it.
    #[serde(default)]
    pub(crate) lost: Option<String>,
    /// The last line its agent said, cut where it is long.
    #[serde(default)]
    pub(crate) says: String,
    #[serde(default)]
    pub(crate) end: Option<End>,
    /// Whose it is, of one that a thread's agent handed work to.
    #[serde(default)]
    pub(crate) parent: Option<Parent>,
}

/// The last entries of a thread where the phone needs them though it is not
/// open: from the first one on that waits for the user, or the end of the last
/// turn. None while it works.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct End {
    /// The number of the first of them.
    pub(crate) from: u32,
    pub(crate) entries: Vec<Entry>,
}

/// A message that was not taken yet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Waits {
    pub(crate) number: u32,
    pub(crate) text: String,
    #[serde(default)]
    pub(crate) files: Vec<String>,
    /// The user does not want it any more.
    #[serde(default)]
    pub(crate) taken_back: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Parent {
    pub(crate) thread: u32,
    /// What it is to do, in a few words and whole.
    #[serde(default)]
    pub(crate) about: String,
    #[serde(default)]
    pub(crate) whole: String,
}

/// [`MODELS`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Models {
    /// The agent told them. If not, why it did not, once that is known.
    pub(crate) told: bool,
    pub(crate) why: Option<String>,
    pub(crate) models: Vec<Model>,
    pub(crate) default: Option<(String, Effort)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Model {
    pub(crate) selector: String,
    pub(crate) name: String,
    pub(crate) provider: String,
    pub(crate) context: u32,
    pub(crate) efforts: Vec<Effort>,
}

/// [`USAGE`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Usage {
    pub(crate) providers: Vec<Provider>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Provider {
    pub(crate) name: String,
    pub(crate) windows: Vec<Window>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Window {
    pub(crate) label: String,
    pub(crate) lasts: String,
    pub(crate) models: Vec<String>,
    pub(crate) used: f32,
    pub(crate) resets_at: Option<i64>,
    pub(crate) length: Option<i64>,
}

/// [`SLASHES`].
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Slashes {
    pub(crate) offered: Vec<Slash>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct Slash {
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) about: String,
    #[serde(default)]
    pub(crate) takes: String,
    #[serde(default)]
    pub(crate) skill: bool,
}

/// What the agent is called in the name of a document.
pub(crate) fn agent(agent: Agent) -> String {
    match serde_json::to_value(agent) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}
