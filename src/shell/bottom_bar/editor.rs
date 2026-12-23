//! Opens the folder the current thread works in in the user's editor, with
//! the menu beside it that opens it in another, which is the one in use from
//! then on. An editor that did not start leaves the cell in the color of
//! what failed, and its tooltip says why.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::editors::{self, Message as EditorMessage};
use crate::model::{Message, ThreadId, select};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE, MORE_ICON_SIZE, MORE_WIDTH};
use crate::shell::{Here, here};
use crate::store::Store;
use crate::theme as tokens;
use crate::ui::{Icon, Tone, bar_menu, chrome_button, chrome_glyph, hint, menu_choice, menu_title};

/// Both cells, their right edges included.
pub(super) const WIDTH: f32 = BAR_CELL_WIDTH + MORE_WIDTH;

pub(super) fn editor(current: Memo<Option<ThreadId>>) -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let failed = store.select(|model| model.editors.failed.clone());
    let says = store.select(
        |model| match (&model.editors.failed, editors::in_use(model)) {
            (Some(why), _) => why.clone(),
            (None, Some(editor)) => format!("Open the folder \u{b7} {}", editor.name).into(),
            (None, None) => SharedString::default(),
        },
    );
    let open = chrome_button(
        Icon::Code,
        BAR_ICON_SIZE,
        "Open in editor",
        Tone::Quiet,
        move || open_folder(store, current),
    )
    .w(px(BAR_CELL_WIDTH))
    .border_r_1()
    .border_color(border)
    .style_when(
        move || failed.with(Option::is_some),
        |s| s.bg(tokens::failed_tint),
    )
    .tooltip(hint(move || says.get()));
    let more = chrome_glyph(
        Icon::ChevronDown,
        MORE_ICON_SIZE,
        "Open in another editor",
        Tone::Quiet,
    )
    .w(px(MORE_WIDTH))
    .border_r_1()
    .border_color(border);
    view()
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .child(open)
        .child(bar_menu(more).child(dynamic(move || untracked(|| rows(store, current)))))
}

fn open_folder(store: Store, current: Memo<Option<ThreadId>>) {
    let folder = store.peek(|model| select::folder(model, current.get_untracked()?));
    if let Some(folder) = folder {
        store.dispatch(Message::Editors(EditorMessage::Open(folder)));
    }
}

/// The editors there are as the menu opens, the one in use chosen.
fn rows(store: Store, current: Memo<Option<ThreadId>>) -> Vec<AnyElement> {
    let (found, used) = store.peek(|model| {
        let used = editors::in_use(model).map(|editor| editor.slug);
        (model.editors.found.clone(), used)
    });
    let mut rows = vec![menu_title("Open in").into_element()];
    rows.extend(found.into_iter().map(|editor| {
        menu_choice(editor.name, Some(editor.slug) == used, move || {
            store.dispatch(Message::Editors(EditorMessage::Chosen(editor.slug)));
            open_folder(store, current);
        })
        .into_element()
    }));
    rows
}
