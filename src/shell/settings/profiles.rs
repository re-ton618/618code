//! Profiles: how new threads begin. Of each its name, its agent and model,
//! how long that thinks and what it may do.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::agent::{Agent, Effort, Limits, Permission};
use crate::model::catalog::Asked;
use crate::model::settings::{Message as SettingsMessage, Profile, ProfileId};
use crate::model::{Message, catalog, select};
use crate::shell::agent_models::agent_models;
use crate::shell::limits::limits_row;
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{
    Typing, accent_button, cells, choice, chrome_text_button, edged, label_column_row,
    section_title, selection, strip, warning_strip,
};

/// The longest a profile's name gets.
const NAME_LENGTH: u32 = 24;
/// As the cell beside other profiles' titles, which takes its place.
const DEFAULT_TEXT_SIZE: f32 = 12.0;

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let profiles = store.select(|model| {
        let profiles = select::profiles(model).into_iter();
        profiles.map(|(id, _)| id).collect::<Vec<_>>()
    });
    let add = move || store.dispatch(Message::Settings(SettingsMessage::ProfileAdded));
    view()
        .w_full()
        .child(
            strip("New threads start with these settings. Threads you already have keep theirs.")
                .border_b_1()
                .border_color(move || theme().border),
        )
        .child(each(
            profiles,
            |id| *id,
            |id, _| profile(id.get_untracked()),
        ))
        .child(section_title("One more"))
        .child(label_column_row("Profile").child(edged(accent_button("Add a profile", add))))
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
    let alone = store.select(|model| model.settings.profiles.len() == 1);

    let selector = move || {
        profile.with(|profile| {
            let model = profile.as_ref().map(|profile| profile.model.clone());
            model.unwrap_or_default()
        })
    };
    let called = store.select(move |model| {
        let profile = model.settings.profile(id);
        profile.map_or_else(SharedString::default, |of| {
            let name = catalog::name(model, of.agent, &of.model);
            format!("{} \u{b7} {name}", of.agent.name()).into()
        })
    });
    // How long it can think is the model's to say.
    let efforts = store.select(move |model| {
        let profile = model.settings.profile(id);
        profile.map_or_else(Vec::new, |of| catalog::efforts(model, of.agent, &of.model))
    });
    let agent = computed(move || {
        profile.with(|profile| profile.as_ref().map_or_else(Agent::default, |of| of.agent))
    });
    let trouble = store.select(move |model| {
        let agent = agent.get();
        match &model.offers.of(agent).asked {
            Asked::Failed(why) => Some(SharedString::from(format!(
                "{}. Threads with this profile cannot run without {}.",
                why.trim_end_matches('.'),
                agent.name()
            ))),
            _ => None,
        }
    });
    let choosing = signal(false);
    // Another agent whose models are looked at.
    let other = signal(None);
    let pick = move |of: Agent, selector: SharedString| {
        choosing.set(false);
        other.set(None);
        set(&|profile| {
            profile.give_to(of);
            profile.effort = store
                .peek(|model| catalog::effort_for(model, profile.agent, &selector, profile.effort));
            profile.model = selector.clone();
        });
    };
    let effort = move |of: Effort| {
        choice(
            of.label(),
            move || is(&|profile| profile.effort == of),
            move || set(&|profile| profile.effort = of),
        )
    };
    let permission = move |of: Permission| {
        choice(
            of.label(),
            move || is(&|profile| profile.permission == of),
            move || set(&|profile| profile.permission = of),
        )
    };

    // At the end of the title: the profile new threads begin with, and the
    // way to be rid of one.
    let border = move || theme().border;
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
            .border_color(border)
        })
    };
    let removes = move || {
        when(
            move || !alone.get(),
            move || {
                chrome_text_button("Remove", move || {
                    store.dispatch(Message::Settings(SettingsMessage::ProfileRemoved(id)));
                })
                .border_l_1()
                .border_color(border)
            },
        )
    };

    view()
        .w_full()
        .child(dynamic(move || {
            let name = name.get();
            untracked(|| section_title(name).child(begins()).child(removes()))
        }))
        .child(
            // Another agent may bring another name.
            label_column_row("Name").child(dynamic(move || {
                agent.get();
                untracked(|| {
                    name_field(name.get_untracked(), move |name| {
                        set(&|profile| profile.name = name.clone());
                    })
                    .into_element()
                })
            })),
        )
        .child(dynamic(move || {
            trouble.get().map(|why| {
                warning_strip(why)
                    .border_b_1()
                    .border_color(border)
                    .into_element()
            })
        }))
        .child(label_column_row("Model").child(dynamic(move || {
            let called = called.get();
            untracked(|| {
                choice(
                    called,
                    move || choosing.get(),
                    move || {
                        choosing.update(|choosing| *choosing = !*choosing);
                        other.set(None);
                    },
                )
            })
        })))
        .child(when(
            move || choosing.get(),
            move || agent_models(agent, other, selector, |_| None, pick),
        ))
        .child(label_column_row("Effort").child(dynamic(move || {
            let efforts = efforts.get();
            untracked(|| cells(efforts.into_iter().map(effort)))
        })))
        .child(dynamic(move || {
            let agent = agent.get();
            untracked(|| {
                let limits = profile.with(|of| of.as_ref().map(|of| of.limits));
                let change = move |change: &dyn Fn(&mut Limits)| {
                    set(&|profile| change(&mut profile.limits));
                };
                limits_row(agent, limits.unwrap_or_default(), change).into_element()
            })
        }))
        .child(dynamic(move || {
            let agent = agent.get();
            untracked(|| {
                let choices = agent.permissions().iter().copied().map(permission);
                let why = agent.why_no_others();
                view()
                    .w_full()
                    .child(label_column_row("Permission").children(choices))
                    .children(why.map(|why| strip(why).border_b_1().border_color(border)))
                    .into_element()
            })
        }))
}

/// The field of a profile's name, which `rename` is told as it is typed. A
/// profile without one could not be picked: it keeps the last it had, which
/// shows again as the field is left.
fn name_field(name: SharedString, rename: impl Fn(SharedString) + 'static) -> View {
    let typed = signal(name.to_string());
    let kept = stored(name);
    let reach = element_ref();
    let typing = Typing::of(reach, typed);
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
                .on_blur(move || {
                    typing.ends();
                    typed.set(kept.get().to_string());
                })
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
