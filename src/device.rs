//! What the phone's app asks of the phone it runs on: its name, its camera, to be
//! left awake in the background, and to tell the user of a thread while they
//! look at something else. The same on a computer that tries that app
//! ([`crate::remote::Side`]), as far as one has it, so that nothing else has to
//! ask where it runs. How Android does it is in [`crate::android`].

#[cfg(not(target_os = "android"))]
mod computer;

use std::path::PathBuf;

use crate::agent::ThreadId;
use crate::remote::wire::Notice;

#[cfg(target_os = "android")]
use crate::android as here;
#[cfg(not(target_os = "android"))]
use computer as here;

/// What the user reads while the app stays in touch in the background.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stays {
    /// The first line, as short as "2 working".
    pub(crate) title: String,
    pub(crate) text: String,
}

/// What the device is called: the name its user gave it, else its model.
pub(crate) fn name() -> String {
    here::name()
}

/// Whether [`scan`] has a camera to look for.
pub(crate) fn can_scan() -> bool {
    here::can_scan()
}

/// Has the user hold the camera at a QR code, over all of the screen, and gives
/// what the code says: none if they went back. The camera is asked for there. An
/// error is why it cannot be used, for the user to read.
pub(crate) async fn scan() -> Result<Option<String>, String> {
    here::scan().await
}

/// Has the app go on in the background, with the screen off too, for as long as
/// it is told what to say of that; none lets go. It costs battery all the while.
/// The system begins it only while the app is on the screen, so it is to be told
/// before that is left; what is refused is tried again as the user comes back.
/// It may be told as often as it changes.
pub(crate) fn stay(stays: Option<&Stays>) {
    here::stay(stays);
}

/// Tells the user of a thread in a notification, in place of the last one of that
/// thread. Nothing shows until the user allowed it
/// ([`request_notification_permission`]). A press on it opens the app and comes
/// out of [`next_notification_press`] as any does, with the thread's
/// [`name`](crate::store::news::name).
///
/// [`request_notification_permission`]: nsh_core::prelude::request_notification_permission
/// [`next_notification_press`]: nsh_core::prelude::next_notification_press
pub(crate) fn notify(thread: ThreadId, notice: &Notice) {
    here::notify(&crate::store::news::name(thread), notice);
}

/// Has the notification of this thread go, where there is one.
pub(crate) fn take_back(thread: ThreadId) {
    here::take_back(&crate::store::news::name(thread));
}

/// Leaves the screen to what was there before the app, as Home does: going back
/// from the first page would end the app, and its line to the computer with it.
/// Does nothing on a computer.
pub(crate) fn leave_screen() {
    here::leave_screen();
}

/// The next link of the app's own (`code618:`) that the user follows, the one
/// that started the app first. To await in a loop.
pub(crate) async fn next_link() -> String {
    loop {
        let link = nsh_core::prelude::next_url_scheme_open().await;
        if !here::is_replayed(&link).await {
            return link;
        }
    }
}

/// Where the app keeps what it can make again, which the system may empty. Asked
/// on the engine's thread; it is made by who writes there first.
pub(crate) fn cache_dir() -> Option<PathBuf> {
    nsh_core::cache_dir()
}
