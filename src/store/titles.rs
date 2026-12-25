//! A title for a thread whose agent writes none, which OMP does then, off the
//! UI's thread ([`crate::omp::titles`]).

use nsh_core::prelude::*;

use super::Store;
use crate::agent::{Agent, Event, Report, ThreadId};
use crate::model::Message;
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
                said: thread.said_first_and_last(),
                at,
            })
        });
        let (Some(wanted), Some(data)) = (wanted, data_dir()) else {
            return;
        };
        let omp = self.reached.get().of(Agent::OF_THE_APP).clone();
        spawn(async move {
            let folder = data.join(titles::FOLDER);
            let written = blocking(move || titles::ask(&*omp, &folder, &wanted)).await;
            match written.unwrap_or_else(|error| Err(error.to_string())) {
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
