//! What Pi answers to the commands it is told, by their ids; and how a prompt
//! it took, refused or handled itself goes on.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::steering::CLEAR;
use super::{
    COMMANDS, EFFORT, HANDLED, Link, MODEL, PAST, STATE, STOP, commands, history, messages::plain,
    offers,
};
use crate::agent::{Event, Millis, TurnOutcome};
use crate::agents::Numbers;

impl Link {
    /// Takes in the answer to a command.
    pub(super) fn answered(
        &mut self,
        now: Millis,
        said: &Value,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let data = &said["data"];
        let failed = (said["success"] != true).then(|| {
            let why = said["error"].as_str().unwrap_or("Pi refused.");
            SharedString::from(plain(why))
        });
        match said["id"].as_str().unwrap_or_default() {
            STATE => {
                self.ready = true;
                if let Some(session) = data["sessionId"].as_str() {
                    self.session = session.to_owned().into();
                    if self.begun {
                        tell(Event::SessionNamed(self.session.clone()));
                    }
                }
                titled(&data["sessionName"], tell);
                if let Some((selector, _)) = offers::runs(data) {
                    if self.model.is_empty() {
                        tell(Event::ModelNamed(selector.clone()));
                    }
                    self.model = selector;
                }
            }
            COMMANDS => {
                self.of_extensions = commands::of_extensions(&data["commands"]);
                tell(Event::Slashes(commands::read(&data["commands"])));
            }
            MODEL => {
                self.setting = false;
                if let Some(why) = failed {
                    // It runs what it did before, which is not known here.
                    self.model = SharedString::default();
                    if self.waiting.take().is_some() {
                        tell(Event::NotTaken);
                        self.end(now, TurnOutcome::Failed(why), tell);
                    }
                }
            }
            EFFORT => self.setting = false,
            STOP => {
                self.stops = self.stops.saturating_sub(1);
                self.settle(now, tell);
            }
            CLEAR => self.cleared(now, data, tell),
            PAST => {
                self.reads_past = false;
                self.rests_since = now;
                tell(Event::Remembered(match failed {
                    Some(why) => Err(why),
                    None => Ok(history::past(data, &self.folder, epoch, || numbers.next())),
                }));
            }
            id => self.prompt_answered(now, id, failed, said, tell),
        }
        self.go_on();
    }

    /// The same for the prompt of a turn, or what was asked after it.
    fn prompt_answered(
        &mut self,
        now: Millis,
        id: &str,
        failed: Option<SharedString>,
        said: &Value,
        tell: &mut impl FnMut(Event),
    ) {
        if self.left.remove(id) {
            return;
        }
        if self.steer_answered(now, said, tell) {
            return;
        }
        let data = &said["data"];
        let handled = data["disposition"] == "handled";
        if self.sent.as_deref() == Some(id) {
            self.sent = None;
            if self.steering.stopping {
                // It began only after the stop.
                if failed.is_none() && !handled {
                    self.abort();
                }
                return self.settle(now, tell);
            }
            if std::mem::take(&mut self.late) {
                if failed.is_none() && !handled {
                    self.abort();
                }
                return;
            }
        }
        let prompt = self.turn.as_ref().and_then(|turn| turn.prompt.as_deref());
        if prompt.is_none() || prompt != Some(id.strip_suffix(HANDLED).unwrap_or(id)) {
            return;
        }
        let looked = id.ends_with(HANDLED);
        if looked
            && let Some(session) = data["sessionId"].as_str()
            && self.session != session
        {
            // The command went to another.
            self.session = session.to_owned().into();
            self.begun = true;
            tell(Event::SessionNamed(self.session.clone()));
        }
        if let Some(why) = failed {
            if said["command"] == "prompt" {
                tell(Event::NotTaken);
            }
            self.end(now, TurnOutcome::Failed(why), tell);
        } else if handled {
            self.send(json!({ "id": format!("{id}{HANDLED}"), "type": "get_state" }));
        } else if said["command"] == "compact"
            // It runs before it tells that it began.
            || (looked && !self.runs && data["isStreaming"] != true)
        {
            let turn = self.turn.as_ref().expect("the prompt is of it");
            self.end(now, turn.outcome.clone(), tell);
        }
    }
}

/// Tells of the title the session has, if the user named it in a terminal.
pub(super) fn titled(name: &Value, tell: &mut impl FnMut(Event)) {
    if let Some(name) = name.as_str().filter(|of| !of.is_empty()) {
        tell(Event::Titled(name.to_owned().into()));
    }
}
