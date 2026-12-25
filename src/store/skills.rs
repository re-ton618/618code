//! The skills and MCP servers of an agent, asked for and changed off the UI's
//! thread ([`crate::agents::Reached::skills`]).

use nsh_core::prelude::*;

use super::Store;
use crate::model::Message;
use crate::model::skills::{Message as SkillMessage, Order};

impl Store {
    pub(super) fn order_skills(&self, order: Order) {
        let store = *self;
        let folder = self.peek(|model| {
            let project = model.project(order.project?)?;
            Some(project.folder.clone())
        });
        let reached = self.reached.get();
        spawn(async move {
            let of = order.clone();
            let asked = blocking(move || {
                // One that left the list is not the same as none.
                if of.project.is_some() && folder.is_none() {
                    return Err("The folder is not in the list any more.".to_owned());
                }
                reached.skills(of.agent, folder.as_deref(), &of.ask)
            });
            let answer = asked.await.unwrap_or_else(|error| Err(error.to_string()));
            let answered = SkillMessage::Answered(order, answer.map_err(Into::into));
            store.dispatch(Message::Skills(answered));
        });
    }

    /// Lets the user choose a skill, a folder or a file, and puts its path in
    /// `into`, if that is still there.
    pub(crate) fn choose_skill(&self, folder: bool, into: Signal<String>) {
        let dialog = file_dialog().title("Choose a skill");
        let chosen = move |_: Self, paths: Vec<String>| {
            if let Some(path) = paths.into_iter().next() {
                into.try_set(path);
            }
        };
        if folder {
            self.choose(dialog.open_folder(), chosen);
        } else {
            self.choose(dialog.open_file(), chosen);
        }
    }
}
