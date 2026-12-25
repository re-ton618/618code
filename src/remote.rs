//! The app on a phone, which drives the one on the user's computer. The agents,
//! the folders and all that is kept are the computer's: a phone shows how it is
//! there and tells it what the user wants, over a line that only the two can
//! read ([`link`]).
//!
//! ```text
//! computer                                                phone
//! agents ─ Model ─ model/phones, store/phones ═ link ═ store/computer, model/computer ─ Model ─ shell/phone
//! ```
//!
//! Both run the same [`Model`](crate::model::Model) under the same views. The
//! phone's is a copy, as far as it was told:
//!
//! - what there is but what was said ([`told`]) comes as documents of fields
//!   ([`docs`]), of which only those that changed go over the line;
//! - what was said in the thread that is open comes entry by entry
//!   ([`wire::Said`]): the last of it first, and since then what is new. What takes
//!   much room and is folded away at first is left out, and asked for as the user
//!   unfolds it;
//! - pictures and other files are asked for one by one ([`wire::Want`]).
//!
//! What the user does on the phone changes the copy at once, so that it answers
//! to a finger, and goes to the computer as an [`wire::Act`] under a number. It
//! is told again until the computer says what came of it, and done once however
//! often it is told. From then on the copy is what the computer says.
//!
//! Drafts, what is unfolded and how far something is scrolled are each device's
//! own.

pub(crate) mod docs;
pub(crate) mod link;
pub(crate) mod pairing;
pub(crate) mod told;
pub(crate) mod wire;

/// Which of the two this app is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Side {
    Computer,
    Phone,
}

/// Has the app be a phone's on a computer too, to try it there: with a data
/// folder of its own, beside the one it is paired with.
const PHONE: &str = "CODE618_PHONE";

/// Where the files that phones send go, in the computer's data folder.
pub(crate) const FROM_PHONES: &str = "from-phones";

impl Side {
    pub(crate) fn of_this_app() -> Self {
        let phone = cfg!(target_os = "android") || std::env::var_os(PHONE).is_some();
        if phone { Self::Phone } else { Self::Computer }
    }
}
