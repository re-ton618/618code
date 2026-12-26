//! About: what this is, what it runs, and whether there is a newer one.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::agent::Agent;
use crate::model::Message;
use crate::model::catalog::{Asked, Offers};
use crate::model::settings::{Message as SettingsMessage, Updating};
use crate::model::updates::{self, Message as UpdateMessage};
use crate::shell::{Here, here, release};
use crate::ui::{
    button, choice, edged, hint, label_column_row, section_title, strip, warning_strip,
};
use crate::{TITLE, format};

pub(super) fn page() -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let row = move |name, says: AnyReactive| {
        label_column_row(name).child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .px(px(CELL_PADDING))
                .justify_center()
                .border_l_1()
                .border_color(border)
                .child(
                    text(says)
                        .text_size(px(TEXT_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().foreground),
                ),
        )
    };
    let agent = move |of: Agent| {
        let says = store.select(move |model| {
            let Offers { catalog, asked } = model.offers.of(of);
            match asked {
                Asked::Waiting => "Asking\u{2026}".into(),
                Asked::Told => {
                    let program = format::path(&catalog.program);
                    format!("{} \u{b7} {program}", catalog.version).into()
                }
                Asked::Failed(_) => SharedString::from("Not available"),
            }
        });
        row(of.name(), Box::new(move || says.get()))
    };
    // Only of those that some profile wants.
    let trouble = store.select(|model| {
        let mut wanted = Agent::ALL.into_iter().filter(|agent| {
            let mut profiles = model.settings.profiles.iter();
            profiles.any(|profile| profile.agent == *agent)
        });
        wanted.find_map(|agent| match &model.offers.of(agent).asked {
            Asked::Failed(why) => Some(why.clone()),
            _ => None,
        })
    });
    view()
        .w_full()
        .child(section_title("Version"))
        .child(row(
            "Version",
            Box::new(|| format!("{TITLE} {}", env!("CARGO_PKG_VERSION")).into()),
        ))
        .children(Agent::ALL.map(agent))
        .child(row("License", Box::new(|| "GPL-3.0".into())))
        .child(section_title("Updates"))
        .child(newer())
        .child(updating())
        .child(dynamic(move || {
            trouble.get().map(|why| {
                warning_strip(why)
                    .border_b_1()
                    .border_color(border)
                    .into_element()
            })
        }))
        .child(
            strip(
                "Each thread runs as the agent of its profile, on this computer, with the accounts \
                 and settings you gave that agent. Agents can read and change the folders you add, \
                 as each thread's permission allows, and keep the conversations.",
            )
            .border_b_1()
            .border_color(border),
        )
}

/// Whether there is a newer version, and what the user can say to it. While
/// there is none it can be looked for.
fn newer() -> View {
    let Here { store, .. } = here();
    let says = store.select(release::says);
    let can_look = store.select(updates::can_look);
    let row = label_column_row("Status")
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .px(px(CELL_PADDING))
                .justify_center()
                .border_l_1()
                .border_color(move || theme().border)
                .tooltip(dynamic(move || {
                    let says = says.get();
                    (!says.is_empty()).then(|| hint(says))
                }))
                .child(
                    text(move || says.get())
                        .text_size(px(TEXT_SIZE))
                        .number_of_lines(1)
                        .text_color(move || theme().foreground),
                ),
        )
        .child(release::cells())
        .child(when(can_look, move || {
            edged(button("Look now", move || {
                store.dispatch(Message::Updates(UpdateMessage::Asked));
            }))
        }));
    let cuts_short = store.select(release::cuts_short);
    view().w_full().child(row).child(dynamic(move || {
        cuts_short.get().map(|says| {
            warning_strip(says)
                .border_b_1()
                .border_color(move || theme().border)
                .into_element()
        })
    }))
}

/// What becomes of one.
fn updating() -> View {
    let Here { store, .. } = here();
    let chosen = store.select(|model| model.settings.updates.how);
    view()
        .w_full()
        .child(
            label_column_row("Install").children(Updating::ALL.map(|how| {
                choice(
                    how.label(),
                    move || chosen.get() == how,
                    move || {
                        let chosen = SettingsMessage::UpdatingChosen(how);
                        store.dispatch(Message::Settings(chosen));
                    },
                )
            })),
        )
        .child(
            strip(
                "The app looks for a newer version on its page on GitHub every hour. One that \
                 installs by itself is there the next time the app starts.",
            )
            .border_b_1()
            .border_color(move || theme().border),
        )
}

type AnyReactive = Box<dyn Fn() -> SharedString>;
