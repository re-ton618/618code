//! A conversation as OMP kept it, as the events that made it.

use std::collections::HashMap;

use chrono::DateTime;
use serde_json::Value;

use super::calls::Called;
use super::{outcome, spent, tools};
use crate::agent::{CallId, Event, Millis, Past, TurnOutcome};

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
    let mut at = 0;
    for message in messages {
        at = time(message).map_or(at, |time| time - epoch);
        let mut event = |at, event| past.push(Past::Event { at, event });
        let role = match message["type"].as_str() {
            Some("custom_message") => Some("custom"),
            _ => message["role"].as_str(),
        };
        match role {
            // What an agent says in the user's place is not the user's.
            Some("user") if message["attribution"] != "agent" => {
                // What is said while it works ends nothing.
                if message["steering"] != true
                    && let Some((at, outcome)) = ending.take()
                {
                    event(at, Event::TurnEnded(outcome));
                }
                let mut text = said(&message["content"]);
                if text.is_empty() {
                    text = "(an image)".to_owned();
                }
                past.push(Past::Prompt {
                    at,
                    text: text.into(),
                });
                ending = Some((at, TurnOutcome::Stopped));
                (rested, woken) = (false, None);
            }
            // What something it left running came to, or another agent's
            // word. OMP's own reminders are of the role `developer`: they
            // come before it is done.
            Some("custom" | "user") if rested && message["steering"] != true => {
                woken.get_or_insert(at);
            }
            Some("assistant") => {
                // What woke it may have waited a while for it to begin.
                if woken.take().is_some()
                    && let Some((ended, outcome)) = ending.take()
                {
                    event(ended, Event::TurnEnded(outcome));
                    event(at, Event::Woke);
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
                ending = Some((at + took as Millis, outcome(message)));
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
                let output = tools::output(message);
                event(at, Event::ToolOutput { call, output });
                let succeeded = message["isError"] != true;
                // How long it ran, without the time it waited to be allowed.
                let ran = message["details"]["wallTimeMs"].as_f64();
                let until = ran.map_or(at, |ran| began + ran as Millis);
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

/// What an entry of a transcript is to [`past`], if anything: the message in
/// it, or itself where it is what woke the agent.
pub(super) fn message(entry: &Value) -> Option<&Value> {
    match entry["type"].as_str() {
        Some("message") => Some(&entry["message"]),
        Some("custom_message") => Some(entry),
        _ => None,
    }
}

/// When a message was, by the system's clock: an entry has that in words.
pub(super) fn time(message: &Value) -> Option<Millis> {
    let time = &message["timestamp"];
    let told = |time| DateTime::parse_from_rfc3339(time).ok();
    time.as_i64()
        .or_else(|| Some(told(time.as_str()?)?.timestamp_millis()))
}

/// The text of a message's `content`.
fn said(content: &Value) -> String {
    if let Some(text) = content.as_str() {
        return text.to_owned();
    }
    let blocks = content.as_array().into_iter().flatten();
    let texts: Vec<&str> = blocks.filter_map(|block| block["text"].as_str()).collect();
    texts.join("\n")
}
