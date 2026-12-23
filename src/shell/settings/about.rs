//! About: what this is, and what it runs.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::TITLE;
use crate::model::catalog::Asked;
use crate::shell::{Here, here};
use crate::ui::{label_column_row, section_title, strip, warning_strip};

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
    let omp = store.select(|model| match &model.offers.asked {
        Asked::Waiting => "Asking\u{2026}".into(),
        Asked::Told => format!("OMP {}", model.offers.catalog.version).into(),
        Asked::Failed(_) => SharedString::from("Not available"),
    });
    let trouble = store.select(|model| match &model.offers.asked {
        Asked::Failed(why) => Some(why.clone()),
        _ => None,
    });
    view()
        .w_full()
        .child(section_title("Version"))
        .child(row(
            "Version",
            Box::new(|| format!("{TITLE} {}", env!("CARGO_PKG_VERSION")).into()),
        ))
        .child(row("Agents", Box::new(move || omp.get())))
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
                "Agents run as OMP on this computer, with your OMP accounts and settings. They \
                 can read and change the folders you add, as each thread's permission allows. OMP \
                 keeps the conversations.",
            )
            .border_b_1()
            .border_color(border),
        )
}

type AnyReactive = Box<dyn Fn() -> SharedString>;
