//! The models that can be chosen, in a list that typing narrows: the
//! arrows go through it and Enter takes one. It is part of what it is in,
//! a popup or a page.

use nsh_base::{CommandEntry, CommandItem, command, theme};
use nsh_core::prelude::*;

use super::{Here, here};
use crate::agent::{Agent, Offered};
use crate::model::catalog::Asked;
use crate::theme as tokens;
use crate::ui::{accent_button, caption, edged, label_column_row, selection, strip};

pub(super) const HEIGHT: f32 = 248.0;
const SEARCH_HEIGHT: f32 = 36.0;
const ROW_HEIGHT: f32 = 28.0;
const PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;
const PROVIDER_SIZE: f32 = 10.0;

/// The list of the agent's, with its line under it. The one with the selector
/// `chosen` is marked, and `pick` is given the selector of the one taken.
pub(super) fn model_list(
    agent: impl Fn() -> Agent + 'static,
    chosen: impl Fn() -> SharedString + 'static,
    pick: impl Fn(SharedString) + Copy + 'static,
) -> View {
    let Here { store, .. } = here();
    let agent = computed(agent);
    let asked = store.select(move |model| model.offers.of(agent.get()).asked.clone());
    let chosen = computed(chosen);
    view()
        .w_full()
        .border_b_1()
        .border_color(move || theme().border)
        .child(dynamic(move || {
            let (agent, asked, chosen) = (agent.get(), asked.get(), chosen.get());
            untracked(|| match asked {
                Asked::Waiting => {
                    strip(format!("Asking {} for its models\u{2026}", agent.name())).into_element()
                }
                Asked::Failed(why) => failed(agent, &why).into_element(),
                Asked::Told => list(agent, &chosen, pick).into_element(),
            })
        }))
}

fn failed(agent: Agent, why: &str) -> View {
    let Here { store, .. } = here();
    view()
        .w_full()
        .child(strip(format!("There are no models to choose from. {why}")))
        .child(
            label_column_row("Models")
                .border_b(px(0.0))
                .child(edged(accent_button("Ask again", move || {
                    store.ask_offers(agent)
                }))),
        )
}

fn list(agent: Agent, chosen: &str, pick: impl Fn(SharedString) + Copy + 'static) -> View {
    let Here { store, .. } = here();
    let items: Vec<CommandItem> = store.peek(|model| {
        let models = &model.offers.of(agent).catalog.models;
        let is_chosen = |of: &&Offered| of.selector == *chosen;
        // The one there is comes first.
        let first = models.iter().filter(is_chosen);
        let rest = models.iter().filter(|of| !is_chosen(of));
        first
            .chain(rest)
            .map(|of| {
                CommandItem::new(of.selector.clone(), of.name.clone())
                    .keywords([of.provider.clone(), of.selector.clone()])
                    .checked(of.selector == *chosen)
            })
            .collect()
    });
    let list = command()
        .items(items)
        .auto_focus(true)
        .placeholder("Search models")
        .accessibility_label("Models")
        .search_bar_style(|s| {
            s.h(px(SEARCH_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .items_center()
                .px(px(PADDING))
                .border_b_1()
                .border_color(move || theme().border)
        })
        .search_style(|s| {
            s.flex_1()
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground)
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().popover))
        })
        .list_style(|s| s.flex_1().min_h(px(0.0)))
        .item_class("focus:bg-card active:bg-border")
        .render_item(|entry: &CommandEntry| row(entry))
        .empty(strip("No models found."))
        .on_select(move |selector: &SharedString| pick(selector.clone()))
        .w_full()
        .flex_1()
        .min_h(px(0.0));
    view().w_full().h(px(HEIGHT)).child(list)
}

/// A model, and at the row's end whose it is.
fn row(entry: &CommandEntry) -> View {
    let checked = entry.checked;
    let provider = entry.keywords.first().cloned().unwrap_or_default();
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(PADDING))
        .px(px(PADDING))
        .when(checked, |row| row.bg(tokens::chosen_tint))
        .child(
            text(entry.label.clone())
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if checked {
                        theme().primary
                    } else {
                        theme().foreground
                    }
                }),
        )
        .child(
            caption(provider, PROVIDER_SIZE)
                .flex_shrink_0()
                .text_color(move || theme().muted_foreground),
        )
}
