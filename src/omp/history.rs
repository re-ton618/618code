//! A conversation as OMP kept it, as the events that made it.

use std::collections::HashMap;

use chrono::DateTime;
use serde_json::Value;

use super::calls::Called;
use super::process::AN_IMAGE;
use super::{outcome, spent, tools};
use crate::agent::{CallId, Event, MadeRoom, Millis, Past, TurnOutcome};

/// The role of what the agent goes on with after a conversation was summed
/// up. The entry of a transcript has the same with a type of its own.
pub(super) const SUMMARY: &str = "compactionSummary";
const SUMMED_UP: &str = "compaction";

/// What OMP notes beside the messages: that a tool begins to run, and what came
/// of one that was left running.
const NOTED: &str = "custom";
const BEGAN: &str = "tool_execution_start";
const ALLOWED: &str = "tool_approval_resolved";
const CAME: &str = "job_result";

/// What a tool that printed nothing says as it is stopped.
const ABORTED: &str = "[aborted]";

/// How soon after a turn's last word something has to come to be a part of it:
/// OMP adds what waits for that in a few milliseconds, and else goes to rest.
const AT_ONCE: Millis = 50;

/// What a conversation tells.
pub(super) struct Told {
    pub(super) past: Vec<Past>,
    /// The calls nothing came of so far, by the ids OMP gave them.
    pub(super) open: HashMap<String, Called>,
    /// When it was woken since the turn that is told of last ended, where it
    /// said nothing yet.
    pub(super) woken: Option<Millis>,
}

