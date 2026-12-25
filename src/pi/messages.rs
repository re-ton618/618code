//! What a message of Pi's tells of the turn it is in, which is the same as it
//! is said and as it was kept.

use serde_json::Value;

use super::tools;
use crate::agent::{Event, MadeRoom, Spent, TurnOutcome};
use crate::speed::Speed;

/// How Pi begins what it writes under a message about the images in it.
const NOTES: [&str; 3] = [
    "[Image: original ",
    "[Image converted from ",
    "[Image omitted: ",
];

/// What the user said, by the `content` of the message.
pub(super) fn asked(content: &Value) -> String {
    let mut text = tools::said(content);
    while let Some((before, last)) = text.rsplit_once('\n')
        && NOTES.iter().any(|note| last.starts_with(note))
    {
        text.truncate(before.trim_end_matches('\n').len());
    }
    text
}

/// How the turn that ends with an agent's `message` ended.
pub(super) fn outcome(message: &Value) -> TurnOutcome {
    match message["stopReason"].as_str() {
        Some("error") => {
            let why = message["errorMessage"].as_str();
            TurnOutcome::Failed(plain(why.unwrap_or("The model failed.")).into())
        }
        Some("aborted") => TurnOutcome::Stopped,
        _ => TurnOutcome::Finished,
    }
}

/// What requests took, by the `usage` Pi has of them, where it has one. Its
/// `input` is only what was neither read from the cache nor written to it:
/// what the model was given is the three together.
pub(super) fn spent(usage: &Value) -> Option<Spent> {
    let tokens = |of: &str| usage[of].as_u64().unwrap_or_default();
    let cached = tokens("cacheRead");
    let spent = Spent {
        given: tokens("input") + cached + tokens("cacheWrite"),
        cached,
        written: tokens("output"),
        cost: usage["cost"]["total"].as_f64().unwrap_or_default(),
        speed: Speed::default(),
    };
    (spent != Spent::default()).then_some(spent)
}

/// What the request took that an agent's `message` answers. Of one that was
/// cut off Pi has only what it began with, and nothing is told of it as that
/// happens: it is left out. The `durationMs` it keeps is from when the request
/// was sent until the answer was whole. It does not keep when the first token
/// came.
pub(super) fn spent_on(message: &Value) -> Option<Spent> {
    if message["stopReason"] == "aborted" {
        return None;
    }
    let spent = spent(&message["usage"])?;
    let took = message["durationMs"].as_u64().unwrap_or_default() as u32;
    Some(Spent {
        speed: Speed::of(spent.written, took, 0),
        ..spent
    })
}

/// That the conversation was summed up. How much room there is since is only
/// told as it happens, and only guessed: a past does not have it.
pub(super) fn made_room(summed_up: &Value) -> Option<Event> {
    Some(Event::MadeRoom(MadeRoom {
        before: summed_up["tokensBefore"].as_u64().unwrap_or_default() as u32,
        after: None,
        summary: summed_up["summary"].as_str()?.to_owned().into(),
    }))
}

/// Why something failed, in a line. What a provider sent is told by the
/// message in it, and the way out by where it is: Pi's own commands are only
/// there in its terminal.
pub(super) fn plain(why: &str) -> String {
    let first = why.trim().lines().next().unwrap_or_default();
    // As it does not begin at all: this is what it says to a terminal.
    let first = first.strip_prefix("Error: ").unwrap_or(first);
    if let Some((unknown, _)) = first.split_once(" Use --list-models") {
        return format!("{unknown} Choose another model.");
    }
    if why.contains("/login") {
        return format!("{first} Log in with pi in a terminal.");
    }
    let sent = why.split_once('{').and_then(|(before, _)| {
        let body: Value = serde_json::from_str(&why[before.len()..]).ok()?;
        let says = body["message"]
            .as_str()
            .or(body["error"]["message"].as_str())?;
        Some(format!("{before}{says}"))
    });
    sent.unwrap_or_else(|| first.to_owned())
}
