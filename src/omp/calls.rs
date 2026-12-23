//! The calls of tools an agent makes, as OMP tells of them: the thread's own
//! and those of the agents it hands work to.

use std::collections::HashMap;

use serde_json::Value;

use super::{Numbers, tools};
use crate::agent::{CallId, Event, Millis, Tool};

/// A call that was begun.
pub(super) struct Called {
    pub(super) call: CallId,
    pub(super) tool: Tool,
    pub(super) output: String,
    /// It is not told of yet, since then: it may have to be allowed first.
    pub(super) held: Option<Millis>,
}

impl Called {
    /// It runs: it is told of, if it was not.
    pub(super) fn begin(&mut self, tell: &mut impl FnMut(Event)) {
        if self.held.take().is_some() {
            tell(Event::ToolStarted {
                call: self.call,
                tool: self.tool.clone(),
            });
        }
    }
}

/// Takes in what a tool does, of those in `calls`. One that is called may
/// have to be asked for where the agent `asks`: it is held back then.
pub(super) fn called(
    calls: &mut HashMap<String, Called>,
    now: Millis,
    asks: bool,
    said: &Value,
    folder: &str,
    numbers: &mut Numbers,
    tell: &mut impl FnMut(Event),
) {
    let kind = said["type"].as_str().unwrap_or_default();
    let id = said["toolCallId"].as_str().unwrap_or_default();
    if kind == "tool_execution_start" {
        let name = said["toolName"].as_str().unwrap_or_default();
        if let Some(tool) = tools::begun(name, &said["args"], folder) {
            let call = CallId(numbers.next());
            let mut called = Called {
                call,
                tool,
                output: String::new(),
                held: Some(now),
            };
            if !asks {
                called.begin(tell);
            }
            calls.insert(id.to_owned(), called);
        }
        return;
    }
    let (result, details) = match kind {
        "tool_stream_update" => (&Value::Null, &said["update"]),
        "tool_execution_update" => {
            let result = &said["partialResult"];
            (result, &result["details"])
        }
        _ => (&said["result"], &said["result"]["details"]),
    };
    let ended = kind == "tool_execution_end";
    if ended && let Some(plan) = tools::plan(&details["phases"]) {
        tell(Event::PlanChanged(plan));
    }
    let Some(called) = calls.get_mut(id) else {
        return;
    };
    let call = called.call;
    let known = tools::known(&called.tool, details, folder);
    if let Some(tool) = known.filter(|known| *known != called.tool) {
        called.tool.clone_from(&tool);
        // What asks for it shows it too, held back or not.
        tell(Event::ToolChanged { call, tool });
    }
    if !result.is_null() {
        called.begin(tell);
        let output = tools::output(result);
        if output != called.output {
            called.output.clone_from(&output);
            tell(Event::ToolOutput { call, output });
        }
    }
    if ended {
        let succeeded = said["isError"] != true;
        tell(Event::ToolEnded { call, succeeded });
    }
}
