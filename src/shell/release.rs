//! A newer release of the app as all that show it tell of it: the top bar's cell
//! ([`super::top_bar`]), the About page and a phone's pages.

use nsh_base::ButtonElement;
use nsh_core::prelude::*;

use super::leaving::not_done;
use super::{Here, here};
use crate::model::updates::{self, Answer, Message as UpdateMessage, Step};
use crate::model::{Message, Model, background};
use crate::ui::{accent_button, button, edged};

/// How far it is; empty as long as it was not looked for.
pub(super) fn says(model: &Model) -> SharedString {
    let state = &model.updates;
    let version = state.release.as_ref().map(|of| of.version.as_str());
    let version = version.unwrap_or_default();
    match &state.step {
        Step::None => SharedString::default(),
        Step::Looking => "Looking\u{2026}".into(),
        Step::Newest => "This is the newest version".into(),
        Step::OfNoRelease => "Built from source, not from a release".into(),
        Step::NotLooked(why) => format!("Not found out: {why}").into(),
        Step::There => format!("Version {version} is available").into(),
        // How much a phone's system has of it, it does not say.
        Step::Starting if model.computer.is_some() => {
            format!("Getting version {version}\u{2026}").into()
        }
        Step::Coming { .. } => {
            let percent = (updates::share(model) * 100.0) as u32;
            format!("Downloading version {version}, {percent}%").into()
        }
        Step::Ready => format!("Version {version} installs when you quit").into(),
        Step::Starting => format!("Installing version {version}\u{2026}").into(),
        Step::Failed(why) => format!("Version {version} was not installed: {why}").into(),
    }
}

/// That it cuts agents short to start again in it now, where it does.
pub(super) fn cuts_short(model: &Model) -> Option<SharedString> {
    let ready = model.updates.step == Step::Ready;
    let agents = not_done(background::at_work(model)).filter(|_| ready)?;
    Some(format!("{agents} Restarting now cuts the work short.").into())
}

/// The user says this to it.
pub(super) fn answer(here: Here, answer: Answer) {
    here.dispatch(Message::Updates(UpdateMessage::Answered(answer)));
}

/// The cells for what the user can say to it now, each with its left edge.
pub(super) fn cells() -> impl IntoElement {
    let here = here();
    let cells = here.store.select(updates::answers);
    each(
        move || cells.get().to_vec(),
        |answer| *answer,
        move |of, _| cell(here, of.get_untracked()),
    )
}

fn cell(here: Here, of: Answer) -> ButtonElement {
    let on_press = move || answer(here, of);
    edged(match of {
        Answer::Ignore => button("Ignore", on_press),
        Answer::Get => accent_button("Install", on_press),
        Answer::Open => accent_button("Open its page", on_press),
        Answer::Restart => accent_button("Restart now", on_press),
    })
}
