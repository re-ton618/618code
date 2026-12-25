//! The pictures in what the agents say, each as it was when its text was
//! written: a copy of the app's own is what shows ([`crate::pictures`]), under
//! the place of the text in its conversation. So an old answer keeps its picture
//! though the agent draws another under the same name.
//!
//! A copy is taken as a text with a picture is drawn while it is written, and
//! for good as that is whole, whether anybody looks at the thread or not. Of
//! what was said before there is a copy, or the file is taken as it is now. One
//! that is not there is looked for again as its text is drawn anew, and as a
//! turn ends: an agent may tell of a picture before it is made.
//!
//! On a phone the computer is asked for it, and what that gives is kept in the
//! same way.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};

use nsh_core::cache_dir;
use nsh_core::prelude::*;
use tokio::sync::oneshot;

use super::Store;
use crate::agent::Millis;
use crate::markdown;
use crate::model::pictures::{Shows, shows, text};
use crate::model::{EntryId, Model, ThreadId, computer, select};
use crate::pictures::{self, Found, UNREADABLE};

/// What there is at an address.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Picture {
    #[default]
    Looking,
    /// It is in this file, and so large in pixels.
    Shown {
        file: SharedString,
        /// The one the agent named.
        named: SharedString,
        width: u32,
        height: u32,
    },
    /// There is none to show, and why.
    Missing(SharedString),
}

/// How one is looked for, the later the more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum How {
    /// The copy or, without one, what is there now.
    Kept,
    /// What is there now: the text is still written.
    Now,
    /// The same, for good.
    ForGood,
}

/// A text of a thread, and what is written down of its pictures.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Place {
    thread: ThreadId,
    entry: EntryId,
    /// No other text has this name, in no other run of the app either.
    name: String,
    /// More of the text still comes.
    grows: bool,
}

pub(super) struct Pictures {
    /// By the name of the text and the address in it.
    known: HashMap<(String, SharedString), Looked>,
    /// When the app started, in milliseconds of the system's clock: what tells a
    /// thread without a session from one of another run.
    run: Millis,
}

impl Pictures {
    pub(super) fn new(run: Millis) -> Self {
        Self {
            known: HashMap::new(),
            run,
        }
    }
}

struct Looked {
    picture: Signal<Picture>,
    /// How it is being looked for now, and is to be after that.
    looks: Option<How>,
    next: Option<How>,
    /// It was taken for good.
    settled: bool,
    /// It was found, but could not be drawn.
    broken: bool,
    /// Who waits for what comes of it.
    waits: Vec<oneshot::Sender<Picture>>,
}

impl Store {
    /// The picture at `address` in this text of the thread. It is looked for as
    /// long as what asks for it is there.
    pub(crate) fn picture(
        &self,
        thread: ThreadId,
        entry: EntryId,
        address: SharedString,
    ) -> Memo<Picture> {
        let store = *self;
        let run = self.pictures.with(|of| of.run);
        // A conversation that is begun anew has other texts under its numbers.
        let place = self.select(move |model| place(model, run, thread, entry));
        let in_turn = self.select(move |model| {
            let thread = model.threads.get(&thread);
            thread.is_some_and(|thread| thread.status.in_turn())
        });
        // A phone looks for it there.
        let is_there = self.select(computer::is_there);
        let of = address.clone();
        effect(move || {
            in_turn.get();
            is_there.get();
            if let Some(place) = place.get() {
                untracked(|| store.look_for_picture(&place, &of, false));
            }
        });
        // On a phone it is another place once the text is whole: what was there
        // stays until that is known.
        let before = RefCell::new(Picture::Looking);
        computed(move || {
            let Some(place) = place.get() else {
                return Picture::Looking;
            };
            let now = store.known_picture(&place, &address).get();
            if now == Picture::Looking {
                return before.borrow().clone();
            }
            before.replace(now.clone());
            now
        })
    }

    /// The same once, for who asks from a phone.
    pub(super) fn picture_now(
        &self,
        thread: ThreadId,
        entry: EntryId,
        address: SharedString,
    ) -> Option<impl Future<Output = Picture> + use<>> {
        let place = self.place(thread, entry)?;
        self.look_for_picture(&place, &address, false);
        let of = (place.name, address);
        let (tells, told) = oneshot::channel();
        self.pictures.with(|pictures| {
            let looked = pictures.known.get_mut(&of)?;
            if looked.looks.is_some() {
                looked.waits.push(tells);
            } else {
                let _ = tells.send(looked.picture.get_untracked());
            }
            Some(())
        })?;
        Some(async move { told.await.unwrap_or(Picture::Missing(UNREADABLE.into())) })
    }

