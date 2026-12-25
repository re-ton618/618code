//! A conversation as Pi kept it, as the events that made it.
//!
//! An entry has two times: when its message was begun or said, and when it was
//! written down, which is as it was whole. What the user said before the thing
//! ahead of it was whole was said in the middle of a turn.

use std::collections::HashMap;

use chrono::DateTime;
use serde_json::Value;

use super::messages::{asked, made_room, outcome, spent, spent_on};
use super::tools;
use crate::agent::{CallId, Event, Millis, Past, Spent, Tool, TurnOutcome};
use crate::omp::process::AN_IMAGE;

/// What a tool says at the end that was stopped, after what it printed.
const ABORTED: [&str; 2] = ["Command aborted", "Operation aborted"];

struct Open<'a> {
    call: CallId,
    name: &'a str,
    tool: Tool,
    args: &'a Value,
    began: Millis,
}

/// What all that is `kept`, `{ entries, leafId }`, tells of. `number` numbers
/// the calls; `epoch` is when the app started, in milliseconds of the system's
/// clock.
pub(super) fn past(
    kept: &Value,
    folder: &str,
    epoch: Millis,
    mut number: impl FnMut() -> u32,
) -> Vec<Past> {
    let mut past = Vec::new();
    // How the turn that is told of ended, as far as it is told, and when.
    let mut ending: Option<(Millis, TurnOutcome)> = None;
    // It was done, unless it was told of something since that woke it.
    let mut rested = false;
    // The last answer.
    let mut answer = &Value::Null;
    let mut woken = false;
    let mut calls: HashMap<&str, Open> = HashMap::new();
    // What was spent between two turns: it is of the next one.
    let mut owed = Spent::default();
    let way = way(kept);
    for (place, entry) in way.iter().enumerate() {
        let message = &entry["message"];
        let whole = written(entry).unwrap_or_default() - epoch;
        let at = message["timestamp"].as_i64().map_or(whole, |at| at - epoch);
        let mut event = |at, event| past.push(Past::Event { at, event });
        let role = match entry["type"].as_str() {
            Some("message") => message["role"].as_str(),
            of => of,
        };
        match role {
            Some("user") => {
                let steers = ending.as_ref().is_some_and(|(ended, _)| at < *ended);
                if !steers {
                    if let Some((ended, outcome)) = ending.take() {
                        event(ended, Event::TurnEnded(outcome));
                    }
                    ending = Some((at, TurnOutcome::Stopped));
                }
                let mut text = asked(&message["content"]);
                if text.is_empty() {
                    text = AN_IMAGE.to_owned();
                }
                past.push(Past::Prompt {
                    at,
                    text: text.into(),
                });
                (rested, woken) = (false, false);
            }
            // Something of an extension's that had it begin again.
            Some("custom_message") if rested => {
                woken = ending.as_ref().is_some_and(|(ended, _)| whole > *ended);
            }
            // To keep the model's cache warm, as a rule.
            Some("usage") => {
                if let Some(spent) = spent(&entry["usage"]) {
                    if ending.is_some() && !rested {
                        event(whole, Event::Spent(spent));
                    } else {
                        owed += spent;
                    }
                }
            }
            // Whether the user asked for it is not kept: it is of the turn
            // before it, as when Pi does it by itself.
            Some("compaction") => {
                if let Some(made) = made_room(entry) {
                    event(whole, made);
                }
                if let Some(spent) = spent(&entry["usage"]) {
                    event(whole, Event::Spent(spent));
                }
                if ending.is_none() {
                    ending = Some((whole, TurnOutcome::Finished));
                    rested = true;
                }
            }
            Some("assistant") => {
                if std::mem::take(&mut woken)
                    && let Some((ended, outcome)) = ending.take()
                {
                    event(ended, Event::TurnEnded(outcome));
                    event(at, Event::Woke);
                }
                if owed != Spent::default() {
                    event(at, Event::Spent(std::mem::take(&mut owed)));
                }
                // What it was still writing as it was cut off never ran.
                let cut_off = matches!(message["stopReason"].as_str(), Some("aborted" | "error"));
                for block in message["content"].as_array().into_iter().flatten() {
                    match block["type"].as_str() {
                        Some("thinking") => {
                            let thought = block["thinking"].as_str().unwrap_or_default();
                            if !thought.trim().is_empty() {
                                event(at, Event::ThinkingChunk(thought.to_owned()));
                                event(at, Event::TextEnded);
                            }
                        }
                        Some("text") => {
                            let text = block["text"].as_str().unwrap_or_default();
                            if !text.trim().is_empty() {
                                event(at, Event::TextChunk(text.to_owned()));
                                event(at, Event::TextEnded);
                            }
                        }
                        Some("toolCall") if !cut_off => {
                            let name = block["name"].as_str().unwrap_or_default();
                            let args = &block["arguments"];
                            let tool = tools::begun(name, args, folder);
                            let call = CallId(number());
                            let open = Open {
                                call,
                                name,
                                tool: tool.clone(),
                                args,
                                began: whole,
                            };
                            calls.insert(block["id"].as_str().unwrap_or_default(), open);
                            event(whole, Event::ToolStarted { call, tool });
                        }
                        _ => {}
                    }
                }
                if let Some(spent) = spent_on(message) {
                    event(whole, Event::Spent(spent));
                }
                let calls = message["stopReason"] == "toolUse";
                // Where nothing comes after its calls, Pi was gone by then.
                let outcome = if calls {
                    TurnOutcome::Stopped
                } else {
                    outcome(message)
                };
                ending = Some((whole, outcome));
                rested = !calls;
                answer = &entry["id"];
            }
            // It took a failure out to try again: with nothing after that, it
            // was stopped as it waited to.
            Some("context_edit") if entry["targetId"] == *answer => {
                if let Some((_, outcome @ TurnOutcome::Failed(_))) = &mut ending {
                    *outcome = TurnOutcome::Stopped;
                }
            }
            Some("toolResult") => {
                if let Some((ended, _)) = &mut ending {
                    *ended = whole.max(*ended);
                }
                if let Some(spent) = spent(&message["usage"]) {
                    event(whole, Event::Spent(spent));
                }
                let id = message["toolCallId"].as_str().unwrap_or_default();
                let Some(of) = calls.remove(id) else {
                    continue;
                };
                let (call, succeeded) = (of.call, message["isError"] != true);
                let mut output = tools::output(message);
                // It was stopped with the turn, and not by what it did.
                let stopped = ABORTED.iter().find_map(|says| output.strip_suffix(says));
                let stopped = stopped.filter(|_| !succeeded && is_cut_off(&way[place + 1..]));
                if let Some(printed) = stopped {
                    output = printed.strip_suffix("\n\n").unwrap_or(printed).to_owned();
                    event(whole, Event::ToolOutput { call, output });
                    continue;
                }
                event(whole, Event::ToolOutput { call, output });
                if succeeded && let Some(tool) = tools::known(of.name, &of.tool, of.args, message) {
                    event(whole, Event::ToolChanged { call, tool });
                }
                // Those called at once are written down together.
                let ran = message["durationMs"].as_i64();
                let until = ran.map_or(whole, |ran| of.began + ran);
                event(until, Event::ToolEnded { call, succeeded });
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
    past
}

/// Whether nothing but other results, and what the user said meanwhile, come
/// before the turn is cut off.
fn is_cut_off(after: &[&Value]) -> bool {
    let mut messages = after.iter().map(|entry| &entry["message"]);
    let next =
        messages.find(|message| message["role"] != "toolResult" && message["role"] != "user");
    next.is_some_and(|message| message["stopReason"] == "aborted")
}

/// The entries on the way to where the conversation is now: those of ways that
/// were left are passed over.
fn way(kept: &Value) -> Vec<&Value> {
    let entries = kept["entries"].as_array().map_or(&[][..], Vec::as_slice);
    let by_id: HashMap<&str, &Value> = entries
        .iter()
        .filter_map(|entry| Some((entry["id"].as_str()?, entry)))
        .collect();
    let find = |id: &Value| by_id.get(id.as_str()?).copied();
    let mut way: Vec<&Value> =
        std::iter::successors(find(&kept["leafId"]), |entry| find(&entry["parentId"])).collect();
    way.reverse();
    way
}

/// When an entry was written down, by the system's clock.
fn written(entry: &Value) -> Option<Millis> {
    let time = DateTime::parse_from_rfc3339(entry["timestamp"].as_str()?);
    Some(time.ok()?.timestamp_millis())
}
