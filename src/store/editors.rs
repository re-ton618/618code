//! The editors on this computer, as the store reaches them.

use nsh_core::prelude::*;

use super::Store;
use crate::editors::Editor;
use crate::model::Message;
use crate::model::editors::Message as EditorMessage;

impl Store {
    pub(super) fn find_editors(&self) {
        let store = *self;
        let editors = self.editors.get();
        spawn(async move {
            match blocking(move || editors.find()).await {
                Ok(found) => store.dispatch(Message::Editors(EditorMessage::Found(found))),
                Err(error) => log::warn!("618code: the editors are not known: {error}"),
            }
        });
    }

    pub(super) fn open_in(&self, editor: Editor, path: SharedString) {
        let store = *self;
        let editors = self.editors.get();
        spawn(async move {
            let opened = blocking(move || editors.open(&editor, &path)).await;
            let opened = opened.unwrap_or_else(|error| Err(error.to_string()));
            if let Err(why) = opened {
                store.dispatch(Message::Editors(EditorMessage::Failed(why.into())));
            }
        });
    }
}
