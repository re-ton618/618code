//! The skills and MCP servers of an agent, asked for and changed off the UI's
//! thread ([`crate::agents::Reached::skills`]).

use nsh_core::prelude::*;

use super::Store;
use crate::model::Message;
use crate::model::skills::{Ask, Message as SkillMessage, Order, Told};

impl Store {
    pub(super) fn order_skills(&self, order: Order) {
        let store = *self;
        let folder = self.peek(|model| {
            let project = model.project(order.project?)?;
            Some(project.folder.clone())
        });
        let reached = self.reached.get();
        spawn(async move {
            let of = (order.project, order.agent);
            let does = move |ask: Ask| {
                let (reached, folder) = (reached.clone(), folder.clone());
                let does = blocking(move || {
                    // One that left the list is not the same as none.
                    if of.0.is_some() && folder.is_none() {
                        return Err("The folder is not in the list any more.".to_owned());
                    }
                    reached.skills(of.1, folder.as_deref(), &ask)
                });
                async move { does.await.unwrap_or_else(|error| Err(error.to_string())) }
            };
            let mut answer = does(order.ask.clone()).await;
            if let Ok(Told::ToTrash(path)) = &answer {
                answer = match move_to_trash(path).await {
                    // It is done, whatever comes of the list.
                    Ok(_) => does(Ask::List).await.map_err(|why| {
                        format!(
                            "The skill was moved to the trash, but what there is now is not \
                             known. {why}"
                        )
                    }),
                    Err(why) => Err(format!(
                        "The trash did not take it, so nothing was removed. {why}"
                    )),
                };
            }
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
