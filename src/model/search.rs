//! The search of all threads for words that were said: what is looked for in
//! each window, and what was found so far. The titles are in
//! [`super::chrome`], at once; the conversations are read by
//! [`crate::search`], away from the UI's thread, and what is found there
//! comes thread by thread.
//!
//! As another letter is typed, what was found stays as far as it still fits,
//! so that the list does not go and come back; what was looked for before is
//! given up.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use nsh_core::prelude::SharedString;

use super::find::Goal;
use super::tabs::Kind;
use super::{Effect, Model, Outcome, Reach, ThreadId, WindowId, chrome};
use crate::search::{Hit, Place, Request};
use crate::words::Words;

#[derive(Debug, Default)]
pub(crate) struct State {
    windows: BTreeMap<WindowId, Search>,
}

#[derive(Debug)]
struct Search {
    words: Words,
    /// In the order they are listed.
    hits: Vec<Hit>,
    /// Those are of what was typed before: the first that is found now takes
    /// their place.
    before: bool,
    /// Not every thread was looked through yet.
    looks: bool,
    /// The threads there was no conversation of.
    missed: Vec<ThreadId>,
}

#[derive(Debug, Clone)]
pub(crate) enum Message {
    /// More was found of what is looked for in the window now.
    Found(WindowId, Vec<Hit>),
    /// Every thread was looked through but these, which nothing is there of.
    Ended(WindowId, Vec<ThreadId>),
    /// The thread is to be shown at this message of it.
    Opened(WindowId, Hit),
}

pub(super) fn update(model: &mut Model, message: Message) -> Outcome {
    match message {
        Message::Found(window, hits) => {
            let Some(search) = model.search.windows.get_mut(&window) else {
                return Reach::Nothing.into();
            };
            if std::mem::take(&mut search.before) {
                search.hits.clear();
            }
            search.hits.extend(hits);
            Reach::Model.into()
        }
        Message::Ended(window, missed) => {
            let Some(search) = model.search.windows.get_mut(&window) else {
                return Reach::Nothing.into();
            };
            if std::mem::take(&mut search.before) {
                search.hits.clear();
            }
            search.looks = false;
            search.missed = missed;
            Reach::Model.into()
        }
        Message::Opened(window, hit) => {
            if !model.threads.contains_key(&hit.thread) {
                return Reach::Nothing.into();
            }
            // One that is archived has no tab: it is in the lists again.
            let mut effects = model.bring_back(hit.thread);
            effects.extend(model.show(window, Kind::Thread(hit.thread)));
            let goal = Goal {
                at: hit.at,
                text: hit.text,
            };
            model.find_message(hit.thread, hit.words.to_string(), goal);
            effects.push(Effect::FocusFind(hit.thread));
            effects.into()
        }
    }
}

impl Model {
    /// Something else is typed in the search of the window.
    pub(super) fn search_changed(&mut self, window: WindowId) -> Vec<Effect> {
        let words = Words::of(chrome::search(self, window)).filter(Words::are_enough);
        let windows = &mut self.search.windows;
        let Some(words) = words else {
            let was = windows.remove(&window);
            // What is still looked for is given up.
            return was
                .map(|_| Effect::LookForWords(window))
                .into_iter()
                .collect();
        };
        // A space more is nothing else.
        if windows
            .get(&window)
            .is_some_and(|before| before.words == words)
        {
            return Vec::new();
        }
        let hits = windows.remove(&window).map(|before| before.hits);
        let hits = hits.into_iter().flatten();
        let hits = hits.filter_map(|hit| hit.still(&words)).collect();
        let search = Search {
            words,
            hits,
            before: true,
            looks: true,
            missed: Vec::new(),
        };
        windows.insert(window, search);
        vec![Effect::LookForWords(window)]
    }
}

// Selects.

/// What is to be looked for, for the window: in the threads used last first,
/// then in those that are archived. None where nothing is.
pub(crate) fn wanted(model: &Model, window: WindowId) -> Option<Request> {
    let search = model.search.windows.get(&window)?;
    let archived = model.threads.values().filter(|thread| thread.archived);
    let mut archived: Vec<_> = archived.map(|of| (Reverse(of.changed_at), of.id)).collect();
    archived.sort_unstable();
    let archived = archived.into_iter().map(|(_, id)| id);
    let threads = model.recent.iter().copied().chain(archived);
    let places = threads.filter_map(|id| {
        let thread = model.threads.get(&id)?;
        Some(Place {
            thread: id,
            session: thread.session.clone()?,
            typed: thread.typed.clone(),
        })
    });
    Some(Request {
        words: search.words.clone(),
        places: places.collect(),
    })
}

/// What was found so far in the window.
pub(crate) fn hits(model: &Model, window: WindowId) -> Vec<Hit> {
    let search = model.search.windows.get(&window);
    search.map(|search| search.hits.clone()).unwrap_or_default()
}

/// Whether more may be found.
pub(crate) fn looks(model: &Model, window: WindowId) -> bool {
    let search = model.search.windows.get(&window);
    search.is_some_and(|search| search.looks)
}

/// How many conversations could not be looked through. One in a turn may have
/// nothing kept yet: that is no loss.
pub(crate) fn missed(model: &Model, window: WindowId) -> usize {
    let search = model.search.windows.get(&window);
    let missed = search.into_iter().flat_map(|search| &search.missed);
    let missed = missed.filter_map(|id| model.threads.get(id));
    missed.filter(|thread| !thread.status.in_turn()).count()
}

/// Whether something was found in the thread.
pub(super) fn has(model: &Model, window: WindowId, thread: ThreadId) -> bool {
    let search = model.search.windows.get(&window);
    search.is_some_and(|search| search.hits.iter().any(|hit| hit.thread == thread))
}

/// Whose a message is, as it is listed: the title, and whether it is archived.
pub(crate) fn whose(model: &Model, thread: ThreadId) -> (SharedString, bool) {
    let thread = model.threads.get(&thread);
    thread
        .map(|thread| (thread.title.clone(), thread.archived))
        .unwrap_or_default()
}
