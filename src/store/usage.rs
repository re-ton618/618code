//! Reading what the agents used, off the UI's thread ([`crate::ledger`]).
//! When, is the model's to say ([`crate::model::usage`]).

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nsh_core::prelude::*;

use super::Store;
use crate::agent::Agent;
use crate::ledger::{Closing, Ledger, Places};
use crate::model::Message;
use crate::model::usage::{self, Message as UsageMessage};

/// How long the prices of the models are not asked for again.
const PRICES_KEEP: Duration = Duration::from_secs(60 * 60);

pub(super) struct Books {
    /// Locked for as long as it reads, so never waited for on the UI's thread.
    ledger: Arc<Mutex<Ledger>>,
    closing: Closing,
    prices_asked: Option<Instant>,
}

impl Books {
    pub(super) fn new(places: Places) -> Self {
        let ledger = Ledger::new(places);
        Self {
            closing: ledger.closing(),
            ledger: Arc::new(Mutex::new(ledger)),
            prices_asked: None,
        }
    }
}

impl Store {
    /// Tells what is known already, then once more with new prices where
    /// those are to be asked for: OMP takes a second or two to list them.
    pub(super) fn read_usage(&self) {
        let store = *self;
        let now = nsh_core::time::now();
        let programs = self.reached.get().of(Agent::OF_THE_APP).clone();
        let (ledger, ask) = self.books.with(|books| {
            let asked = books.prices_asked;
            let ask = asked.is_none_or(|at| now.saturating_duration_since(at) >= PRICES_KEEP);
            if ask {
                books.prices_asked = Some(now);
            }
            (books.ledger.clone(), ask)
        });
        let clock = Self::epoch();
        spawn(async move {
            let read = {
                let ledger = ledger.clone();
                move || {
                    let mut ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
                    ledger.read().then(|| ledger.reports(clock))
                }
            };
            // The app closes, and nothing is to be asked any more.
            let Some(read) = blocking(read).await.transpose() else {
                return;
            };
            store.tell_usage(read);
            if !ask {
                return;
            }
            let printed = blocking(move || programs.ask(&["models", "--json"])).await;
            match printed {
                Ok(Ok(printed)) => {
                    let read = move || {
                        let mut ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
                        ledger.told_prices(&printed);
                        ledger.reports(clock)
                    };
                    store.tell_usage(blocking(read).await);
                }
                Ok(Err(why)) => log::warn!("618code: the prices are not known: {why}"),
                Err(error) => log::warn!("618code: the prices are not known: {error}"),
            }
        });
    }

    fn tell_usage(&self, read: Result<Vec<crate::ledger::Report>, tokio::task::JoinError>) {
        let reports = read
            .inspect_err(|error| log::error!("618code: the usage is not read: {error}"))
            .unwrap_or_default();
        self.dispatch(Message::Usage(UsageMessage::Read(reports)));
    }

    /// Keeps what was read and is not kept yet, as the app closes. A read
    /// that goes on ends first; what is told here is when both are done.
    pub(super) fn close_usage(&self) -> impl Future<Output = ()> + use<> {
        let ledger = self.books.with(|books| {
            books.closing.begin();
            books.ledger.clone()
        });
        let kept = blocking(move || {
            let mut ledger = ledger.lock().unwrap_or_else(PoisonError::into_inner);
            ledger.close();
        });
        async move {
            if let Err(error) = kept.await {
                log::error!("618code: the usage is not kept: {error}");
            }
        }
    }

    /// Reads it again while it is in sight.
    pub(super) fn renew_ledger(&self) {
        let now = self.now();
        if self.peek(|model| usage::is_due(model, now)) {
            self.dispatch(Message::Usage(UsageMessage::Due));
        }
    }
}
