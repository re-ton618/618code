//! What can be typed after a slash in a folder no agent told it of yet.

use nsh_core::prelude::*;

use super::Store;
use crate::agent::{Agent, Untold};
use crate::model::commands::Message as CommandMessage;
use crate::model::{Message, ProjectId};

impl Store {
    pub(super) fn ask_commands(&self, project: ProjectId, agent: Agent) {
        let of = self.peek(|model| {
            let of = model.project(project)?;
            Some((of.folder.clone(), of.trust.clone()))
        });
        let Some((folder, trust)) = of else {
            return;
        };
        let store = *self;
        let reached = self.reached.get();
        spawn(async move {
            let asked = blocking(move || reached.commands(agent, &folder, trust.as_ref())).await;
            let told = match asked {
                Ok(told) => told,
                Err(error) => Err(Untold::Failed(error.to_string())),
            };
            let told = told.map_err(|why| match why {
                Untold::Brings(asked) => Some(asked),
                Untold::Failed(why) => {
                    log::warn!("618code: the commands are not known: {why}");
                    None
                }
            });
            store.dispatch(Message::Commands(CommandMessage::Told(
                project, agent, told,
            )));
        });
    }
}
