//! The key of a provider. It is typed unseen, goes to OMP and is forgotten
//! here: OMP keeps it, for its own models too.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::{lined, says, tell};
use crate::model::voice::engines::{self, Keeping, Message as EngineMessage, Secret};
use crate::shell::settings::{CELL_PADDING, TEXT_SIZE};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Typing, accent_button, button, edged, label_column_row, selection, warning_strip};

pub(super) const NO_KEY: &str =
    "This is not a key: there is a space in it. Paste only the key itself.";

/// The key of the provider OMP calls `id` and people `name`.
pub(super) fn row(id: &'static str, name: &'static str) -> View {
    let Here { store, .. } = here();
    let known = store.select(move |model| engines::has_key(model, name));
    let mine = move |keeping: &Keeping| matches!(keeping, Keeping::Provider(of) if *of == *id);
    let keeping = store.select(move |model| model.voice.engines.keeping.as_ref().is_some_and(mine));
    let refused = store.select(move |model| {
        let refused = model.voice.engines.refused.as_ref();
        let refused = refused.filter(|(keeping, _)| mine(keeping));
        refused.map(|(_, why)| why.clone())
    });
    // One that is there is typed over only when that is asked for.
    let replaces = signal(false);
    let typed = signal(String::new());
    let odd = signal(false);
    let busy = store.select(|model| model.voice.engines.keeping.is_some());
    let save = move || {
        let text = typed.get_untracked();
        // Another key may be on its way still.
        if busy.get_untracked() || text.trim().is_empty() {
            return;
        }
        let key = Secret::new(&text);
        odd.set(key.is_none());
        if let Some(key) = key {
            typed.set(String::new());
            replaces.set(false);
            tell(store, EngineMessage::KeyGiven(id.into(), key));
        }
    };
    view()
        .w_full()
        .child(dynamic(move || {
            let (known, keeping, replaces_it) = (known.get(), keeping.get(), replaces.get());
            let row = label_column_row("API key");
            untracked(|| {
                if keeping {
                    row.child(says("Giving it to OMP\u{2026}"))
                } else if known && !replaces_it {
                    row.child(says("OMP has one"))
                        .child(edged(button("Replace", move || replaces.set(true))))
                } else {
                    let row = row
                        .child(field("API key", "Paste it here", typed, true, save))
                        .child(edged(accent_button("Save", save)));
                    let back = move || {
                        typed.set(String::new());
                        replaces.set(false);
                        odd.set(false);
                    };
                    row.children(known.then(|| edged(button("Cancel", back))))
                }
            })
            .into_element()
        }))
        .child(dynamic(move || {
            let odd = odd.get().then(|| SharedString::from(NO_KEY));
            odd.or_else(|| refused.get())
                .map(|why| lined(warning_strip(why)).into_element())
        }))
}

/// A field that fills its row; what is typed in a `masked` one is not shown.
pub(in crate::shell::settings) fn field(
    label: &'static str,
    placeholder: &'static str,
    typed: Signal<String>,
    masked: bool,
    submit: impl Fn() + 'static,
) -> View {
    let reach = element_ref();
    let typing = Typing::new(reach);
    view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .px(px(CELL_PADDING))
        .border_l_1()
        .border_color(move || theme().border)
        .focus_within(|s| s.bg(move || theme().card))
        .child(
            input()
                .element_ref(&reach)
                .on_selection_change(move |to: &Selection| typing.selects(to))
                .on_focus(move || typing.begins())
                .on_blur(move || typing.ends())
                .label(label)
                .value(typed)
                .masked(masked)
                .auto_correct(false)
                .on_change(move |text: &str| typed.set(text.to_owned()))
                .on_submit(move |_: &str| submit())
                .placeholder(placeholder)
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().card))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
}
