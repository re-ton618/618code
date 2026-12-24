//! About: what this is, and what it runs.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::agent::Agent;
use crate::model::catalog::{Asked, Offers};
use crate::shell::{Here, here};
use crate::ui::{label_column_row, section_title, strip, warning_strip};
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

type AnyReactive = Box<dyn Fn() -> SharedString>;
