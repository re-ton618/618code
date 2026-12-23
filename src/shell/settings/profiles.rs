//! Profiles: of each, its name, the agent that runs it, whose models, which
//! of them, how long it thinks and what it may do. They are this run's.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::agent::{Effort, Permission, Provider};
use crate::model::settings::{Agent, Message as SettingsMessage, Profile, ProfileId};
use crate::model::{Message, select};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{
    cells, choice, chrome_text_button, label_column_row, section_title, selection, strip,
};

/// The longest a profile's name gets.
const NAME_LENGTH: u32 = 24;
/// As the cell beside other profiles' titles, which takes its place.
const DEFAULT_TEXT_SIZE: f32 = 12.0;

pub(super) fn page() -> View {
    let profiles = here().store.peek(select::profiles);
    view()
        .w_full()
        .child(
            strip("New threads start with these settings. Threads you already have keep theirs.")
                .border_b_1()
                .border_color(move || theme().border),
        )
        .children(profiles.into_iter().map(|(id, _)| profile(id)))
}

fn profile(id: ProfileId) -> View {
    let Here { store, .. } = here();
    let profile = store.select(move |model| model.settings.profile(id).cloned());
    let is = move |read: &dyn Fn(&Profile) -> bool| {
        profile.with(|profile| profile.as_ref().is_some_and(read))
    };
    // The profile, changed by `change`.
    let set = move |change: &dyn Fn(&mut Profile)| {
        if let Some(mut profile) = profile.get_untracked() {
            change(&mut profile);
            store.dispatch(Message::Settings(SettingsMessage::ProfileChanged(profile)));
        }
    };
    let name = computed(move || {
        profile.with(|profile| {
            let name = profile.as_ref().map(|profile| profile.name.clone());
            name.unwrap_or_default()
        })
    });
    let default = store.select(move |model| model.settings.default_profile == id);

    // What there is to choose from is the agent's, and the provider's.
    let providers = computed(move || {
        profile.with(|profile| profile.as_ref().map(|profile| profile.agent.providers))
    });
    let models = computed(move || {
        profile.with(|profile| profile.as_ref().map(|profile| profile.models.clone()))
    });
    let agent = move |agent: Agent| {
        choice(
            agent.name,
            move || is(&|profile| profile.agent == agent),
            move || set(&|profile| profile.run_by(agent)),
        )
    };
    let provider = move |of: Provider| {
        choice(
            of.label(),
            move || is(&|profile| profile.provider == of),
            move || set(&|profile| profile.runs(of)),
        )
    };
    let model = move |name: SharedString| {
        let of = stored(name.clone());
        choice(
            name,
            move || is(&|profile| of.with(|name| profile.model == *name)),
            move || set(&|profile| profile.model = of.get()),
        )
    };

    // At the end of the title: the profile new threads begin with.
    let begins = move || {
        when(default, || {
            view()
                .h_full()
                .justify_center()
                .px(px(super::CATEGORY_PADDING))
                .child(
                    text("Default")
                        .text_size(px(DEFAULT_TEXT_SIZE))
                        .text_color(move || theme().primary),
                )
        })
        .otherwise(move || {
            chrome_text_button("Make default", move || {
                store.dispatch(Message::Settings(SettingsMessage::DefaultProfileChosen(id)));
            })
            .border_l_1()
            .border_color(move || theme().border)
        })
    };

    view()
        .w_full()
        .child(dynamic(move || {
            let name = name.get();
            untracked(|| section_title(name).child(begins()))
        }))
        .child(
            label_column_row("Name").child(name_field(name.get_untracked(), move |name| {
                set(&|profile| profile.name = name.clone());
            })),
        )
        .child(label_column_row("Agent").children(Agent::ALL.map(agent)))
        .child(label_column_row("Provider").child(dynamic(move || {
            let providers = providers.get().unwrap_or_default();
            untracked(|| cells(providers.iter().copied().map(provider)))
        })))
        .child(label_column_row("Model").child(dynamic(move || {
            let models = models.get().unwrap_or_default();
            untracked(|| cells(models.into_iter().map(model)))
        })))
        .child(label_column_row("Effort").children(Effort::ALL.map(|of| {
            choice(
                of.label(),
                move || is(&|profile| profile.effort == of),
                move || set(&|profile| profile.effort = of),
            )
        })))
        .child(
            label_column_row("Permission").children(Permission::ALL.map(|of| {
                choice(
                    of.label(),
                    move || is(&|profile| profile.permission == of),
                    move || set(&|profile| profile.permission = of),
                )
            })),
        )
}

/// The field of a profile's name, which `rename` is told as it is typed. A
/// profile without one could not be picked: it keeps the last it had, which
/// shows again as the field is left.
fn name_field(name: SharedString, rename: impl Fn(SharedString) + 'static) -> View {
    let typed = signal(name.to_string());
    let kept = stored(name);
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
                .label("Profile name")
                .value(typed)
                .max_length(NAME_LENGTH)
                .select_text_on_focus(true)
                .on_change(move |text: &str| {
                    typed.set(text.to_owned());
                    let name = text.trim();
                    if !name.is_empty() {
                        let name = SharedString::from(name.to_owned());
                        kept.replace(name.clone());
                        rename(name);
                    }
                })
                .on_blur(move || typed.set(kept.get().to_string()))
                .placeholder("Name")
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().card))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        )
}
