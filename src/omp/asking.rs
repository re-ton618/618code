//! What a process wants of the user: to allow a call, to answer a question or
//! a form, to go on with a plan; and how the answer goes back to it.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::form::Form;
use super::{Link, Numbers};
use crate::agent::{ApprovalRequest, Decision, Event, Question, RequestId, Tool};

/// What it waits for the user to say, by the id it gave that.
pub(super) struct Asked {
    id: String,
    pub(super) answer: Awaited,
}

pub(super) enum Awaited {
    /// The words for each decision, and the id of the call it is of.
    Approval {
        call: String,
        once: String,
        always: Option<String>,
        deny: String,
    },
    /// Yes or no.
    Confirmation,
    /// Any words.
    Words,
    /// One of these goes on with the plan, the last with planning: any
    /// other words are what is to be different in it.
    Plan(Vec<String>),
    Form(Form),
}

impl Link {
    pub(super) fn decide(
        &mut self,
        request: RequestId,
        decision: Decision,
        tell: &mut impl FnMut(Event),
    ) {
        let Some(Asked { id, answer }) = self.asked.remove(&request) else {
            return;
        };
        let Awaited::Approval {
            call,
            once,
            always,
            deny,
        } = answer
        else {
            return;
        };
        if decision == Decision::Deny {
            // It is not made: that it was denied says it all.
            self.calls.remove(&call);
        } else if let Some(called) = self.calls.get_mut(&call) {
            called.begin(tell);
        }
        let value = match decision {
            Decision::AllowOnce => once,
            Decision::AllowAlways => always.unwrap_or(once),
            Decision::Deny => deny,
        };
        self.send(json!({ "type": "extension_ui_response", "id": id, "value": value }));
    }

    /// Takes an answer. The question after it, where a form has one more or
    /// could not take this.
    pub(super) fn reply(
        &mut self,
        request: RequestId,
        text: &str,
        numbers: &mut Numbers,
    ) -> Option<Question> {
        let Asked { id, answer } = self.asked.remove(&request)?;
        let mut response = json!({ "type": "extension_ui_response", "id": id });
        match answer {
            Awaited::Approval { .. } => return None,
            Awaited::Confirmation => {
                response["confirmed"] = text.trim().eq_ignore_ascii_case("yes").into();
            }
            Awaited::Words => response["value"] = text.into(),
            Awaited::Plan(offered) => {
                let is_one = offered.iter().any(|of| of == text);
                response["value"] = if is_one {
                    text.into()
                } else {
                    offered.last()?.as_str().into()
                };
                self.send(response);
                if !is_one {
                    self.send(json!({ "type": "steer", "message": text }));
                }
                return None;
            }
            Awaited::Form(mut form) => {
                form.answer(text);
                return self.ask(id, form, numbers);
            }
        }
        self.send(response);
        None
    }

    /// Asks what the form of request `id` asks next, or sends the form.
    fn ask(&mut self, id: String, form: Form, numbers: &mut Numbers) -> Option<Question> {
        let Some(asked) = form.asks() else {
            self.send(json!({ "type": "extension_ui_response", "id": id, "data": form.data() }));
            return None;
        };
        let request = RequestId(numbers.next());
        let answer = Awaited::Form(form);
        self.asked.insert(request, Asked { id, answer });
        Some(Question {
            request,
            text: asked.text,
            choices: asked.choices,
            many: asked.many,
        })
    }

