//! What goes on while no window is there, as the store carries it out: the
//! app itself, until it is to quit; the later starts of it, which have the
//! windows open again ([`crate::instance`]); and the computer, which stays
//! awake while an agent works ([`crate::awake`]).

use std::any::Any;
use std::sync::Arc;

use nsh_core::desktop::QuitMode;
use nsh_core::element::desktop::{on_app_quit, on_reopen, set_quit_mode};
use nsh_core::prelude::*;

use super::Store;
use crate::awake::Awake;
use crate::instance::{Calls, Request};
use crate::model::Message;
use crate::model::background::{self, Message as BackgroundMessage};

/// What keeps the computer awake, and whether it does.
pub(super) struct Wakefulness {
    system: Arc<dyn Awake>,
    wanted: bool,
    /// The system was asked and has not answered yet.
    asked: bool,
    /// It stays awake until this is dropped.
    held: Option<Box<dyn Any + Send>>,
}

impl Wakefulness {
    pub(super) fn new(system: Arc<dyn Awake>) -> Self {
        Self {
            system,
            wanted: false,
            asked: false,
            held: None,
        }
    }
}

impl Store {
    /// Has the app go on as its last window closes, hears for as long as it
    /// is there who wants one back, and minds the computer's sleep.
    pub(super) fn run_background(&self, mut calls: Calls) {
        let store = *self;
        set_quit_mode(QuitMode::Explicit);
        // The system ends it too, as the user logs out.
        on_app_quit(move || {
            store.keep_all();
            std::future::ready(())
        });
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
        let works = self.select(background::keeps_awake);
        effect(move || {
            let works = works.get();
            untracked(|| store.stay_awake(works));
        });
    }

    /// The computer is to stay awake, or may sleep from now on.
    fn stay_awake(&self, wanted: bool) {
        let system = self.wakefulness.with(|of| {
            of.wanted = wanted;
            if !wanted {
                of.held = None;
            }
            let asks = wanted && of.held.is_none() && !of.asked;
            of.asked |= asks;
            asks.then(|| of.system.clone())
        });
        let Some(system) = system else {
            return;
        };
        let store = *self;
        self.owner.run(|| {
            spawn(async move {
                let held = blocking(move || system.hold()).await;
                let held = held.unwrap_or_else(|error| Err(error.to_string()));
                store.wakefulness.with(|of| {
                    of.asked = false;
                    match held {
                        // The agent may be done by now.
                        Ok(held) => of.held = of.wanted.then_some(held),
                        Err(error) => log::warn!("618code: the computer may sleep: {error}"),
                    }
                });
            });
        });
    }

    /// The app ends: what waits to be saved is, before the windows go and
    /// give their tabs up.
    pub(super) fn quit(&self) {
        if !self.closing.get() {
            self.keep_all();
            self.quit_without_notices();
        }
    }

    /// The app ends, and nothing that is told from now on is to be kept.
    fn keep_all(&self) {
        self.closing.replace(true);
        self.save();
        self.agents.with(|agents| agents.quits());
        self.close_usage();
    }
}
