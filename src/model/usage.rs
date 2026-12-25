//! The Usage tab: the period it tells of, and what the agents used in each
//! ([`crate::ledger`]). It is read as the tab comes in sight and every few
//! seconds while it is; nothing is read for a tab that nobody sees.

use std::collections::BTreeSet;
use std::rc::Rc;

use nsh_core::prelude::SharedString;

use super::tabs::Kind;
use super::{Effect, Millis, Model, Outcome, Reach, ThreadId};
use crate::ledger::{Period, Report};

/// How long what was read is good for.
const KEEPS: Millis = 10_000;

#[derive(Debug, Default)]
pub(crate) struct State {
    pub(crate) period: Period,
    /// One for each period; empty until the first was read.
    reports: Vec<Rc<Report>>,
    /// It is being read, or when it last was.
    reading: bool,
    read_at: Option<Millis>,
    /// The lists that show all they have.
    unfolded: BTreeSet<List>,
}

/// A list that is cut to what used the most.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum List {
    Models,
    Projects,
    Threads,
    Tools,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    PeriodChosen(Period),
    /// The list shows all it has, or is cut again.
    ListPressed(List),
    /// What was read may be old by now.
    Due,
    /// What the agents used, or nothing where that was not to be found out.
    Read(Vec<Report>),
}

pub(super) fn update(model: &mut Model, now: Millis, message: Message) -> Outcome {
    let state = &mut model.usage;
    match message {
        Message::PeriodChosen(period) => state.period = period,
        Message::ListPressed(list) => {
            if !state.unfolded.remove(&list) {
                state.unfolded.insert(list);
            }
        }
        Message::Due => return Reach::Nothing.into(),
        Message::Read(reports) => {
            state.reading = false;
            state.read_at = Some(now);
            if state.reports.iter().map(|of| &**of).eq(&reports) {
                return Reach::Nothing.into();
            }
            state.reports = reports.into_iter().map(Rc::new).collect();
        }
    }
    Reach::Model.into()
}

impl Model {
    /// Reads what was used where the tab shows and that is not known, or
    /// not any more.
    pub(super) fn see_usage(&mut self, now: Millis) -> Option<Effect> {
        is_due(self, now).then(|| {
            self.usage.reading = true;
            Effect::ReadUsage
        })
    }
}

// Selects.

pub(crate) fn is_due(model: &Model, now: Millis) -> bool {
    let State {
        reading, read_at, ..
    } = model.usage;
    !reading
        && read_at.is_none_or(|at| now - at >= KEEPS)
        && model
            .windows
            .iter()
            .any(|window| window.tabs.shows(Kind::Usage))
}

/// What was used in the period that is chosen; none before it was read.
pub(crate) fn report(model: &Model) -> Option<Rc<Report>> {
    let of = |report: &&Rc<Report>| report.period == model.usage.period;
    model.usage.reports.iter().find(of).cloned()
}

pub(crate) fn is_unfolded(model: &Model, list: List) -> bool {
    model.usage.unfolded.contains(&list)
}

/// The thread of this app that has one of these sessions, and its title.
pub(crate) fn thread(model: &Model, sessions: &[SharedString]) -> Option<(ThreadId, SharedString)> {
    let mut threads = model.threads.values();
    let of = threads.find(|thread| {
        let session = thread.session.as_ref();
        !thread.archived && session.is_some_and(|session| sessions.contains(session))
    });
    of.map(|thread| (thread.id, thread.title.clone()))
}
