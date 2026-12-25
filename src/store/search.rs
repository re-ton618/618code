//! Looking for words in what was said in all threads, off the UI's thread
//! ([`crate::search`]), and the field of the strip that finds them within one.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nsh_core::prelude::*;
use tokio::sync::mpsc::unbounded_channel;

use super::{FRAME, Store};
use crate::agents::Reached;
use crate::model::search::{self, Message as SearchMessage};
use crate::model::{Message, ThreadId, WindowId, find};
use crate::search::Library;
use crate::{omp, pi};

/// How long nothing more is to be typed before it is looked for: the letters
/// of a word come faster than that.
const TYPED: Duration = Duration::from_millis(120);
/// How long the strip in a thread rests between two looks through an entry
/// that text streams into.
const RESTS: Duration = Duration::from_millis(250);

/// The conversations of all agents.
pub(super) fn library(reached: &Reached) -> Arc<Library> {
    let omp = omp::sessions::within(reached.omp.sessions());
    let pi = pi::sessions::within(reached.pi.sessions());
    Arc::new(Library::new(vec![Box::new(omp), Box::new(pi)]))
}

impl Store {
    /// Looks for what is typed in the search of the window; what was looked
    /// for there before is given up.
    pub(super) fn look_for_words(&self, window: WindowId) {
        let given_up = Arc::new(AtomicBool::new(false));
        let before = self
            .looks
            .with(|looks| looks.insert(window, given_up.clone()));
        if let Some(before) = before {
            before.store(true, Ordering::Relaxed);
        }
        if self.peek(|model| !search::looks(model, window)) {
            return;
        }
        let store = *self;
        let tell = move |message| store.dispatch(Message::Search(message));
        spawn(async move {
            timer(TYPED).await;
            let is_given_up = || given_up.load(Ordering::Relaxed);
            if is_given_up() {
                return;
            }
            let Some(request) = store.peek(|model| search::wanted(model, window)) else {
                return;
            };
            let library = store.library.get();
            let epoch = untracked(|| store.epoch.get());
            let (found, mut comes) = unbounded_channel();
            let given = given_up.clone();
            // It tells of its end by letting go of `found`.
            let looked = blocking(move || {
                library.look(&request, epoch, &given, |hits| {
                    let _ = found.send(hits);
                })
            });
            while let Some(mut hits) = comes.recv().await {
                while let Ok(more) = comes.try_recv() {
                    hits.extend(more);
                }
                if is_given_up() {
                    return;
                }
                tell(SearchMessage::Found(window, hits));
                timer(FRAME).await;
            }
            let missed = looked.await;
            if !is_given_up() {
                tell(SearchMessage::Ended(window, missed.unwrap_or_default()));
            }
        });
    }

    /// The handle of the field of the thread's strip.
    pub(crate) fn find_field(&self, thread: ThreadId) -> ElementRef {
        let owner = self.owner;
        self.finds.with(|finds| {
            *finds
                .entry(thread)
                .or_insert_with(|| owner.run(element_ref))
        })
    }

    pub(super) fn rest_find(&self, thread: ThreadId) {
        let store = *self;
        spawn(async move {
            timer(RESTS).await;
            store.dispatch(Message::Find(find::Message::Rested(thread)));
        });
    }

    /// Gives that field the keyboard, all of what is in it selected. Its tab
    /// may be made in this frame.
    pub(super) fn focus_find(&self, thread: ThreadId) {
        let store = *self;
        request_animation_frame(move |_| {
            let field = store.find_field(thread);
            let told = store.peek(|model| find::told(model, thread));
            let length = told.map_or(0, |told| told.query.encode_utf16().count());
            field.focus();
            field.set_selection(0, length as u32);
        });
    }
}
