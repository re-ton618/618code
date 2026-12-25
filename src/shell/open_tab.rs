//! The list of tabs a key opens over the window, as a tiling window
//! manager's launcher: typing narrows it, the arrows go through it and
//! Enter opens the tab, in the focused pane or in a pane of its own beside
//! it. Escape and a press outside it close it.

use nsh_base::{CommandEntry, CommandItem, command, theme};
use nsh_core::element::Placement;
use nsh_core::prelude::*;

use super::{Here, here};
use crate::model::input::{Pick, Spot};
use crate::model::select;
use crate::model::settings::ProfileId;
use crate::model::tabs::Kind;
use crate::theme as tokens;
use crate::ui::{caption, selection, strip, window_panel};

const MAX_WIDTH: f32 = 420.0;
const MAX_HEIGHT: f32 = 480.0;
const SEARCH_HEIGHT: f32 = 40.0;
const ROW_HEIGHT: f32 = 32.0;
const PADDING: f32 = 12.0;
const TEXT_SIZE: f32 = 12.0;
const TAG_TEXT_SIZE: f32 = 9.0;
/// What the key of a new thread's row begins with, before the number of its
/// profile. The other rows' are the slugs of their tabs.
const NEW_THREAD: &str = "new-";

/// The list, while the model has it open over this window.
pub(super) fn open_tab() -> impl IntoElement {
    let here = here();
    let spot = here.store.select(move |model| {
        model
            .opening
            .filter(|opening| opening.window == here.window)
            .map(|opening| opening.spot)
    });
    dynamic(move || spot.get().map(|spot| list(here, spot).into_element()))
}

fn list(Here { store, window }: Here, spot: Spot) -> impl IntoElement {
    let close = move || store.pick(window, None);
    let title = match spot {
        Spot::Tab => "Open a tab",
        Spot::Aside(Placement::Right) => "Open a tab to the right",
        Spot::Aside(_) => "Open a tab below",
    };
    // The threads by when they were used, then the other tabs, then new
    // threads. One that is open somewhere moves from there, and is marked.
    let items: Vec<CommandItem> = store.peek(|model| {
        model
            .recent
            .iter()
            .map(|&thread| Kind::Thread(thread))
            .chain([Kind::Agents, Kind::Usage, Kind::Settings, Kind::Capri])
            .map(|kind| {
                CommandItem::new(kind.slug(), select::tab_title(model, kind))
                    .checked(model.windows.window_of(kind).is_some())
            })
            .chain(model.settings.profiles.iter().map(|profile| {
                CommandItem::new(
                    format!("{NEW_THREAD}{}", profile.id.0),
                    format!("New thread with {}", profile.name),
                )
            }))
            .collect()
    });

    let panel = move |width: Memo<f32>, height: Memo<f32>| {
        let tabs = command()
            .items(items)
            .auto_focus(true)
            .placeholder(title)
            .accessibility_label(title)
            .search_bar_style(|s| {
                s.h(px(SEARCH_HEIGHT))
                    .flex_shrink_0()
                    .flex_row()
                    .items_center()
                    .px(px(PADDING))
                    .bg(move || theme().card)
                    .border_b_1()
                    .border_color(move || theme().border)
            })
            .search_style(|s| {
                s.flex_1()
                    .text_size(px(TEXT_SIZE))
                    .text_color(move || theme().foreground)
                    .placeholder_color(|| color(tokens::text_faint()))
                    .caret_color(|| color(theme().primary))
                    .selection_color(|| selection(theme().card))
            })
            .list_style(|s| s.flex_shrink(1.0).min_h(px(0.0)))
            .item_class("focus:bg-card active:bg-border")
            .render_item(|entry: &CommandEntry| row(entry))
            .empty(strip("No tabs found."))
            .on_select(move |key: &SharedString| {
                if let Some(pick) = picked(key) {
                    store.pick(window, Some(pick));
                }
            })
            .on_cancel(close)
            .w_full()
            .flex_shrink(1.0)
            .min_h(px(0.0));
        view()
            .w(move || px(width.get()))
            .max_h(move || px(height.get()))
            .bg(move || theme().background)
            .border_1()
            .border_color(move || theme().border)
            .child(tabs)
    };
    window_panel(title, close, (MAX_WIDTH, MAX_HEIGHT), panel)
}

/// What the row of this key opens.
fn picked(key: &str) -> Option<Pick> {
    match key.strip_prefix(NEW_THREAD) {
        Some(number) => Some(Pick::NewThread(ProfileId(number.parse().ok()?))),
        None => Kind::from_slug(key).map(Pick::Tab),
    }
}

/// A tab: its name, and at the row's end whether it is open already.
fn row(entry: &CommandEntry) -> View {
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .child(
            text(entry.label.clone())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || theme().foreground),
        )
        .when(entry.checked, |row| {
            row.child(caption("OPEN", TAG_TEXT_SIZE).text_color(move || theme().muted_foreground))
        })
}
