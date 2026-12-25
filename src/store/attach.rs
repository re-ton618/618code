//! Pictures and files that go with a message from a phone. Its pickers give
//! bytes and no path, so what was picked is kept in the app's cache folder,
//! where the message finds it by the time it goes out.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use nsh_core::cache_dir;
use nsh_core::picker::{FilePickRequest, PickRequest, PickedFile, PickedStatus};
use nsh_core::prelude::*;

use super::Store;
use crate::model::threads::Message as ThreadMessage;
use crate::model::{Message, ThreadId};

/// The most that are picked at once.
const MOST: u32 = 10;
/// The longer side of a picture, in pixels: a model sees no more of it, and it
/// goes over mobile data.
const LONGER_SIDE: i32 = 2048;
/// The largest file.
const LARGEST: u64 = 20 * 1024 * 1024;

impl Store {
    /// Lets the user pick pictures to go with the thread's next message.
    /// `tell` hears why one does not.
    pub(crate) fn attach_pictures(&self, thread: ThreadId, tell: impl Fn(SharedString) + 'static) {
        let mut wanted = PickRequest::new(true, MOST);
        wanted.max_dimension = Some(DevicePixels(LONGER_SIDE));
        self.keep_picked(thread, pick_images(wanted), tell);
    }

    /// The same with files of any kind.
    pub(crate) fn attach_files(&self, thread: ThreadId, tell: impl Fn(SharedString) + 'static) {
        let wanted = FilePickRequest::new(true, MOST).max_size(LARGEST);
        self.keep_picked(thread, pick_files(wanted), tell);
    }

    fn keep_picked(
        &self,
        thread: ThreadId,
        picked: impl Future<Output = Vec<PickedFile>> + 'static,
        tell: impl Fn(SharedString) + 'static,
    ) {
        let store = *self;
        let folder = cache_dir().map(|folder| folder.join("attached"));
        self.owner.run(|| {
            spawn(async move {
                let (picked, too_large): (Vec<_>, Vec<_>) = picked
                    .await
                    .into_iter()
                    .partition(|file| file.status != PickedStatus::TooLarge);
                if let Some(file) = too_large.first() {
                    let most = LARGEST / 1024 / 1024;
                    tell(
                        format!("{} is larger than {most} MB, and was left out.", file.name).into(),
                    );
                }
                let Some(folder) = folder.filter(|_| !picked.is_empty()) else {
                    return;
                };
                let first = Self::epoch();
                let kept = blocking(move || keep(&folder, first, &picked)).await;
                match kept {
                    Ok(Ok(files)) => {
                        let attached = ThreadMessage::Attached(thread, files);
                        store.dispatch(Message::Threads(attached));
                    }
                    Ok(Err(why)) => tell(format!("It could not be attached: {why}").into()),
                    Err(_) => tell("It could not be attached.".into()),
                }
            });
        });
    }
}

/// Writes them to a folder of their own, so that each keeps its name.
fn keep(folder: &Path, number: i64, picked: &[PickedFile]) -> io::Result<Vec<SharedString>> {
    let keep = |(at, file): (usize, &PickedFile)| {
        let folder = folder.join(format!("{number}-{at}"));
        fs::create_dir_all(&folder)?;
        // Another app gave it: it is a name, and leads nowhere.
        let name = Path::new(&file.name).file_name();
        let path: PathBuf = folder.join(name.unwrap_or("file".as_ref()));
        fs::write(&path, &file.data[..])?;
        Ok(path.to_string_lossy().into_owned().into())
    };
    picked.iter().enumerate().map(keep).collect()
}
