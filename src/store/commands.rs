//! What can be typed after a slash in a folder no agent told it of yet.

use nsh_core::prelude::*;

use super::Store;
use crate::model::commands::Message as CommandMessage;
use crate::model::{Message, ProjectId};
use crate::omp::commands;

impl Store {
    pub(super) fn ask_commands(&self, project: ProjectId) {
        let Some(folder) = self.peek(|model| Some(model.project(project)?.folder.clone())) else {
            return;
        };
        let store = *self;
        let programs = self.programs.get();
        spawn(async move {
            let asked = blocking(move || commands::ask(&*programs, &folder)).await;
            let told = match asked {
                Ok(told) => told,
                Err(error) => Err(error.to_string()),
            };
            let told = told
                .inspect_err(|why| log::warn!("618code: the commands are not known: {why}"))
                .ok();
            store.dispatch(Message::Commands(CommandMessage::Told(project, told)));
        });
    }
}