/// What `messages` tell of, in their order. `number` numbers the calls;
/// `epoch` is when the app started, in milliseconds of the system's clock.
pub(super) fn past<'a>(
    messages: impl IntoIterator<Item = &'a Value>,
    folder: &str,
    epoch: Millis,
    mut number: impl FnMut() -> u32,
) -> Told {
    let mut past = Vec::new();
    // How the turn that is told of ended, as far as it is told, and when.
    let mut ending: Option<(Millis, TurnOutcome)> = None;
    // Its last message called no tool: it was done, unless it was told of
    // something since that woke it.
    let mut rested = false;
    let mut woken = None;
    let mut calls = Vec::new();
    // When each began to run, and those of the turn that were left running.
    let mut ran_from: HashMap<&str, Millis> = HashMap::new();
    let mut left: HashMap<&str, CallId> = HashMap::new();
    let mut at = 0;
    let messages: Vec<&Value> = messages.into_iter().collect();
    for (place, &message) in messages.iter().enumerate() {
        at = time(message).map_or(at, |time| time - epoch);
        let mut event = |at, event| past.push(Past::Event { at, event });
        let role = match message["type"].as_str() {
            Some("custom_message") => Some("custom"),
            Some(SUMMED_UP) => Some(SUMMARY),
            Some(NOTED) => message["customType"].as_str(),
            _ => message["role"].as_str(),
        };
        match role {
            // It waited until then to be allowed.
            Some(BEGAN | ALLOWED) => {
                let id = message["data"]["toolCallId"].as_str().unwrap_or_default();
                ran_from.insert(id, at);
            }
            // Of the turn that left it running, while that goes on.
            Some(CAME) if !rested => {
                let id = message["data"]["toolCallId"].as_str().unwrap_or_default();
                if let Some(call) = left.remove(id) {
                    let output = tools::output(&message["data"]["result"]);
                    event(at, Event::ToolOutput { call, output });
                }
            }
            // What an agent says in the user's place is not the user's; a
            // skill the user asked for is.
            Some(role @ ("user" | "custom"))
                if message["attribution"] != "agent"
                    && (role == "user" || message["customType"] == "skill-prompt") =>
            {
                // What is said while it works ends nothing. A skill has no mark
                // for that, but came before the thing ahead of it was done.
                let in_turn = |(ended, _): &(Millis, _)| at < *ended || (at == *ended && !rested);
                let steers = message["steering"] == true
                    || (role == "custom" && ending.as_ref().is_some_and(in_turn));
                let ended = ending.take();
                let mut until = at;
                if let Some((ended, outcome)) = ended {
                    if steers {
                        until = at.max(ended);
                    } else {
                        event(ended, Event::TurnEnded(outcome));
                        left.clear();
                    }
                }
                let mut text = match message["details"]["prompt"].as_str() {
                    Some(typed) => typed.to_owned(),
                    None => said(&message["content"]),
                };
                // It kept OMP from taking it for a command.
                if text.starts_with(" /") {
                    text.remove(0);
                }
                if text.is_empty() {
                    text = AN_IMAGE.to_owned();
                }
                past.push(Past::Prompt {
                    at,
                    text: text.into(),
                });
                ending = Some((until, TurnOutcome::Stopped));
                (rested, woken) = (false, None);
            }
            // Whether the user asked for it is not kept: it is of the turn
            // before it, as when OMP does it by itself.
            Some(SUMMARY) => {
                let tokens = |of: &str| message[of].as_u64().map(|tokens| tokens as u32);
                let summary = message["summary"].as_str().unwrap_or_default();
                event(
                    at,
                    Event::MadeRoom(MadeRoom {
                        before: tokens("tokensBefore").unwrap_or_default(),
                        after: tokens("tokensAfter"),
                        summary: summary.to_owned().into(),
                    }),
                );
                if ending.is_none() {
                    ending = Some((at, TurnOutcome::Finished));
                    rested = true;
                }
            }
            // What something it left running came to, or another agent's
            // word. OMP's own reminders are of the role `developer`: they
            // come before it is done.
            Some("custom" | "user") if rested && message["steering"] != true => {
                // What was there as it finished kept it going.
                let at_once = |(ended, _): &(Millis, _)| at - ended < AT_ONCE;
                if woken.is_none() && ending.as_ref().is_some_and(at_once) {
                    rested = false;
                } else {
                    woken.get_or_insert(at);
                }
            }
            // It was ended before it said a word, by the user or as it may do
            // less by then ([`super::links`]): what woke it is still to be
            // answered.
            Some("assistant")
                if woken.is_some()
                    && message["stopReason"] == "aborted"
                    && message["content"].as_array().is_none_or(Vec::is_empty) => {}
            Some("assistant") => {
                // What woke it may have waited a while for it to begin.
                if woken.take().is_some()
                    && let Some((ended, outcome)) = ending.take()
                {
                    event(ended, Event::TurnEnded(outcome));
                    event(at, Event::Woke);
                    left.clear();
                }
                for block in message["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("thinking") => {
                            let thought = block["thinking"].as_str().unwrap_or_default();
                            if !thought.trim().is_empty() {
                                event(at, Event::ThinkingChunk(thought.to_owned()));
                                let took = block["duration"].as_f64().unwrap_or_default();
                                event(at + took as Millis, Event::TextEnded);
                            }
                        }
                        Some("text") => {
                            let text = block["text"].as_str().unwrap_or_default();
                            if !text.trim().is_empty() {
                                event(at, Event::TextChunk(text.to_owned()));
                                event(at, Event::TextEnded);
                            }
                        }
                        Some("toolCall") => {
                            let name = block["name"].as_str().unwrap_or_default();
                            let tool = tools::begun(name, &block["arguments"], folder);
                            if let Some(tool) = tool {
                                let call = CallId(number());
                                calls.push((block["id"].clone(), call, at, tool.clone()));
                                event(at, Event::ToolStarted { call, tool });
                            }
                        }
                        _ => {}
                    }
                }
                if let Some(spent) = spent(message) {
                    event(at, Event::Spent(spent));
                }
                let took = message["duration"].as_f64().unwrap_or_default();
                // One that was cut off has only when that was.
                let done = message["completedAt"].as_i64().map(|done| done - epoch);
                let done = done.unwrap_or(at + took as Millis);
                ending = Some((done, outcome(message)));
                rested = message["stopReason"] != "toolUse";
            }
            Some("toolResult") => {
                if let Some(plan) = tools::plan(&message["details"]["phases"]) {
                    event(at, Event::PlanChanged(plan));
                }
                let answers = message["details"]["answers"].as_array();
                for answered in answers.into_iter().flatten() {
                    past.push(Past::Answered {
                        at,
                        question: tools::text(&answered["question"]),
                        answer: tools::text(&answered["answer"]),
                    });
                }
                let mut event = |at, event| past.push(Past::Event { at, event });
                let of = |(id, ..): &(Value, _, _, _)| *id == message["toolCallId"];
                let Some(found) = calls.iter().position(of) else {
                    continue;
                };
                let (_, call, began, tool) = calls.swap_remove(found);
                if let Some(tool) = tools::known(&tool, &message["details"], folder) {
                    event(at, Event::ToolChanged { call, tool });
                }
                let mut output = tools::output(message);
                let succeeded = message["isError"] != true;
                if !succeeded && is_cut_off(message, &messages[place + 1..]) {
                    if output == ABORTED {
                        output.clear();
                    }
                    event(at, Event::ToolOutput { call, output });
                    continue;
                }
                event(at, Event::ToolOutput { call, output });
                // How long it ran, without the time it waited to be allowed.
                let ran = message["details"]["wallTimeMs"].as_f64();
                let id = message["toolCallId"].as_str().unwrap_or_default();
                let ran = ran.map(|ran| ran as Millis);
                let ran = ran.or_else(|| Some(at - ran_from.get(id)?));
                let until = ran.map_or(at, |ran| began + ran);
                if message["details"]["async"]["state"] == "running" {
                    left.insert(id, call);
                }
                event(until, Event::ToolEnded { call, succeeded });
                // OMP adds what lacks after it was cut off, once it is
                // back: a call that failed with nothing more to tell. That
                // may be days later, and no time the turn took.
                let added = message["isError"] == true && message["details"].is_null();
                if let Some((ended, _)) = &mut ending
                    && !added
                {
                    *ended = at.max(*ended);
                }
            }
            _ => {}
        }
    }
    if let Some((at, outcome)) = ending {
        past.push(Past::Event {
            at,
            event: Event::TurnEnded(outcome),
        });
    }
    let open = calls.into_iter().filter_map(|(id, call, _, tool)| {
        let called = Called {
            call,
            tool,
            output: String::new(),
            held: None,
        };
        Some((id.as_str()?.to_owned(), called))
    });
    Told {
        past,
        open: open.collect(),
        woken,
    }
}

