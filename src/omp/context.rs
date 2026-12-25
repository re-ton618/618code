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
use super::local::Local;
use crate::agent::{ContextParts, Event, Millis};

/// The id of the command.
pub(super) const PARTS: &str = "parts";
const COMMAND: &str = "context";
/// How OMP begins the answer, and says that there is none.
const TELLS: &str = "Context window: ";
const LACKS: &str = "Context usage is unavailable";
const UNKNOWN: &str = "OMP did not say it in a way that is known here.";
/// What it calls the room it keeps for itself, and what is left.
const KEPT: &str = "Auto-compact buf";
const FREE: &str = "Free";
/// How far, in percent of the room, the parts may be from what is said to be
/// used: that is rounded, and OMP never counts the messages as less than none.
const OFF: f64 = 2.0;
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
        if self.hears() && self.asking == Asking::Soon && !users {
            self.asking = Asking::Asked;
            self.send(json!({
                "id": PARTS, "type": "prompt", "message": format!("/{COMMAND}"),
            }));
        }
    }

    /// Takes in what a command says, if it is the answer. While one of the
    /// user's is at work it may be of that, where it cannot be read.
    pub(super) fn parts_told(
        &mut self,
        now: Millis,
        text: &str,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        if self.asking != Asking::Asked {
            return false;
        }
        // The answer is the last that is said before its response.
        self.unread_is_users(now, tell);
        let users = self.muted
            || (self.waiting.is_none() && self.local.as_ref().is_some_and(Local::is_own));
        let parts = match (read(text), text.strip_prefix(LACKS)) {
            (Some(parts), _) => Ok(parts),
            (None, Some(why)) => {
                let why = why.trim_start_matches([':', '.', ' ']);
                let why = if why.is_empty() { "it failed." } else { why };
                Err(format!("OMP cannot tell: {why}").into())
            }
            (None, None) if users => {
                self.unread = Some(text.to_owned());
                return true;
            }
            (None, None) => Err(UNKNOWN.into()),
        };
        self.asking = Asking::No;
        tell(Event::ContextTold(parts));
        true
    }

    /// What could not be read was not the answer. What a stopped command said
    /// is nobody's.
    pub(super) fn unread_is_users(&mut self, now: Millis, tell: &mut impl FnMut(Event)) {
        if let Some(text) = self.unread.take()
            && self.turn.is_some()
            && !self.muted
        {
            self.printed(now, &text, tell);
        }
    }

    /// OMP is done with the command: what it said came before.
    pub(super) fn parts_answered(&mut self, said: &Value, tell: &mut impl FnMut(Event)) {
        self.unread = None;
        let why = said["error"].as_str().unwrap_or(UNKNOWN);
        self.parts_lost(&SharedString::from(why.to_owned()), tell);
    }

    /// There is no answer any more, for this reason.
    pub(super) fn parts_lost(&mut self, why: &SharedString, tell: &mut impl FnMut(Event)) {
        if std::mem::take(&mut self.asking) != Asking::No {
            tell(Event::ContextTold(Err(why.clone())));
        }
    }
}

/// Reads the answer: how much room there is and the share that is used, then a
/// line for each part, with its name, a drawn bar in brackets and its tokens.
/// What may come after those is not set in. Nothing is made of one that has
/// another line among them, or whose parts are not the share it tells.
fn read(text: &str) -> Option<ContextParts> {
    let first = |text: &str| text.split_whitespace().next()?.parse::<u32>().ok();
    let (head, lines) = text.strip_prefix(TELLS)?.split_once('\n')?;
    let (_, used) = head.split_once('(')?;
    let used: f64 = used.split_once('%')?.0.parse().ok()?;
    let mut told = ContextParts {
        room: first(head)?,
        counts: COUNTS,
        ..ContextParts::default()
    };
    for line in lines.lines().take_while(|line| line.starts_with(' ')) {
        let (name, rest) = line.split_once('[')?;
        let (_, tokens) = rest.split_once('%')?;
        let (name, tokens) = (name.trim(), first(tokens)?);
        match name {
            KEPT => told.kept_free = tokens,
            FREE => {}
            TOOLS => told.parts.push(("Tools".into(), tokens)),
            _ => told.parts.push((name.to_owned().into(), tokens)),
        }
    }
    let sum: f64 = told
        .parts
        .iter()
        .map(|(_, tokens)| f64::from(*tokens))
        .sum();
    let share = sum * 100.0 / f64::from(told.room.max(1));
    (!told.parts.is_empty() && (share - used).abs() <= OFF).then_some(told)
}
