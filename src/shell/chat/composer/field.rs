//! The field of a composer, where the message is written.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use crate::model::select;
use crate::model::threads::Message as ThreadMessage;
use crate::model::voice::{self, Message as VoiceMessage};
use crate::model::{Message, Status, ThreadId};
use crate::shell::{Here, here};
use crate::store::Composer;
use crate::theme as tokens;
use crate::ui::selection;

/// One line of text, and what is over and under the field's lines: a field
/// of one line is as tall as a bar's cell.
pub(super) const LINE_HEIGHT: f32 = 18.0;
const PADDING_X: f32 = 10.0;
pub(super) const PADDING_Y: f32 = 10.0;
/// The most lines it grows to.
const MOST_LINES: f32 = 8.0;
const TEXT_SIZE: f32 = 12.0;

/// The field, between the cells of the composer's bar. It grows taller with
/// its text.
pub(super) fn field(thread: ThreadId, height: Signal<f32>) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer { field, written, .. } = store.composer(thread);
    let draft = store.select(move |model| select::draft(model, thread));
    let placeholder = store.select(move |model| {
        let of = model.threads.get(&thread);
        if let Some(handed) = of.filter(|of| of.parent.is_some()) {
            return format!("Tell {} something\u{2026}", handed.title);
        }
        let profile = model
            .desk(thread)
            .and_then(|desk| model.settings.profile(desk.setup.profile));
        let name = profile.map_or("the agent", |profile| profile.name.as_str());
        match select::status(model, thread) {
            Status::AwaitsAnswer => format!("Answer {name}\u{2026}"),
            Status::Running | Status::AwaitsApproval => {
                format!("Queue a message for {name}\u{2026}")
            }
            Status::Idle | Status::Done | Status::Failed { .. } => {
                format!("Message {name}\u{2026}")
            }
        }
    });
    let field = input()
        .element_ref(&field)
        .label("Message")
        .multiline(true)
        .submit_behavior(SubmitBehavior::Submit)
        .value(draft)
        .on_change(move |text: &str| {
            written.set(true);
            store.dispatch(Message::Threads(ThreadMessage::DraftChanged(
                thread,
                text.to_owned(),
            )));
        })
        .on_submit(move |_: &str| {
            store.dispatch(Message::Threads(ThreadMessage::Sent(thread)));
            // It keeps the keyboard, and stays open for what is typed next.
        })
        .on_selection_change(move |selected: &Selection| {
            let moved = VoiceMessage::CaretMoved(thread, selected.end);
            store.dispatch(Message::Voice(moved));
        })
        .on_key_press(move |key: &str| {
            let speaks = || store.peek(|model| voice::strip(model, thread).is_some());
            if key == "Escape" && speaks() {
                store.dispatch(Message::Voice(VoiceMessage::Discarded(thread)));
            }
        })
        .on_focus(move || written.set(true))
        .on_blur(move || written.set(false))
        .on_content_size_change(move |size: &Size<Points>| {
            height.set(size.height.0.clamp(LINE_HEIGHT, MOST_LINES * LINE_HEIGHT));
        })
        .placeholder(placeholder)
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().card))
        .flex_1()
        .min_w(px(0.0))
        .h(move || px(height.get() + 2.0 * PADDING_Y))
        .px(px(PADDING_X))
        .py(px(PADDING_Y))
        .text_size(px(TEXT_SIZE))
        .line_height(px(LINE_HEIGHT))
        .text_color(move || theme().foreground);

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .transition_colors()
        .focus_within(|s| s.bg(move || theme().background))
        .child(field)
}
