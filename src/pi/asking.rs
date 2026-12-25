//! What an extension of Pi's wants of the user: to pick, to confirm or to
//! write something; and how the answer goes back to it.
//!
//! One that asks while no turn is under way, as one that looks at the time
//! may, is told at once that nobody answers: it would wait forever. One that
//! asks as the session begins cannot be told: Pi reads nothing until that is
//! over, and ends.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::Link;
use crate::agent::{Event, Millis, Question, RequestId};
use crate::agents::Numbers;

/// What it waits for the user to say.
pub(super) struct Asked {
    /// The id Pi gave it.
    id: String,
    /// It is answered yes or no, else in words.
    confirms: bool,
    /// When Pi goes on without an answer, and does not say so.
    until: Option<Millis>,
}

impl Link {
    pub(super) fn reply(&mut self, request: RequestId, text: &str) {
        let Some(Asked { id, confirms, .. }) = self.asked.remove(&request) else {
            return;
        };
        let mut response = json!({ "type": "extension_ui_response", "id": id });
        if confirms {
            response["confirmed"] = text.trim().eq_ignore_ascii_case("yes").into();
        } else {
            response["value"] = text.into();
        }
        self.send(response);
    }

    /// Nobody is to answer what was asked any more.
    pub(super) fn cancel_all(&mut self) {
        for (_, Asked { id, .. }) in std::mem::take(&mut self.asked) {
            self.cancel(&id);
        }
    }

    fn cancel(&self, id: &str) {
        self.send(json!({ "type": "extension_ui_response", "id": id, "cancelled": true }));
    }

    /// The questions whose time is up at `now`: they wait no longer.
    pub(super) fn withdrawn(&mut self, now: Millis) -> Vec<RequestId> {
        let up = |asked: &Asked| asked.until.is_some_and(|until| until <= now);
        let all = self.asked.iter().filter(|(_, asked)| up(asked));
        let requests: Vec<RequestId> = all.map(|(request, _)| *request).collect();
        self.asked.retain(|request, _| !requests.contains(request));
        requests
    }

    /// Takes in what it wants of the user, or only has to say.
    pub(super) fn requested(
        &mut self,
        now: Millis,
        said: &Value,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let title = said["title"].as_str().unwrap_or_default();
        let under = |more: &str| match said[more].as_str() {
            Some(more) if !more.is_empty() => format!("{title}\n{more}"),
            _ => title.to_owned(),
        };
        let mut choices: Vec<SharedString> = Vec::new();
        let method = said["method"].as_str().unwrap_or_default();
        let text = match method {
            "select" => {
                let options = said["options"].as_array().into_iter().flatten();
                let options = options.filter_map(Value::as_str);
                choices.extend(options.map(|says| SharedString::from(says.to_owned())));
                title.to_owned()
            }
            "confirm" => {
                choices.extend(["Yes".into(), "No".into()]);
                under("message")
            }
            "input" => title.to_owned(),
            // What is there to be changed.
            "editor" => under("prefill"),
            "notify" => {
                let says = said["message"].as_str().unwrap_or_default();
                // How a command of an extension answers.
                if self.sent.is_some() && !self.is_muted() {
                    tell(Event::Printed(says.to_owned()));
                } else {
                    log::info!("618code: Pi says: {says}");
                }
                return;
            }
            // The rest is to be shown, by an app that has a place for it.
            _ => return,
        };
        let id = said["id"].as_str().unwrap_or_default();
        if self.turn.is_none() || self.is_muted() {
            self.cancel(id);
            return;
        }
        let request = RequestId(numbers.next());
        let asked = Asked {
            id: id.to_owned(),
            confirms: method == "confirm",
            until: said["timeout"].as_i64().map(|patience| now + patience),
        };
        self.asked.insert(request, asked);
        tell(Event::QuestionAsked(Question {
            request,
            text: text.into(),
            choices,
            many: false,
        }));
    }
}
