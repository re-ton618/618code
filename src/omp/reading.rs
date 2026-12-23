//! Asking a process for the past of its conversation: all that was kept of
//! it. What the agent itself goes on with is less: OMP cuts out of that what
//! takes much room, and sums it up. It is only read where all is too much for
//! one answer.

use nsh_core::prelude::SharedString;
use serde_json::{Value, json};

use super::{Link, Numbers, PAGES, history};
use crate::agent::{Event, Millis};

/// How many messages are asked for at once: the most OMP gives.
const PAGE: u32 = 256;

impl Link {
    /// Takes in all that was kept; whether that is the end of it.
    pub(super) fn past_told(
        &mut self,
        now: Millis,
        succeeded: bool,
        data: &Value,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        if self.past.is_none() {
            return true;
        }
        if succeeded {
            self.past = None;
            self.remembered(now, history::branch(data), epoch, numbers, tell);
        } else {
            self.send(json!({ "id": PAGES, "type": "get_messages_page", "limit": PAGE }));
        }
        succeeded
    }

    /// The same for some of what the agent goes on with.
    pub(super) fn page_told(
        &mut self,
        now: Millis,
        failed: Option<SharedString>,
        data: &Value,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) -> bool {
        let Some(mut past) = self.past.take() else {
            return true;
        };
        if let Some(why) = failed {
            tell(Event::Remembered(Err(why)));
            return true;
        }
        past.extend(data["messages"].as_array().cloned().unwrap_or_default());
        if let Some(next) = data["nextCursor"].as_str() {
            self.send(json!({
                "id": PAGES, "type": "get_messages_page", "limit": PAGE, "cursor": next,
            }));
            self.past = Some(past);
            return false;
        }
        self.remembered(now, past.iter().collect(), epoch, numbers, tell);
        true
    }

    fn remembered(
        &mut self,
        now: Millis,
        messages: Vec<&Value>,
        epoch: Millis,
        numbers: &mut Numbers,
        tell: &mut impl FnMut(Event),
    ) {
        let told = history::past(messages, &self.setup.folder, epoch, || numbers.next());
        self.rests_since = now;
        tell(Event::Remembered(Ok(told.past)));
    }
}
