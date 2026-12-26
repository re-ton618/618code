//! Newer releases of the app, as the store carries out what is wanted of them
//! ([`crate::model::updates`]). NSH's updater does the work; its own window,
//! which would ask in the app's place, is never shown.

use std::cell::Cell;

use nsh_core::prelude::*;
use nsh_core::runtime::{
    UpdatePrompt, UpdatePromptOptions, prompt_for_update, set_update_presenter,
};
use tokio::task::JoinHandle;

use super::Store;
use crate::model::Message;
use crate::model::updates::{self, Answer, Message as UpdateMessage, Order};
use crate::updates::{
    Newest, PAGE, forget_skipped, give_room_back, is_alone, is_skipped, look, throw_away,
};

/// The release that was found, as NSH holds it.
#[derive(Default)]
pub(super) struct Offer {
    of: Option<UpdatePrompt>,
    /// It is on its way.
    comes: Option<Spawned<()>>,
    /// What was here of one is on its way out.
    goes: Option<JoinHandle<()>>,
}

impl Store {
    /// Time went on, and there may be a newer release.
    pub(super) fn renew_release(&self) {
        let now = self.now();
        if self.peek(|model| updates::is_due(model, now)) {
            self.release(UpdateMessage::Due);
        }
    }

    pub(super) fn order_update(&self, order: Order) {
        match order {
            Order::Look => self.look_for_a_release(),
            Order::Get if self.is_a_phones() => self.get_on_a_phone(),
            Order::Get => self.get_release(),
            Order::Restart => self.start_release(),
            Order::ThrowAway => self.throw_release_away(),
            Order::OpenPage => drop(open_url(PAGE)),
        }
    }

    fn release(&self, message: UpdateMessage) {
        self.dispatch(Message::Updates(message));
    }

    fn look_for_a_release(&self) {
        let store = *self;
        let found = async move {
            let newest = look().await?;
            let version = match &newest {
                Newest::Newer(version, _) if !store.is_a_phones() => version.clone(),
                _ => return Ok((newest, true)),
            };
            // NSH looks once more, for what it then downloads. It was looked
            // before, as this says nothing where it finds none.
            store.offer.with(|of| of.of = None);
            set_update_presenter(move |offer| {
                store.offer.with(|of| of.of = Some(offer.clone()));
                true
            });
            prompt_for_update(UpdatePromptOptions::default().quiet(true)).await;
            // It is another one where a release came out meanwhile.
            let fits = store.offer.with(|of| {
                let of = of.of.as_ref().filter(|of| of.version == version.as_str());
                of.map(|of| of.can_install)
            });
            let fits = fits.ok_or_else(|| "The release could not be read twice".to_owned())?;
            let fits = fits && blocking(is_alone).await.unwrap_or_default();
            Ok((newest, fits))
        };
        self.owner.run(|| {
            spawn(async move {
                let found: Result<_, String> = found.await;
                if let Err(why) = &found {
                    log::warn!("618code: no newer release was found: {why}");
                }
                store.release(UpdateMessage::Looked(found.map_err(Into::into)));
            })
        });
    }

    /// NSH downloads it, and unpacks it beside the app: as that quits, it only
    /// has to be moved.
    fn get_release(&self) {
        let store = *self;
        let Some(offer) = self.offer.with(|of| of.of.clone()) else {
            return;
        };
        // Told of a percent at a time: it comes in many small parts.
        let last = Cell::new(None);
        let came = move |received: u64, total: Option<u64>| {
            let percent = total.map(|total| received * 100 / total.max(1));
            if last.replace(percent) != percent {
                store.release(UpdateMessage::Came { received, total });
            }
        };
        let goes = self.offer.with(|of| of.goes.take());
        let folder = data_dir();
        let comes = self.owner.run(|| {
            spawn(async move {
                // It takes all that is unpacked with it, and so this one too.
                if let Some(goes) = goes {
                    let _ = goes.await;
                }
                let mut done = offer.download(came).await;
                match (&done, folder) {
                    (Ok(()), _) => done = offer.install_on_quit().await,
                    (Err(why), Some(folder)) => {
                        let why = why.clone();
                        let _ = blocking(move || give_room_back(&folder, &why)).await;
                    }
                    _ => {}
                }
                store.release(UpdateMessage::IsReady(done.map_err(Into::into)));
            })
        });
        self.offer.with(|of| of.comes = Some(comes));
    }

    /// The system's own dialog says what is new and asks whether to install it,
    /// and then its installer does: how that went, neither tells.
    fn get_on_a_phone(&self) {
        let store = *self;
        let Some(folder) = data_dir() else {
            return;
        };
        self.owner.run(|| {
            spawn(async move {
                let noted = folder.clone();
                let _ = blocking(move || forget_skipped(&noted)).await;
                prompt_for_update(UpdatePromptOptions::default()).await;
                let skipped = blocking(move || is_skipped(&folder)).await;
                store.release(UpdateMessage::IsReady(Ok(())));
                if skipped.unwrap_or_default() {
                    store.release(UpdateMessage::Answered(Answer::Ignore));
                }
            })
        });
    }

    /// The app quits as the user has it quit, and starts again in the release.
    fn start_release(&self) {
        let store = *self;
        let Some(offer) = self.offer.with(|of| of.of.clone()) else {
            return;
        };
        self.owner.run(|| {
            spawn(async move {
                if let Err(why) = offer.install_and_restart().await {
                    store.release(UpdateMessage::NotStarted(why.into()));
                }
            })
        });
    }

    fn throw_release_away(&self) {
        if let Some(comes) = self.offer.with(|of| of.comes.take()) {
            comes.cancel();
        }
        let goes = self.owner.run(|| blocking(throw_away));
        self.offer.with(|of| of.goes = Some(goes));
    }
}