    /// Takes in what it wants of the user.
    pub(super) fn requested(
        &mut self,
        said: &Value,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let Some(id) = said["id"].as_str().map(str::to_owned) else {
            return;
        };
        let method = said["method"].as_str().unwrap_or_default();
        let options: Vec<&str> = said["options"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let title = said["title"].as_str().unwrap_or_default();
        let mut choices: Vec<SharedString> = Vec::new();
        let mut text = title.to_owned();
        let answer = match method {
            "cancel" => {
                let of = |asked: &Asked| said["targetId"] == *asked.id;
                let gone = self.asked.iter().find(|(_, asked)| of(asked));
                if let Some(request) = gone.map(|(request, _)| *request) {
                    self.asked.remove(&request);
                    tell(Event::Withdrawn(request));
                }
                return;
            }
            "form" => {
                let form = Form::parse(said["html"].as_str().unwrap_or_default());
                match form.map(|form| self.ask(id.clone(), form, numbers)) {
                    Some(Some(question)) => tell(Event::QuestionAsked(question)),
                    // One that cannot be asked must still be answered.
                    _ => self.send(json!({
                        "type": "extension_ui_response", "id": id, "cancelled": true,
                    })),
                }
                return;
            }
            // A plan, which is no call.
            "select" if said["planFilePath"].is_string() => {
                choices.extend(options.iter().map(|says| (*says).to_owned().into()));
                Awaited::Plan(options.iter().map(|says| (*says).to_owned()).collect())
            }
            "select" if said["approval"] == true && options.len() > 1 => {
                let request = RequestId(numbers.next());
                let words = |at: usize| options[at].to_owned();
                let always = options[1..options.len() - 1].iter();
                let always = always.copied().find(|says| says.ends_with("this session"));
                let mut asked = self.approval(request, said, title);
                asked.always = always.is_some();
                let answer = Awaited::Approval {
                    call: said["toolCallId"].as_str().unwrap_or_default().to_owned(),
                    once: words(0),
                    always: always.map(str::to_owned),
                    deny: words(options.len() - 1),
                };
                self.asked.insert(request, Asked { id, answer });
                tell(Event::ApprovalAsked(asked));
                return;
            }
            "select" => {
                choices.extend(options.iter().map(|says| (*says).to_owned().into()));
                Awaited::Words
            }
            "confirm" => {
                if let Some(message) = said["message"].as_str() {
                    text = format!("{title}\n{message}");
                }
                choices.extend(["Yes".into(), "No".into()]);
                Awaited::Confirmation
            }
            "input" | "editor" => Awaited::Words,
            // How a command of an extension answers.
            "notify" if self.local.is_some() => {
                let says = said["message"].as_str().unwrap_or_default();
                tell(Event::Printed(says.to_owned()));
                return;
            }
            // The rest is to be shown, by an app that has a place for it.
            _ => return,
        };
        let request = RequestId(numbers.next());
        self.asked.insert(request, Asked { id, answer });
        tell(Event::QuestionAsked(Question {
            request,
            text: text.into(),
            choices,
            many: false,
        }));
    }

    /// What is asked to be allowed, under `title`: "Allow tool: bash", then
    /// a line for each thing it is about.
    fn approval(&self, request: RequestId, said: &Value, title: &str) -> ApprovalRequest {
        let of = |id: &str| said[id].as_str().and_then(|id| self.calls.get(id));
        let called = of("toolCallId");
        let mut lines = title.lines();
        let name = lines.next().unwrap_or_default();
        let name = name.strip_prefix("Allow tool: ").unwrap_or(name);
        // OMP's own reason stands before what the call is about. Any line of
        // that may look like one: a command can have it in it.
        let mut about: Vec<&str> = lines.collect();
        let origin = about.first().is_some_and(|of| of.starts_with("Origin: "));
        let at = usize::from(origin);
        let says = about.get(at).and_then(|of| of.strip_prefix("Reason: "));
        let mut reason = says.unwrap_or_default();
        if says.is_some() {
            about.remove(at);
        }
        if name == "task" && reason.is_empty() {
            // OMP gives them full access, whatever the thread has.
            reason = "Subagents then work without asking you.";
        }
        let command = about
            .first()
            .and_then(|line| line.strip_prefix("Command: "));
        let tool = match (called, command) {
            (Some(called), _) => called.tool.clone(),
            // A call from inside of another has no row of its own.
            (None, Some(first)) => Tool::Command {
                line: [&[first], &about[1..]].concat().join("\n").into(),
            },
            (None, None) => Tool::Other {
                name: name.to_owned().into(),
                about: about.join("\n").into(),
            },
        };
        ApprovalRequest {
            request,
            call: called.map(|called| called.call),
            tool,
            reason: reason.to_owned().into(),
            always: false,
        }
    }
}
