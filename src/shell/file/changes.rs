//! The changes of a file in the look an edit has in the chat, one place in
//! it under another.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::Shown;
use crate::agent::DiffLine;
use crate::files::Contents;
use crate::git::PatchLine;
use crate::model::Message;
use crate::model::folders::{self, FileId, Message as FolderMessage};
use crate::shell::chat::{MONO, change_tint, code_line_height, code_text_size, sign, sign_color};
use crate::shell::{Here, here};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};

/// Of a number, and the signs' room before the code.
const NUMBER_WIDTH: f32 = 44.0;
const NUMBER_PADDING: f32 = 6.0;
const SIGN_WIDTH: f32 = 14.0;
const END_PADDING: f32 = 12.0;
/// The line over each place, its own line included.
const PLACE_HEIGHT: f32 = 22.0 + CHROME_BORDER_WIDTH;
const PLACE_TEXT_SIZE: f32 = 10.0;

pub(super) fn changes(id: FileId, contents: Shown) -> impl IntoElement {
    let Here { store, .. } = here();
    let line = move |at: usize| {
        contents.with(|contents| match contents.as_deref() {
            Some(Contents::Changes { lines, .. }) => lines.get(at).cloned(),
            _ => None,
        })
    };
    let count = move || {
        contents.with(|contents| match contents.as_deref() {
            Some(Contents::Changes { lines, .. }) => lines.len(),
            _ => 0,
        })
    };
    let first = store.peek(|model| folders::open(model, id).map_or(0.0, |open| open.scroll.1));
    let rows = element_ref();
    view().flex_1().min_h(px(0.0)).selectable(true).child(
        list(count, move |at| {
            let line = computed(move || line(at.index()));
            dynamic(move || {
                line.get().map(|line| match line {
                    PatchLine::Place { lines, within } => place(lines, within, at.index() == 0),
                    PatchLine::Code(line) => code(line),
                })
            })
        })
        .element_ref(&rows)
        .estimated_item_size(px(code_line_height()))
        .initial_scroll_index(first as usize)
        .on_scroll(move |_: &ScrollEvent| {
            spawn(async move {
                if let Some(position) = rows.measure_scroll_position().await {
                    let scroll = (0.0, position.index as f32);
                    store.dispatch(Message::Folders(FolderMessage::Scrolled(id, scroll)));
                }
            });
        })
        .label("Changes")
        .flex_1()
        .min_h(px(0.0)),
    )
}

/// Where in the file the lines under it are.
fn place((from, to): (u32, u32), within: SharedString, is_first: bool) -> View {
    let line = |says: SharedString| text(says).text_size(px(PLACE_TEXT_SIZE)).number_of_lines(1);
    let lines = if from == to {
        format!("Line {from}")
    } else {
        format!("Lines {from}\u{2013}{to}")
    };
    view()
        .w_full()
        .h(px(PLACE_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(SIGN_WIDTH))
        .px(px(END_PADDING))
        .select_none()
        .bg(move || theme().card)
        .border_b_1()
        .when(!is_first, |line| line.border_t_1())
        .border_color(move || theme().border)
        .child(
            line(lines.into())
                .flex_shrink_0()
                .text_color(move || theme().muted_foreground),
        )
        .child(
            line(within)
                .flex_1()
                .min_w(px(0.0))
                .font_family(MONO)
                .text_color(tokens::text_faint),
        )
}

/// A line of the file, wrapped where it is longer than the pane is wide.
fn code(line: DiffLine) -> View {
    let DiffLine {
        change,
        number,
        text: says,
    } = line;
    let cell = |says: SharedString| {
        text(says)
            .font_family(MONO)
            .text_size(px(code_text_size()))
            .line_height(px(code_line_height()))
    };
    // What git says of a line is not one of the file.
    let of_file = number > 0;
    let gutter = view()
        .flex_shrink_0()
        .flex_row()
        .select_none()
        .child(
            cell(if of_file {
                number.to_string().into()
            } else {
                SharedString::default()
            })
            .w(px(NUMBER_WIDTH))
            .pr(px(NUMBER_PADDING))
            .text_right()
            .number_of_lines(1)
            .text_color(tokens::text_faint),
        )
        .child(
            cell(sign(change).into())
                .w(px(SIGN_WIDTH))
                .text_center()
                .text_color(sign_color(change)),
        );
    view()
        .w_full()
        .min_h(px(code_line_height()))
        // The sign comes after the line: before it, it would be taken for
        // the mark of a list and be copied with the line.
        .flex_row_reverse()
        .pr(px(END_PADDING))
        .bg(change_tint(change))
        .child(
            cell(says)
                .flex_1()
                .min_w(px(0.0))
                .select_text()
                .text_color(move || {
                    if of_file {
                        theme().foreground
                    } else {
                        tokens::text_faint()
                    }
                }),
        )
        .child(gutter)
}
