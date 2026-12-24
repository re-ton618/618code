//! What can be typed after a slash in a folder no agent told it of yet.

use nsh_core::prelude::*;

use super::Store;
use crate::agent::Agent;
use crate::model::commands::Message as CommandMessage;
use crate::model::{Message, ProjectId};

impl Store {
    pub(super) fn ask_commands(&self, project: ProjectId, agent: Agent) {
        let Some(folder) = self.peek(|model| Some(model.project(project)?.folder.clone())) else {
            return;
        };
        let store = *self;
        let reached = self.reached.get();
        spawn(async move {
            let asked = blocking(move || reached.commands(agent, &folder)).await;
            let told = match asked {
                Ok(told) => told,
                Err(error) => Err(error.to_string()),
            };
            let told = told
                .inspect_err(|why| log::warn!("618code: the commands are not known: {why}"))
                .ok();
            store.dispatch(Message::Commands(CommandMessage::Told(
                project, agent, told,
            )));
        });
    }
}