    /// Takes the pictures of these texts for good.
    pub(super) fn keep_pictures(&self, texts: Vec<(ThreadId, EntryId)>) {
        if texts.is_empty() || self.is_a_phones() {
            return;
        }
        for (thread, entry) in texts {
            let addresses = self.peek(|model| text(model, thread, entry).map(markdown::pictures));
            let place = self.place(thread, entry);
            for address in addresses.unwrap_or_default() {
                if let Some(place) = &place {
                    self.look_for_picture(place, &address.into(), true);
                }
            }
        }
    }

    /// Deletes the copies that are old.
    pub(super) fn tidy_pictures(&self) {
        if let Some(all) = self.pictures_in() {
            drop(blocking(move || pictures::tidy(&all)));
        }
    }

    /// Where the copies are, if the system gives the app a folder.
    pub(super) fn pictures_in(&self) -> Option<PathBuf> {
        let folder = match self.is_a_phones() {
            true => cache_dir(),
            false => data_dir(),
        };
        Some(folder?.join("pictures"))
    }

    fn place(&self, thread: ThreadId, entry: EntryId) -> Option<Place> {
        let run = self.pictures.with(|of| of.run);
        self.peek(|model| place(model, run, thread, entry))
    }

    fn known_picture(&self, place: &Place, address: &SharedString) -> Signal<Picture> {
        let owner = self.owner;
        self.pictures.with(|pictures| {
            let of = (place.name.clone(), address.clone());
            let looked = pictures.known.entry(of).or_insert_with(|| Looked {
                picture: owner.run(|| signal(Picture::Looking)),
                looks: None,
                next: None,
                settled: false,
                broken: false,
                waits: Vec::new(),
            });
            looked.picture
        })
    }

    /// Looks for one that is not known yet, or for all of them `for_good`.
    fn look_for_picture(&self, place: &Place, address: &SharedString, for_good: bool) {
        let picture = self.known_picture(place, address);
        let of = (place.name.clone(), address.clone());
        let how = match (for_good, place.grows) {
            (true, _) => How::ForGood,
            (false, true) => How::Now,
            (false, false) => How::Kept,
        };
        let begins = self.pictures.with(|pictures| {
            let looked = pictures.known.get_mut(&of)?;
            if let Some(looks) = looked.looks {
                looked.next = looked.next.max((how > looks).then_some(how));
                return None;
            }
            let is_shown = matches!(picture.get_untracked(), Picture::Shown { .. });
            if is_shown && !looked.broken && (looked.settled || how != How::ForGood) {
                return None;
            }
            // The copy is no good.
            let how = match std::mem::take(&mut looked.broken) {
                true => how.max(How::Now),
                false => how,
            };
            looked.looks = Some(how);
            Some(how)
        });
        let Some(mut how) = begins else {
            return;
        };
        let (store, place) = (*self, place.clone());
        // It outlives the view that asked.
        self.owner.run(|| {
            spawn(async move {
                loop {
                    let found = store.find_picture(&place, &of.1, how).await;
                    let next = store.pictures.with(|pictures| {
                        let looked = pictures.known.get_mut(&of)?;
                        looked.settled = how == How::ForGood && matches!(found, Some(Ok(_)));
                        looked.looks = looked.next.take();
                        looked.looks
                    });
                    if let Some(next) = next {
                        how = next;
                        continue;
                    }
                    let now = match found {
                        Some(found) => shown(found),
                        // The computer is not there.
                        None => picture.get_untracked(),
                    };
                    let waits = store.pictures.with(|pictures| {
                        let looked = pictures.known.get_mut(&of);
                        looked.map(|looked| std::mem::take(&mut looked.waits))
                    });
                    for wait in waits.into_iter().flatten() {
                        // Whoever asked may be gone.
                        let _ = wait.send(now.clone());
                    }
                    picture.set(now);
                    return;
                }
            });
        });
    }

