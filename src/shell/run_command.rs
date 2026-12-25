//! Where the user gives a project its command: what the run button starts.
//! It hangs over that button or under the project's name in the sidebar, and
//! starts nothing itself.

use nsh_base::{input, theme};
use nsh_core::prelude::*;
use nsh_core::{PasteBehavior, PasteEvent};

use super::{Here, here};
use crate::model::projects::{Message as ProjectMessage, command_line};
use crate::model::{Message, ProjectId};
use crate::theme as tokens;
use crate::ui::{
    Popup, accent_button, edged, label_column_row, section_title, selection, strip, warning_strip,
};

/// The popup it is in.
pub(super) const WIDTH: f32 = 340.0;
const PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;

/// The command of the project as it is now, to be changed. It is kept with
/// Enter or the cell beside it, and `popup` closes then.
pub(super) fn run_command(popup: Popup, project: ProjectId) -> View {
    let Here { store, .. } = here();
    let (name, command) = store.peek(|model| {
        let project = model.project(project);
        project.map_or_else(Default::default, |of| {
            (of.name.clone(), of.command.to_string())
        })
    });
    let typed = signal(command);
    // Several lines were pasted, of which the field would make one.
    let refused = signal(false);
    let several =
        computed(move || refused.get() || typed.with(|typed| command_line(typed).is_none()));
    let written = element_ref();
    let save = move || {
        if several.get_untracked() {
            return;
        }
        let command = typed.get_untracked();
        store.dispatch(Message::Projects(ProjectMessage::CommandGiven(
            project, command,
        )));
        popup.close();
    };
    let field = view()
        .flex_1()
        .min_w(px(0.0))
        .h_full()
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .border_l_1()
        .border_color(move || theme().border)
        .focus_within(|s| s.bg(move || theme().card))
        .child(
            input()
                .element_ref(&written)
                .label("Run command")
                .value(typed)
                .auto_correct(false)
                .auto_focus(true)
                .on_change(move |text: &str| {
                    refused.set(false);
                    typed.set(text.to_owned());
                })
                .paste_behavior(PasteBehavior::Report)
                .on_paste(move |paste: &PasteEvent| {
                    // As it is copied, it may have the end of its line.
                    let text = paste.text.trim_matches(['\n', '\r']);
                    refused.set(command_line(text).is_none());
                    if !refused.get_untracked() {
                        written.insert_text(text);
                    }
                })
                .on_submit(move |_: &str| save())
                .placeholder("cargo run")
                .placeholder_color(|| color(tokens::text_faint()))
                .caret_color(|| color(theme().primary))
                .selection_color(|| selection(theme().card))
                .flex_1()
                .min_w(px(0.0))
                .text_size(px(TEXT_SIZE))
                .text_color(move || theme().foreground),
        );
    view()
        .w_full()
        .child(section_title(format!("Run in {name}")))
        .child(
            label_column_row("Command")
                .child(field)
                .child(edged(accent_button("Save", save))),
        )
        .child(
            when(several, || {
                warning_strip("One line only. A script can do the rest.")
            })
            .otherwise(|| {
                strip(
                    "It runs in a hidden terminal, and only when you press Run. Leave it empty \
                     to have no button.",
                )
            }),
        )
}