/// Whether the turn was stopped while the call ran that `result` is of: only
/// other results, and what the user said meanwhile, come before OMP says so.
fn is_cut_off(result: &Value, after: &[&Value]) -> bool {
    let known = result["details"].as_object();
    let next = after.iter().find(|message| message["role"] == "assistant");
    known.is_some_and(serde_json::Map::is_empty)
        && next.is_some_and(|message| message["stopReason"] == "aborted")
}

/// What an entry of a transcript is to [`past`], if anything: the message in
/// it, or itself where it is what woke the agent, or a summary.
pub(super) fn message(entry: &Value) -> Option<&Value> {
    let kind = entry["type"].as_str()?;
    let custom = entry["customType"].as_str().unwrap_or_default();
    tells(kind, custom).then(|| match kind {
        "message" => &entry["message"],
        _ => entry,
    })
}

/// Whether a past is told of an entry of this type, and this custom one.
pub(super) fn tells(kind: &str, custom: &str) -> bool {
    match kind {
        "message" | "custom_message" | SUMMED_UP => true,
        NOTED => [BEGAN, ALLOWED, CAME].contains(&custom),
        _ => false,
    }
}

/// The messages of all that is kept, `{ entries, leafId }`, on the way to where
/// the conversation is now: those of ways that were left are passed over.
pub(super) fn branch(kept: &Value) -> Vec<&Value> {
    let entries = kept["entries"].as_array().map_or(&[][..], Vec::as_slice);
    let by_id: HashMap<&str, &Value> = entries
        .iter()
        .filter_map(|entry| Some((entry["id"].as_str()?, entry)))
        .collect();
    let find = |id: &Value| by_id.get(id.as_str()?).copied();
    let way = std::iter::successors(find(&kept["leafId"]), |entry| find(&entry["parentId"]));
    let mut messages: Vec<&Value> = way.filter_map(message).collect();
    messages.reverse();
    messages
}

/// When a message was, by the system's clock: an entry has that in words.
pub(super) fn time(message: &Value) -> Option<Millis> {
    let time = &message["timestamp"];
    let told = |time| DateTime::parse_from_rfc3339(time).ok();
    time.as_i64()
        .or_else(|| Some(told(time.as_str()?)?.timestamp_millis()))
}

/// The text of a message's `content`.
pub(crate) fn said(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    let blocks = content.as_array().into_iter().flatten();
    let texts: Vec<&str> = blocks.filter_map(|block| block["text"].as_str()).collect();
    texts.join("\n")
}
