//! A conversation as OMP kept it, as the events that made it.

use std::collections::HashMap;

use serde_json::Value;

use super::calls::Called;
use super::{outcome, tools};
use crate::agent::{CallId, Event, Millis, Past, TurnOutcome};

/// What a conversation tells.
pub(super) struct Told {
    pub(super) past: Vec<Past>,
    /// The calls nothing came of so far, by the ids OMP gave them.
    pub(super) open: HashMap<String, Called>,
}

/// What `messages` tell of, in their order. `number` numbers the calls;
/// `epoch` is when the app started, in milliseconds of the system's clock.
pub(super) fn past(
    messages: &[Value],
    folder: &str,
    epoch: Millis,
    mut number: impl FnMut() -> u32,
) -> Told {
    let mut past = Vec::new();
    // How the turn that is told of ended, as far as it is told, and when.
    let mut ending: Option<(Millis, TurnOutcome)> = None;
    let mut calls = Vec::new();
    let mut at = 0;
    for message in messages {
        at = message["timestamp"]
            .as_i64()
            .map_or(at, |time| time - epoch);
        let mut event = |at, event| past.push(Past::Event { at, event });
        match message["role"].as_str() {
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
            }
            Some("assistant") => {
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
                let took = message["duration"].as_f64().unwrap_or_default();
                ending = Some((at + took as Millis, outcome(message)));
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
                if let Some((ended, _)) = &mut ending {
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
    }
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
