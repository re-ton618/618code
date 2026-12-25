//! What turns speech into text, as the store asks OMP for it: which engines
//! there are, their downloads and the keys of their providers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use nsh_core::prelude::*;

use super::Store;
use crate::agent::Agent;
use crate::model::Message;
use crate::model::voice::Message as VoiceMessage;
use crate::model::voice::engines::{self, Keeping, Message as EngineMessage, Secret, Task};
use crate::omp::process::Programs;
use crate::omp::voice_engines::{self, downloads};

/// How often it is looked how far a download is.
const LOOKS: Duration = Duration::from_millis(500);

impl Store {
    /// Looks which engines there are, for a microphone that shows.
    pub(super) fn find_engines(&self) {
        if let Some(folder) = data_dir() {
            voice_engines::keep_files_in(&folder);
        }
        if self.peek(|model| model.settings.voice.on || model.settings.capri.on) {
            self.tell_engines(EngineMessage::Wanted);
        }
    }

    pub(super) fn voice_engines(&self, task: Task) {
        match task {
            Task::List => self.ask_omp(
                |omp| voice_engines::list(omp),
                |list| EngineMessage::Told(list.map_err(Into::into)),
            ),
            Task::ListMicrophones => self.ask_omp(
                |omp| Ok(voice_engines::microphones(omp)),
                |found| EngineMessage::MicrophonesTold(found.unwrap_or_default()),
            ),
            Task::Download(selector) => self.download_engine(selector),
            Task::EndDownload => {
                let goes_on = self.downloads.get();
                let programs = self.reached.get().of(Agent::OF_THE_APP).clone();
                // What came of it is told as it ends.
                drop(blocking(move || downloads::end(&*programs, &goes_on)));
            }
            Task::Keep(keeping, key) => self.keep_key(keeping, key),
        }
    }

    fn tell_engines(&self, message: EngineMessage) {
        self.dispatch(Message::Voice(VoiceMessage::Engines(message)));
    }

    /// Dispatches what `told` makes of the answer to `ask`, which waits for
    /// it on another thread.
    fn ask_omp<T: Send + 'static>(
        &self,
        ask: impl FnOnce(&dyn Programs) -> Result<T, String> + Send + 'static,
        told: impl FnOnce(Result<T, String>) -> EngineMessage + 'static,
    ) {
        let store = *self;
        let programs = self.reached.get().of(Agent::OF_THE_APP).clone();
        spawn(async move {
            let answer = blocking(move || ask(&*programs)).await;
            let answer = answer.unwrap_or_else(|error| Err(error.to_string()));
            store.tell_engines(told(answer));
        });
    }

    fn keep_key(&self, keeping: Keeping, key: Secret) {
        let provider = keeping.of();
        self.ask_omp(
            move |omp| voice_engines::keep_key(omp, &provider, &key),
            |kept| EngineMessage::Kept(keeping, kept.map_err(Into::into)),
        );
    }

    fn download_engine(&self, selector: SharedString) {
        let goes_on = Arc::new(AtomicBool::new(true));
        self.downloads.replace(goes_on.clone());
        self.follow_download(selector.clone());
        let ended = selector.clone();
        self.ask_omp(
            move |omp| {
                let outcome = downloads::download(omp, &selector);
                goes_on.store(false, Ordering::Release);
                outcome
            },
            |outcome| EngineMessage::Ended(ended, outcome.map_err(Into::into)),
        );
    }

    /// Tells how far the download is for as long as it goes on.
    fn follow_download(&self, selector: SharedString) {
        let store = *self;
        spawn(async move {
            while store.peek(|model| engines::downloads_now(model, &selector)) {
                let of = selector.clone();
                if let Ok(Some(percent)) = blocking(move || downloads::percent(&of)).await {
                    store.tell_engines(EngineMessage::Loaded(selector.clone(), percent));
                }
                timer(LOOKS).await;
            }
        });
    }
}
