//! What an agent thinks, says and plans, as it comes to the conversation.

use super::Thread;
use crate::agent::{Millis, PlanStep};
use crate::model::Reach;
use crate::model::conversation::EntryKind;

impl Thread {
    pub(super) fn more_thought(&mut self, at: Millis, chunk: String) -> Reach {
        let open = |kind: &EntryKind| matches!(kind, EntryKind::Thinking { took: None, .. });
        if let Some(entry) = self.conversation.edit_last(open)
            && let EntryKind::Thinking { text, .. } = &mut entry.kind
        {
            text.push_str(&chunk);
            return Reach::Entries;
        }
        self.close_text(at);
        self.go_on("Thinking");
        self.changed_at = at;
        self.conversation.push(
            at,
            EntryKind::Thinking {
                text: chunk,
                took: None,
            },
        );
        Reach::Model
    }

    pub(super) fn more_text(&mut self, at: Millis, chunk: String) -> Reach {
        let open = |kind: &EntryKind| {
            matches!(
                kind,
                EntryKind::Assistant {
                    streaming: true,
                    ..
                }
            )
        };
        if let Some(entry) = self.conversation.edit_last(open)
            && let EntryKind::Assistant { text, .. } = &mut entry.kind
        {
            text.push_str(&chunk);
            return Reach::Entries;
        }
        self.close_text(at);
        self.go_on("Writing");
        self.changed_at = at;
        self.conversation.push(
            at,
            EntryKind::Assistant {
                text: chunk,
                streaming: true,
            },
        );
        Reach::Model
    }

    /// Adds what is whole at once.
    pub(super) fn told(&mut self, at: Millis, kind: EntryKind) {
        self.close_text(at);
        self.go_on("Working");
        self.conversation.push(at, kind);
    }

    /// Something else begins: the thought or the message before it is whole.
    pub(in crate::model) fn close_text(&mut self, at: Millis) {
        let open = |kind: &EntryKind| {
            matches!(
                kind,
                EntryKind::Thinking { took: None, .. }
                    | EntryKind::Assistant {
                        streaming: true,
                        ..
                    }
            )
        };
        if let Some(entry) = self.conversation.edit_last(open) {
            match &mut entry.kind {
                EntryKind::Thinking { took, .. } => *took = Some(at - entry.at),
                EntryKind::Assistant { streaming, .. } => *streaming = false,
                _ => {}
            }
            self.conversation.is_written();
        }
    }

    /// The plan of this turn changes in place; the first one of a turn is
    /// an entry of its own.
    pub(super) fn plan(&mut self, at: Millis, steps: Vec<PlanStep>) {
        let this_turn = self
            .conversation
            .iter()
            .rev()
            .take_while(|(_, entry)| !matches!(entry.kind, EntryKind::TurnEnd { .. }))
            .any(|(_, entry)| matches!(entry.kind, EntryKind::Plan(_)));
        if this_turn {
            let is_plan = |kind: &EntryKind| matches!(kind, EntryKind::Plan(_));
            if let Some(entry) = self.conversation.edit(is_plan) {
                entry.kind = EntryKind::Plan(steps);
            }
        } else {
            self.close_text(at);
            self.conversation.push(at, EntryKind::Plan(steps));
        }
    }
}
