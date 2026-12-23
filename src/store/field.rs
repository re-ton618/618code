//! What the app writes in a message box itself ([`crate::model::field`]).

use super::{Composer, Store};
use crate::model::field::{Message as FieldMessage, Written};
use crate::model::{Message, ThreadId};

impl Store {
    /// As an edit of the user's, who can undo it, where the field is on
    /// screen.
    pub(super) fn write(&self, thread: ThreadId, written: Written) {
        let Composer { field, .. } = self.composer(thread);
        if field.node().is_none() {
            self.dispatch(Message::Field(FieldMessage::Unseen(thread, written)));
            return;
        }
        if written.takes_keyboard {
            field.focus();
        }
        if let Some(over) = written.over {
            field.set_selection(over.start, over.end);
        }
        field.insert_text(written.text);
        if let Some(caret) = written.caret {
            field.set_selection(caret, caret);
        }
    }
}
