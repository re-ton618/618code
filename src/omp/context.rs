//! What fills the model's context in a thread, as OMP counts it.
//!
//! Over RPC that is only told by its command `/context`, as text: the state has
//! no more than the sum. OMP carries the command out itself, in some
//! milliseconds and in the middle of a turn too. It asks no model, and nothing
//! of it comes to the conversation. A thread whose process was given up takes a
//! new one for it, which writes that it was there to the session, as when the
//! thread is looked at.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::Link;
use crate::agent::{ContextParts, Event};

/// The id of the command.
pub(super) const PARTS: &str = "parts";
const COMMAND: &str = "context";
/// How OMP begins the answer, and says that there is none.
const TELLS: &str = "Context window: ";
const LACKS: &str = "Context usage is unavailable: ";
/// What it calls the room it keeps for itself, and what is left.
const KEPT: &str = "Auto-compact buf";
const FREE: &str = "Free";
/// It goes by what the last request read, or the one under way, and adds what
/// came to the conversation since. The answer to that is not among it. Once the
/// thread is with another model it guesses all of it by that one's tokens.
pub(super) const COUNTS: &str = "OMP counts what came since too, but the last answer only once a \
                                 request reads it, and all of it anew for another model.";
/// What it calls the tools, which are more than its own.
const TOOLS: &str = "System tools";

/// How far the question is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) enum Asking {
    #[default]
    No,
    /// OMP is to be asked once it can be.
    Soon,
    Asked,
}

impl Link {
    /// Asks, if it is to and OMP can answer. While it carries the same command
    /// out for the user, its next answer is theirs.
    pub(super) fn ask_parts(&mut self) {
        let users =
            self.waiting.is_none() && self.local.as_ref().is_some_and(|local| local.is(COMMAND));
        if self.ready && self.asking == Asking::Soon && !users {
            self.asking = Asking::Asked;
            self.send(json!({
                "id": PARTS, "type": "prompt", "message": format!("/{COMMAND}"),
            }));
        }
    }

    /// Takes in what a command says, if it is the answer.
    pub(super) fn parts_told(&mut self, text: &str, tell: &mut impl FnMut(Event)) -> bool {
        if self.asking != Asking::Asked {
            return false;
        }
        let parts = match (read(text), text.strip_prefix(LACKS)) {
            (Some(parts), _) => Ok(parts),
            (None, Some(why)) => Err(format!("OMP cannot tell: {why}").into()),
            _ => return false,
        };
        self.asking = Asking::No;
        tell(Event::ContextTold(parts));
        true
    }

    /// OMP is done with the command: what it said came before.
    pub(super) fn parts_answered(&mut self, said: &Value, tell: &mut impl FnMut(Event)) {
        let why = said["error"].as_str();
        let why = why.unwrap_or("OMP did not say it in a way that is known here.");
        self.parts_lost(&SharedString::from(why.to_owned()), tell);
    }

    /// There is no answer any more, for this reason.
    pub(super) fn parts_lost(&mut self, why: &SharedString, tell: &mut impl FnMut(Event)) {
        if std::mem::take(&mut self.asking) != Asking::No {
            tell(Event::ContextTold(Err(why.clone())));
        }
    }
}

/// Reads the answer: how much room there is, then a line for each part, with
/// its name, a drawn bar in brackets and its tokens. What may come after those
/// has no bar.
fn read(text: &str) -> Option<ContextParts> {
    let first = |text: &str| text.split_whitespace().next()?.parse().ok();
    let (room, lines) = text.strip_prefix(TELLS)?.split_once('\n')?;
    let mut told = ContextParts {
        room: first(room)?,
        counts: COUNTS,
        ..ContextParts::default()
    };
    for line in lines.lines() {
        let Some((name, rest)) = line.split_once('[') else {
            continue;
        };
        let (_, tokens) = rest.split_once('%')?;
        let (name, tokens) = (name.trim(), first(tokens)?);
        match name {
            KEPT => told.kept_free = tokens,
            FREE => {}
            TOOLS => told.parts.push(("Tools".into(), tokens)),
            _ => told.parts.push((name.to_owned().into(), tokens)),
        }
    }
    (!told.parts.is_empty()).then_some(told)
}
