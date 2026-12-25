//! Looks at the system's clock for the threads that are snoozed until a time
//! of it.

use super::Store;
use crate::model::Message;
use crate::model::aside::{self, Message as AsideMessage};

impl Store {
    pub(super) fn end_snoozes(&self) {
        let clock = Self::epoch();
        if self.peek(|model| aside::is_due(model, clock)) {
            self.dispatch(Message::Aside(AsideMessage::Due(clock)));
        }
    }
}
