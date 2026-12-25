//! What goes on while no window is there, as the store carries it out: the
//! app itself, until it is to quit, and the later starts of it, which have the
//! windows open again ([`crate::instance`]).

use nsh_core::desktop::QuitMode;
use nsh_core::element::desktop::{on_reopen, quit, set_quit_mode};
use nsh_core::prelude::*;

use super::Store;
use crate::instance::{Calls, Request};
use crate::model::Message;
use crate::model::background::Message as BackgroundMessage;

impl Store {
    /// Has the app go on as its last window closes, hears for as long as it
    /// is there who wants one back.
    pub(super) fn run_background(&self, mut calls: Calls) {
        let store = *self;
        set_quit_mode(QuitMode::Explicit);
        let open = move || store.dispatch(Message::Background(BackgroundMessage::Opening));
        // The Dock of a Mac.
        on_reopen(open);
        spawn(async move {
            while let Some(call) = calls.recv().await {
                // One that ends does not answer: who asked takes its place.
                if store.closing.get() {
                    continue;
                }
                match call.request {
                    Request::Open => open(),
                }
                call.done();
            }
        });
    }

    /// The app ends: what waits to be saved is, before the windows go and
    /// give their tabs up.
    pub(super) fn quit(&self) {
        if !self.closing.replace(true) {
            self.save();
            self.close_usage();
            quit();
        }
    }
}
