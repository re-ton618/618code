//! The microphone, as the store reaches what hears it
//! ([`crate::omp::voice`]).

use std::sync::Arc;

use nsh_core::prelude::*;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

use super::{Composer, FRAME, Store};
use crate::agent::Millis;
use crate::model::voice::{Capture, Message as VoiceMessage, News, Order};
use crate::model::{Message, ThreadId};
use crate::omp::process::Programs;
use crate::omp::voice::{Dictation, Heard};

/// What the store has of it.
#[derive(Clone, Copy)]
pub(super) struct Voice {
    dictation: Stored<Dictation>,
    /// Counts what was heard. Most of it is how loud it is, ten times a
    /// second, which is no change of the model to who does not show it.
    heard: Signal<u32>,
}

impl Voice {
    /// And what it hears, for [`Store::hear_voice`].
    pub(super) fn new(programs: Arc<dyn Programs>) -> (Self, UnboundedReceiver<Heard>) {
        let (heard, hears) = unbounded_channel();
        let voice = Self {
            dictation: stored(Dictation::new(programs, heard)),
            heard: signal(0),
        };
        (voice, hears)
    }
}

impl Store {
    /// Something of what is spoken for the thread, as it is spoken: its
    /// readers run again only when this changes, and nothing else does.
    pub(crate) fn speech<T: PartialEq + Default + 'static>(
        &self,
        thread: ThreadId,
        read: impl Fn(&Capture) -> T + 'static,
    ) -> Memo<T> {
        let store = *self;
        computed(move || {
            store.voice.heard.get();
            store
                .peek(|model| model.voice.capture(thread).map(&read))
                .unwrap_or_default()
        })
    }

    pub(super) fn order_voice(&self, order: Order) {
        let starts = match &order {
            Order::Start(capture, voice) => Some((*capture, voice.clone())),
            Order::Stop(_) => None,
        };
        self.voice
            .dictation
            .with(|dictation| dictation.order(order));
        let Some((capture, voice)) = starts else {
            return;
        };
        let store = *self;
        spawn(async move {
            let launch = blocking(move || Dictation::launch(&voice)).await;
            let launch = launch.unwrap_or_else(|error| Err(error.to_string()));
            store.report_voice(|dictation, now, news| {
                dictation.launched(now, capture, launch, news);
            });
        });
    }

    /// Takes in what is heard for as long as the app is there.
    pub(super) async fn hear_voice(self, mut hears: UnboundedReceiver<Heard>) {
        while let Some(first) = hears.recv().await {
            self.report_voice(|dictation, now, news| {
                dictation.take(now, first, news);
                while let Ok(more) = hears.try_recv() {
                    dictation.take(now, more, news);
                }
            });
            timer(FRAME).await;
        }
    }

    /// Time went on: what listened long enough ends, and what rested is
    /// given up.
    pub(super) fn tidy_voice(&self) {
        if !self.peek(|model| model.voice.rests()) {
            self.dispatch(Message::Voice(VoiceMessage::Ticked));
        }
        let voice = self.peek(|model| model.settings.voice.clone());
        let now = self.now();
        self.voice
            .dictation
            .with(|dictation| dictation.tidy(now, &voice));
    }

    fn report_voice(&self, of: impl FnOnce(&mut Dictation, Millis, &mut Vec<(u32, News)>)) {
        let now = self.now();
        let mut news = Vec::new();
        self.voice
            .dictation
            .with(|dictation| of(dictation, now, &mut news));
        if !news.is_empty() {
            self.dispatch(Message::Voice(VoiceMessage::Heard(news)));
            self.voice.heard.update(|count| *count += 1);
        }
    }

    /// Puts the caret in the thread's composer, once what is to be before it
    /// is there.
    pub(super) fn place_caret(&self, thread: ThreadId, at: u32) {
        let store = *self;
        request_animation_frame(move |_| {
            let Composer { field, .. } = store.composer(thread);
            field.set_selection(at, at);
        });
    }
}
