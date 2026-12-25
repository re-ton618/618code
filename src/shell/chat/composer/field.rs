//! The field of a composer, where the message is written. On a phone Enter is a
//! new line in it, and only the cell sends.

use nsh_base::{input, theme};
use nsh_core::prelude::*;

use crate::model::field::{Field, Message as FieldMessage};
use crate::model::select;
use crate::model::settings::Sending;
use crate::model::steering;
use crate::model::thread::Thread;
use crate::model::threads::Message as ThreadMessage;
use crate::model::voice::{self, Message as VoiceMessage};
use crate::model::{Message, ThreadId};
use crate::shell::{Here, here, phone};
use crate::store::{Composer, Store};
use crate::theme as tokens;
use crate::ui::{Typing, selection};

/// One line of text, and what is over and under the field's lines: a field
/// of one line is as tall as a bar's cell.
pub(in crate::shell) fn line_height() -> f32 {
    phone::size(18.0, 22.0)
}

fn padding_x() -> f32 {
    phone::size(10.0, phone::PADDING)
}

pub(in crate::shell) const PADDING_Y: f32 = 10.0;

/// The most lines it grows to.
fn most_lines() -> f32 {
    phone::size(8.0, 6.0)
}

fn text_size() -> f32 {
    phone::size(12.0, 16.0)
}

/// A field narrower than this does not say who it is for.
const NARROW: f32 = 260.0;

/// The field, between the cells of the composer's bar. It grows taller with
/// its text; `left` is told where it begins.
pub(in crate::shell) fn field(
    thread: ThreadId,
    height: Signal<f32>,
    left: Signal<f32>,
) -> impl IntoElement {
    let Here { store, .. } = here();
    let Composer {
        field: reach,
        written,
        ..
    } = store.composer(thread);
    let draft = store.select(move |model| select::draft(model, thread));
    let narrow = signal(false);
    let placeholder = store.select(move |model| {
        let of = model.threads.get(&thread);
        let answers = of.is_some_and(|of| of.asks().is_some());
        if of.is_some_and(Thread::is_side_questions) && !answers {
            return "Ask about the thread\u{2026}".to_owned();
        }
        if let Some(handed) = of.filter(|of| of.parent.is_some() && !answers) {
            return format!("Tell {} something\u{2026}", handed.title);
        }
        let name = select::called(model, thread);
        let way = steering::ways(model, thread).first().copied();
        if narrow.get() {
            let short = match way {
                _ if answers => "Answer\u{2026}",
                Some(Sending::Steer) => "Steer\u{2026}",
                Some(Sending::Queue) => "Queue a message\u{2026}",
                None => "Message\u{2026}",
            };
            return short.to_owned();
        }
        match way {
            _ if answers => format!("Answer {name}\u{2026}"),
            Some(Sending::Steer) => format!("Steer {name}\u{2026}"),
            Some(Sending::Queue) => format!("Queue a message for {name}\u{2026}"),
            None => format!("Message {name}\u{2026}"),
        }
    });
    // What is offered for what is typed goes by the caret, and so does what
    // is spoken.
    let focused = signal(false);
    let selected = signal(None::<Selection>);
    let composing = signal(false);
    let state = computed(move || Field {
        selected: selected.get().map(|of| (of.start, of.end)),
        focused: focused.get(),
        composing: composing.get(),
    });
    effect(move || {
        let changed = FieldMessage::Changed(thread, state.get());
        untracked(|| store.dispatch(Message::Field(changed)));
    });
    // One that goes away with its tab tells of no blur.
    cleanup(move || store.dispatch(Message::Field(FieldMessage::Gone(thread))));
    let typing = Typing::new(reach);
    let field = input()
        .element_ref(&reach)
        .label("Message")
        .multiline(true)
        .submit_behavior(if phone::is_drawn() {
            SubmitBehavior::Newline
        } else {
            SubmitBehavior::Submit
        })
        .value(draft)
        .on_change(move |text: &str| {
            // Words that were spoken come in it in nobody's hands too.
            if focused.get_untracked() {
                written.set(true);
            }
            store.dispatch(Message::Threads(ThreadMessage::DraftChanged(
                thread,
                text.to_owned(),
            )));
        })
        // A long one is folded: what goes in it is the model's to say.
        .paste_behavior(PasteBehavior::Report)
        .on_paste(move |paste: &PasteEvent| {
            if paste.text.is_empty() {
                return;
            }
            // Nothing is written in the middle of a composition.
            reach.commit_composition();
            let pasted = FieldMessage::Pasted(thread, paste.text.clone());
            store.dispatch(Message::Field(pasted));
        })
        .on_submit(move |_: &str| {
            store.dispatch(Message::Threads(ThreadMessage::Sent(thread)));
            // It keeps the keyboard, and stays open for what is typed next.
        })
        .on_selection_change(move |to: &Selection| {
            typing.selects(to);
            selected.set(Some(*to));
        })
        .on_key_press(move |key: &str| {
            if key == "Escape" {
                give_up(store, thread);
            }
        })
        .on_composition_change(move |of: &Composition| composing.set(of.composing))
        .on_focus(move || {
            typing.begins();
            written.set(true);
            focused.set(true);
        })
        .on_blur(move || {
            typing.ends();
            written.set(false);
            focused.set(false);
        })
        .on_content_size_change(move |size: &Size<Points>| {
            height.set(
                size.height
                    .0
                    .clamp(line_height(), most_lines() * line_height()),
            );
        })
        .placeholder(placeholder)
        .placeholder_color(|| color(tokens::text_faint()))
        .caret_color(|| color(theme().primary))
        .selection_color(|| selection(theme().card))
        .flex_1()
        .min_w(px(0.0))
        .h(move || px(height.get() + 2.0 * PADDING_Y))
        .px(px(padding_x()))
        .py(px(PADDING_Y))
        .text_size(px(text_size()))
        .line_height(px(line_height()))
        .text_color(move || theme().foreground);

    view()
        .flex_1()
        .min_w(px(0.0))
        .flex_row()
        .on_layout(move |frame: &Bounds<Points>| {
            left.set(frame.origin.x.0);
            narrow.set(frame.size.width.0 < NARROW);
        })
        .transition_colors()
        .focus_within(|s| s.bg(move || theme().background))
        .child(field)
}

/// Escape, where there is no menu to close: what is spoken for the thread
/// is not wanted, nor what is told of it.
pub(super) fn give_up(store: Store, thread: ThreadId) {
    if store.peek(|model| voice::strip(model, thread).is_some()) {
        store.dispatch(Message::Voice(VoiceMessage::Discarded(thread)));
    }
}
