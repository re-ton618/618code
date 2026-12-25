//! The + cell of a tab group, and its menu of what to open there.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::parts::{BAR_ICON_SIZE, STRIP_HEIGHT};
use super::{Here, here};
use crate::model::Message;
use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::threads::Message as ThreadMessage;
use crate::model::windows::Message as WindowMessage;
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{Icon, Tone, bar_menu, chrome_glyph, menu_divider, menu_row, menu_title};

/// The most recent threads the menu offers.
const MOST_RECENT: usize = 6;

/// The + cell, square with its own right edge, and its menu hanging from
/// it: a thread with each profile, the recent threads that are not open
/// here, and the other tabs. They open in the group `beside` is in, leaving
/// the group or the window they were open in; with no group yet, in the
/// first.
pub(super) fn add_tab_menu(beside: Option<Kind>) -> impl IntoElement {
    let here = here();
    bar_menu(
        chrome_glyph(Icon::Add, BAR_ICON_SIZE, "Open tab", Tone::Quiet)
            .w(px(STRIP_HEIGHT + CHROME_BORDER_WIDTH))
            .h(px(STRIP_HEIGHT))
            .border_r_1()
            .border_color(move || theme().border),
    )
    // Made as it opens, of what there is then.
    .child(dynamic(move || untracked(|| rows(here, beside))))
}

fn rows(here: Here, beside: Option<Kind>) -> Vec<AnyElement> {
    let Here { store, window } = here;
    let open = move |kind| {
        here.dispatch(Message::Windows(WindowMessage::OpenBeside {
            window,
            kind,
            beside,
        }));
    };
    // A new thread opens in the focused group: this one, from now on.
    let begin = move |profile| {
        if let Some(beside) = beside {
            here.show(beside);
        }
        here.dispatch(Message::Threads(ThreadMessage::Started {
            window,
            profile: Some(profile),
            project: None,
        }));
    };
    let (profiles, recent) = store.peek(|model| {
        let recent: Vec<(Kind, SharedString)> = model
            .recent
            .iter()
            .map(|&thread| Kind::Thread(thread))
            .filter(|&kind| model.windows.window_of(kind) != Some(window))
            .take(MOST_RECENT)
            .map(|kind| (kind, select::tab_title(model, kind)))
            .collect();
        (select::profiles(model), recent)
    });

    let mut rows = vec![menu_title("New thread").into_element()];
    rows.extend(
        profiles
            .into_iter()
            .map(|(id, name)| menu_row(name, move || begin(id)).into_element()),
    );
    if !recent.is_empty() {
        rows.push(menu_divider().into_element());
        rows.push(menu_title("Recent").into_element());
        rows.extend(
            recent
                .into_iter()
                .map(|(kind, title)| menu_row(title, move || open(kind)).into_element()),
        );
    }
    rows.push(menu_divider().into_element());
    rows.push(menu_row("Agents", move || open(Kind::Agents)).into_element());
    rows.push(menu_row("Usage", move || open(Kind::Usage)).into_element());
    rows.push(menu_row("Settings", move || open(Kind::Settings)).into_element());
    rows.push(menu_row("Capri", move || open(Kind::Capri)).into_element());
    rows
}
