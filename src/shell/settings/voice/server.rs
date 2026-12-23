//! A server of the user's own: where it is, which model it is asked for,
//! and its key if it wants one.

use nsh_core::prelude::*;

use super::key::{NO_KEY, field};
use super::{lined, own_engine, tell};
use crate::model::settings::Server;
use crate::model::voice::engines::{self, Keeping, Message as EngineMessage, Secret};
use crate::shell::{Here, here};
use crate::ui::{
    accent_button, button, edged, label_column_row, section_title, strip, warning_strip,
};

const WANTS: &str = "It needs an address, such as http://localhost:8080/v1, without a password in \
                     it, and the name of one model, without spaces, commas or signs such as *.";

pub(super) fn section() -> View {
    let Here { store, .. } = here();
    let server = store.select(|model| model.settings.voice.server.clone());
    let begins = |read: fn(&Server) -> &SharedString| {
        let server = server.get_untracked();
        signal(
            server
                .as_ref()
                .map(read)
                .cloned()
                .unwrap_or_default()
                .to_string(),
        )
    };
    let address = begins(|of| &of.address);
    let model = begins(|of| &of.model);
    let key = signal(String::new());
    let wrong = signal(None::<&'static str>);
    let busy = store.select(|model| model.voice.engines.keeping.is_some());
    let save = move || {
        // What was given before is not done yet.
        if busy.get_untracked() {
            return;
        }
        let at = engines::address(&address.get_untracked());
        let name = engines::model_name(&model.get_untracked());
        let (Some(at), Some(name)) = (at, name) else {
            wrong.set(Some(WANTS));
            return;
        };
        let typed = key.get_untracked();
        let given = Secret::new(&typed);
        if given.is_none() && !typed.trim().is_empty() {
            wrong.set(Some(NO_KEY));
            return;
        }
        wrong.set(None);
        key.set(String::new());
        let given = EngineMessage::ServerGiven {
            address: at,
            model: name,
            key: given,
        };
        tell(store, given);
    };
    let remove = move || {
        if busy.get_untracked() {
            return;
        }
        for field in [address, model, key] {
            field.set(String::new());
        }
        wrong.set(None);
        tell(store, EngineMessage::ServerRemoved);
    };
    let refused = store.select(|model| match &model.voice.engines.refused {
        Some((Keeping::Server(_) | Keeping::Former(_), why)) => Some(why.clone()),
        _ => None,
    });
    view()
        .w_full()
        .child(section_title("A server of your own"))
        .child(lined(strip(
            "Any that takes speech the way OpenAI does, such as LocalAI, Speaches or Groq. What \
             you say is sent there.",
        )))
        // Over the fields: under them it would be out of sight at the page's end.
        .child(dynamic(move || {
            let why = wrong
                .get()
                .map(SharedString::from)
                .or_else(|| refused.get());
            why.map(|why| lined(warning_strip(why)).into_element())
        }))
        .child(own_engine())
        .child(label_column_row("Address").child(field(
            "Address",
            "http://localhost:8080/v1",
            address,
            false,
            save,
        )))
        .child(label_column_row("Model").child(field("Model", "whisper-1", model, false, save)))
        .child(dynamic(move || {
            let server = server.get();
            let there = server.is_some();
            let placeholder = match server {
                Some(server) if server.keyed => "OMP has one. Type another to replace it",
                _ => "Only if it wants one",
            };
            untracked(|| {
                label_column_row("API key")
                    .child(field("Server key", placeholder, key, true, save))
                    .children(there.then(|| edged(button("Remove", remove))))
                    .child(edged(accent_button("Use this server", save)))
                    .into_element()
            })
        }))
}
