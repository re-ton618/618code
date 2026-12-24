//! Capri, as the store reaches what she thinks and speaks with
//! ([`crate::omp::capri`]), and her key, which the system hears whichever
//! app has the keyboard.

use std::sync::Arc;

use nsh_core::element::desktop::{on_app_quit, register_global_shortcut};
use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::Store;
use crate::agent::Millis;
use crate::model::Message;
use crate::model::capri::{KEY, Message as CapriMessage, Order};
use crate::omp::capri::{Capri, Heard};
use crate::omp::process::Programs;

/// And what came of what she was told, for [`Store::run_capri`].
pub(super) fn new(programs: Arc<dyn Programs>) -> (Stored<Capri>, UnboundedReceiver<Heard>) {
    let (heard, hears) = unbounded_channel();
    (stored(Capri::new(programs, heard)), hears)
}

impl Store {
    pub(super) fn order_capri(&self, order: Order) {
        self.report_capri(|capri, now, volume, news| {
            capri.order(now, order, volume, news);
        });
    }

    /// Hears for as long as the app is there, and has her key while she is
    /// turned on.
    pub(super) fn run_capri(&self, mut hears: UnboundedReceiver<Heard>) {
        let store = *self;
        spawn(async move {
            while let Some(heard) = hears.recv().await {
                store.report_capri(|capri, now, volume, news| {
                    capri.take(now, heard, volume, news);
                });
            }
        });
        on_app_quit(move || {
            store.capri.with(Capri::end);
            std::future::ready(())
        });
        let on = self.select(|model| model.settings.capri.on);
        effect(move || {
            if on.get() {
                untracked(|| store.take_key());
            }
        });
    }

    /// Has the system tell of her key until the caller's owner goes.
    fn take_key(&self) {
        let store = *self;
        let tell = move |message| store.dispatch(Message::Capri(message));
        let given = register_global_shortcut(KEY, move || tell(CapriMessage::Pressed));
        spawn(async move { tell(CapriMessage::KeyTold(given.await)) });
    }

    pub(super) fn tidy_capri(&self) {
        self.capri.with(|capri| capri.tidy(self.now()));
    }

    fn report_capri(&self, of: impl FnOnce(&mut Capri, Millis, u8, &mut Vec<CapriMessage>)) {
        let now = self.now();
        let volume = self.peek(|model| model.settings.volume);
        let mut news = Vec::new();
        self.capri.with(|capri| of(capri, now, volume, &mut news));
        for news in news {
            self.dispatch(Message::Capri(news));
        }
    }
}
