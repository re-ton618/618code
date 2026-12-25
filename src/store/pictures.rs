//! The pictures in what the agents say: looked up as they are drawn, off the
//! UI's thread ([`crate::pictures`]), once for each address in a thread. One
//! that is not there is looked for again as its text is drawn anew, and as a
//! turn ends: an agent may tell of a picture before it is made.

use std::collections::HashMap;
use std::path::Path;

use nsh_core::image::loader::loader;
use nsh_core::prelude::*;

use super::Store;
use crate::model::{ThreadId, select};
use crate::pictures::{self, UNREADABLE};

/// What there is at an address.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) enum Picture {
    #[default]
    Looking,
    /// It is in this file, and so large in pixels.
    Shown {
        file: SharedString,
        width: u32,
        height: u32,
    },
    /// There is none to show, and why.
    Missing(SharedString),
}

pub(super) type Pictures = Stored<HashMap<(ThreadId, SharedString), Looked>>;

pub(super) struct Looked {
    picture: Signal<Picture>,
    /// It is being looked for now.
    looking: bool,
    /// It was found, but could not be drawn.
    broken: bool,
}

impl Store {
    /// The picture at `address` in a text of the thread. It is looked for as
    /// long as what asks for it is there.
    pub(crate) fn picture(&self, thread: ThreadId, address: SharedString) -> Memo<Picture> {
        let store = *self;
        let picture = self.pictures.with(|pictures| {
            let looked = pictures
                .entry((thread, address.clone()))
                .or_insert_with(|| Looked {
                    picture: store.owner.run(|| signal(Picture::Looking)),
                    looking: false,
                    broken: false,
                });
            looked.picture
        });
        let in_turn = self.select(move |model| {
            let thread = model.threads.get(&thread);
            thread.is_some_and(|thread| thread.status.in_turn())
        });
        effect(move || {
            in_turn.get();
            untracked(|| store.look_for_picture(thread, &address));
        });
        computed(move || picture.get())
    }

    fn look_for_picture(&self, thread: ThreadId, address: &SharedString) {
        let of = (thread, address.clone());
        let begins = self.pictures.with(|pictures| {
            let looked = pictures.get_mut(&of)?;
            let is_shown = matches!(looked.picture.get_untracked(), Picture::Shown { .. });
            if looked.looking || is_shown {
                return None;
            }
            looked.looking = true;
            Some((looked.picture, std::mem::take(&mut looked.broken)))
        });
        let Some((picture, was_broken)) = begins else {
            return;
        };
        let store = *self;
        let folder = self.peek(|model| select::folder(model, thread));
        let keeps = data_dir().map(|data| data.join("pictures"));
        let address = address.clone();
        // It outlives the view that asked.
        self.owner.run(|| {
            spawn(async move {
                let found = blocking(move || {
                    if was_broken {
                        // NSH keeps what it read of a file, and that was not
                        // all of it.
                        loader().clear();
                    }
                    let folder = folder.as_ref().map(|folder| Path::new(folder.as_str()));
                    pictures::look(&address, folder, keeps.as_deref())
                });
                let found = found.await.unwrap_or_else(|error| {
                    log::error!("618code: a picture is not looked for: {error}");
                    Err(UNREADABLE.to_owned())
                });
                store.pictures.with(|pictures| {
                    if let Some(looked) = pictures.get_mut(&of) {
                        looked.looking = false;
                    }
                });
                picture.set(match found {
                    Ok(found) => Picture::Shown {
                        file: found.file.to_string_lossy().into_owned().into(),
                        width: found.width,
                        height: found.height,
                    },
                    Err(why) => Picture::Missing(why.into()),
                });
            });
        });
    }

    /// The picture that was found there could not be drawn: it may not be whole
    /// yet.
    pub(crate) fn picture_broke(&self, thread: ThreadId, address: &SharedString) {
        let broke = self.pictures.with(|pictures| {
            let looked = pictures.get_mut(&(thread, address.clone()))?;
            looked.broken = true;
            Some(looked.picture)
        });
        if let Some(picture) = broke {
            picture.set(Picture::Missing(UNREADABLE.into()));
        }
    }
}
