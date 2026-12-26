//! The models by the agent that runs them: a rail with the logo of each agent
//! that is there, and beside it the models of the one that is looked at
//! ([`model_list`]). Taking a model takes its agent with it.

use nsh_base::{button, theme};
use nsh_core::prelude::*;

use super::model_list::{HEIGHT, model_list};
use super::{Here, here};
use crate::agent::Agent;
use crate::model::catalog;
use crate::theme as tokens;
use crate::ui::{Icon, Tone, glyph, hint, pressable};

/// A cell of the rail, its line included; and the rail with its own.
const CELL: f32 = 40.0;
const LOGO_SIZE: f32 = 18.0;

pub(super) const fn logo(agent: Agent) -> Icon {
    match agent {
        Agent::Omp => Icon::Omp,
        Agent::Pi => Icon::Pi,
    }
}

/// The rail and the models, with the line under them, for what `own` runs with
/// the model `chosen`. Another agent is only looked at, in `other`, until
/// `pick` is given a model of its. What `instead` has for it takes the place
/// of its models. It keeps its height whatever it shows, so that the rail
/// stays under the pointer.
pub(super) fn agent_models(
    own: Memo<Agent>,
    other: Signal<Option<Agent>>,
    chosen: impl Fn() -> SharedString + Copy + 'static,
    instead: impl Fn(Agent) -> Option<View> + Copy + 'static,
    pick: impl Fn(Agent, SharedString) + Copy + 'static,
) -> View {
    let Here { store, .. } = here();
    let agents = store.select(move |model| catalog::agents(model, own.get()));
    let shown = computed(move || other.get().unwrap_or_else(|| own.get()));
    let border = move || theme().border;
    let cell = move |of: Agent| {
        let is = move || shown.get() == of;
        let cell = button()
            .group()
            .w_full()
            .h(px(CELL))
            .flex_shrink_0()
            .items_center()
            .justify_center()
            .border_b_1()
            .border_color(border);
        pressable!(cell, card)
            .accessibility_label(of.name())
            .on_press(move || other.set(Some(of)))
            .style_when(is, |s| s.bg(tokens::chosen_tint))
            .selected(is)
            .tooltip(hint(of.name()))
            .child(dynamic(move || {
                let tone = if is() { Tone::Accent } else { Tone::Quiet };
                glyph(logo(of), LOGO_SIZE, tone)
            }))
    };
    let models = move || {
        let of = shown.get();
        let instead = instead(of);
        untracked(|| {
            instead.unwrap_or_else(|| {
                // A selector of another agent's means nothing to this one.
                let chosen = move || {
                    if own.get() == of {
                        chosen()
                    } else {
                        SharedString::default()
                    }
                };
                model_list(move || of, chosen, move |selector| pick(of, selector)).border_b(px(0.0))
            })
        })
    };
    view()
        .w_full()
        .h(px(HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .border_b_1()
        .border_color(border)
        .child(
            view()
                .w(px(CELL))
                .h_full()
                .flex_shrink_0()
                .border_r_1()
                .border_color(border)
                .child(dynamic(move || {
                    let agents = agents.get().into_iter();
                    untracked(|| agents.map(cell).collect::<Vec<_>>())
                })),
        )
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .child(dynamic(models)),
        )
}
