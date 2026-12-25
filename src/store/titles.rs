//! A title for a thread whose agent writes none, which OMP does then, off the
//! UI's thread ([`crate::omp::titles`]).

use nsh_core::prelude::*;

use super::Store;
use crate::agent::{Agent, Event, Report, ThreadId};
use crate::model::{Message, Model};
use crate::omp::titles::{self, Wanted};

impl Store {
    /// Without one the thread stays called as it is, and nobody is told.
    pub(super) fn write_title(&self, thread: ThreadId) {
        let store = *self;
        let at = Self::epoch();
        let wanted = self.peek(|model| {
            let thread = model.threads.get(&thread)?;
            Some(Wanted {
                name: format!("title-{}-{at}", thread.id.0),
                session: thread.session.clone(),
                folder: model.project(thread.desk.project)?.folder.clone(),
                said: thread.said_first_and_last(),
                at,
            })
        });
        let (Some(wanted), Some(data)) = (wanted, data_dir()) else {
            return;
        };
        let omp = self.reached.get().of(Agent::OF_THE_APP).clone();
        spawn(async move {
            let written = blocking(move || titles::ask(&*omp, &data, &wanted)).await;
            match written.unwrap_or_else(|error| Err(error.to_string())) {
                // One that the user gave it meanwhile stays.
                Ok(_) if store.peek(|model| is_titled(model, thread)) => {}
                Ok(title) => store.dispatch(Message::Agents(vec![Report {
                    thread,
                    at: store.now(),
                    event: Event::Titled(title),
                }])),
                Err(why) => log::info!("618code: a thread gets no title: {why}"),
            }
        });
    }
}

fn is_titled(model: &Model, thread: ThreadId) -> bool {
    let thread = model.threads.get(&thread);
    thread.is_some_and(|of| of.title_written)
}