    /// None where the computer is to be asked, and is not there.
    async fn find_picture(
        self,
        place: &Place,
        address: &SharedString,
        how: How,
    ) -> Option<Result<(Found, Option<PathBuf>), String>> {
        let of = pictures::folder_of(&format!("{} {address}", place.name));
        let keeps = self.pictures_in().map(|all| all.join(of));
        if how == How::Kept
            && let Some(keeps) = keeps.clone()
        {
            let kept = looked(move || pictures::kept(&keeps).ok_or_else(String::new));
            if let Ok(found) = kept.await {
                return Some(Ok((found, self.named(place, address).await)));
            }
        }
        if self.is_a_phones() {
            let Some(keeps) = keeps else {
                return Some(Err("This phone gives the app no folder.".to_owned()));
            };
            let found = self.picture_there(place.thread, place.entry, address, keeps);
            return Some(found.await?.map(|found| (found, None)));
        }
        let folder = self.peek(|model| select::folder(model, place.thread));
        let of = address.clone();
        let found = looked(move || {
            let folder = folder.as_ref().map(|folder| Path::new(folder.as_str()));
            let taken = pictures::take(&of, folder, keeps.as_deref());
            // It may be gone since the text was drawn first.
            taken.or_else(|why| keeps.and_then(|keeps| pictures::kept(&keeps)).ok_or(why))
        });
        Some(match found.await {
            Ok(found) => Ok((found, self.named(place, address).await)),
            Err(why) => Err(why),
        })
    }

    /// The file that the agent named, which only the computer has.
    async fn named(self, place: &Place, address: &SharedString) -> Option<PathBuf> {
        if self.is_a_phones() {
            return None;
        }
        let folder = self.peek(|model| select::folder(model, place.thread));
        let address = address.clone();
        let named = blocking(move || {
            let folder = folder.as_ref().map(|folder| Path::new(folder.as_str()));
            pictures::named(&address, folder)
        });
        named.await.ok().flatten()
    }

    /// The picture that was found there could not be drawn: it may not be whole
    /// yet.
    pub(crate) fn picture_broke(&self, thread: ThreadId, entry: EntryId, address: &SharedString) {
        let Some(place) = self.place(thread, entry) else {
            return;
        };
        let broke = self.pictures.with(|pictures| {
            let looked = pictures.known.get_mut(&(place.name, address.clone()))?;
            looked.broken = true;
            Some(looked.picture)
        });
        if let Some(picture) = broke {
            picture.set(Picture::Missing(UNREADABLE.into()));
        }
    }
}

fn shown(found: Result<(Found, Option<PathBuf>), String>) -> Picture {
    let told = |file: &Path| SharedString::from(file.to_string_lossy().into_owned());
    match found {
        Ok((found, named)) => Picture::Shown {
            file: told(&found.file),
            named: told(named.as_ref().unwrap_or(&found.file)),
            width: found.width,
            height: found.height,
        },
        Err(why) => Picture::Missing(why.into()),
    }
}

fn place(model: &Model, run: Millis, thread: ThreadId, entry: EntryId) -> Option<Place> {
    let Shows {
        session,
        nth,
        sums_up,
        grows,
    } = shows(model, thread, entry)?;
    let name = if model.computer.is_some() {
        // A phone has only the last texts, under numbers that may be others'
        // once the computer started again: what a text says tells them apart.
        let of = computer::reached(model).map(String::from);
        let mut says = DefaultHasher::new();
        text(model, thread, entry)
            .filter(|_| !grows)
            .hash(&mut says);
        let says = says.finish();
        format!(
            "{} {} {} {says:x}",
            of.unwrap_or_default(),
            thread.0,
            entry.0
        )
    } else {
        let session = session.map_or_else(|| format!("{run}/{}", thread.0), |of| of.to_string());
        format!("{session} {} {nth}", if sums_up { "sum" } else { "text" })
    };
    Some(Place {
        thread,
        entry,
        name,
        grows,
    })
}

/// What `looks` finds, off the UI's thread.
pub(super) async fn looked(
    looks: impl FnOnce() -> Result<Found, String> + Send + 'static,
) -> Result<Found, String> {
    blocking(looks).await.unwrap_or_else(|error| {
        log::error!("618code: a picture is not looked for: {error}");
        Err(UNREADABLE.to_owned())
    })
}
