//! About: what this is, and what it is not.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::{CELL_PADDING, TEXT_SIZE};
use crate::TITLE;
use crate::ui::{label_column_row, section_title, strip, warning_strip};

pub(super) fn page() -> View {
    let border = move || theme().border;
    let row = move |name, says: String| {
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
    view()
        .w_full()
        .child(section_title("Version"))
        .child(row(
            "Version",
            format!("{TITLE} {}", env!("CARGO_PKG_VERSION")),
        ))
        .child(row("License", "GPL-3.0".to_owned()))
        .child(section_title("Prototype"))
        .child(
            warning_strip(
                "This is a prototype with simulated agents. The threads, everything the agents \
                 say and do, the usage limits and the microphone are made up.",
            )
            .border_b_1()
            .border_color(border),
        )
        .child(
            strip(
                "It runs no agents, does not read or change your projects and sends nothing over \
                 the network. It saves only its own settings and window layout.",
            )
            .border_b_1()
            .border_color(border),
        )
}
