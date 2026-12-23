//! What the menu over the message box needs done: the names in a folder
//! listed and searched off the UI's thread ([`crate::files::names`]), and
//! what is picked written in the field.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;

use super::{Composer, Store};
use crate::files::names::Names;
use crate::git;
use crate::model::hints::{self, Again, Message as HintMessage, Written};
use crate::model::{Message, ProjectId, ThreadId};

/// How long a folder that changed while its names show is let be: an agent
/// may change files many times a second.
const LISTS_APART: Duration = Duration::from_millis(400);

impl Store {
    pub(super) fn list_names(&self, project: ProjectId, again: Again) {
        let store = *self;
        let tell = move |message| store.dispatch(Message::Hints(message));
        let folder = self.peek(|model| Some(model.project(project)?.folder.clone()));
        let folder = folder.unwrap_or_default();
        spawn(async move {
            if again == Again::InAWhile {
                timer(LISTS_APART).await;
            }
            let at = folder.clone();
            let touched = blocking(move || git::touched(Path::new(at.as_str())));
            let at = folder.clone();
            let listed = blocking(move || Names::list(Path::new(at.as_str()))).await;
            let names = Arc::new(listed.unwrap_or_default());
            // What changed takes git longer: what is there does not wait.
            if again == Again::No {
                tell(HintMessage::Listed(project, folder.clone(), names.clone()));
            }
            // Without git nothing is known to have changed.
            let touched = touched.await.map(Result::unwrap_or_default);
            let at = folder.clone();
            let whole =
                blocking(move || names.with(&touched.unwrap_or_default(), Path::new(at.as_str())));
            let names = Arc::new(whole.await.unwrap_or_default());
            tell(HintMessage::Listed(project, folder, names));
            tell(HintMessage::ListEnded(project));
        });
    }

    pub(super) fn find_names(&self) {
        let Some((names, query)) = self.peek(hints::wanted) else {
            return;
        };
        let store = *self;
        spawn(async move {
            let (of, typed) = (names.clone(), query.clone());
            if let Ok(hits) = blocking(move || of.find(&typed)).await {
                let found = HintMessage::Found { names, query, hits };
                store.dispatch(Message::Hints(found));
            }
        });
    }

    /// As an edit of the user's, who can undo it.
    pub(super) fn write(&self, thread: ThreadId, written: Written) {
        let Composer { field, .. } = self.composer(thread);
        let Written { over, text, caret } = written;
        field.focus();
        field.set_selection(over.start, over.end);
        field.insert_text(text);
        field.set_selection(caret, caret);
    }
}
