//! What fills the model's context in the current thread, in the popup of its
//! cell: what each part takes of all the room there is, what is left, and what
//! the agent keeps free. The agent is asked as the popup opens; until it
//! answered that is what the popup says.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::agent::ContextParts;
use crate::model::context::{self, Differs, Filled, Message as ContextMessage};
use crate::model::{Message, ThreadId, select};
use crate::shell::usage::grouped;
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Popup, bar_popup, section_title, strip};

const POPUP_WIDTH: f32 = 320.0;
const ROW_HEIGHT: f32 = 24.0;
const PADDING: f32 = 10.0;
const ROWS_PADDING: f32 = 4.0;
const TEXT_SIZE: f32 = 11.0;
/// The columns of the tokens and of their share: "1,048,576" and "34.2%".
const TOKENS_WIDTH: f32 = 72.0;
const SHARE_WIDTH: f32 = 48.0;

/// How loud a row is.
#[derive(Clone, Copy, PartialEq)]
enum Row {
    /// What is used, all of it.
    Sum,
    Part,
    /// What is not used.
    Left,
}

/// The cell of the thread that is `current`, whose popup opens from `trigger`.
/// Its agent is asked each time that opens, and as another thread comes to the
/// front under it.
pub(super) fn opens(current: Memo<Option<ThreadId>>, trigger: View) -> impl IntoElement {
    let Here { store, .. } = here();
    let popup = Popup::new();
    effect(move || {
        if popup.is_open()
            && let Some(thread) = current.get()
        {
            let opened = ContextMessage::Opened(thread);
            untracked(|| store.dispatch(Message::Context(opened)));
        }
    });
    let trigger = trigger.style_when(
        move || popup.is_open(),
        |s| s.bg(move || theme().background),
    );
    bar_popup(popup, POPUP_WIDTH, trigger, move || {
        dynamic(move || {
            let thread = current.get();
            untracked(|| view().w_full().children(thread.map(parts)))
        })
        .into_element()
    })
}

fn parts(thread: ThreadId) -> View {
    let Here { store, .. } = here();
    let agent = store.peek(|model| select::agent(model, thread)).name();
    let filled = store.select(move |model| context::filled(model, thread));
    let differs = store.select(move |model| context::differs(model, thread));
    let border = move || theme().border;
    view()
        .w_full()
        .child(section_title("Context"))
        .child(dynamic(move || match filled.get() {
            Filled::Asked => strip(format!("Asking {agent}\u{2026}")).into_element(),
            Filled::Unknown(why) => strip(why).into_element(),
            Filled::Told { parts, .. } => {
                let mut says = format!("Estimates by {agent}, as it was when you opened this.");
                if parts.kept_free > 0 {
                    says += " Once only what is kept free is left, it sums the conversation up.";
                }
                view()
                    .w_full()
                    .child(rows(&parts))
                    .child(strip(says).border_t_1().border_color(border))
                    .children(differs.get().map(|why| {
                        strip(explained(why, &parts))
                            .border_t_1()
                            .border_color(border)
                    }))
                    .into_element()
            }
        }))
}

fn explained(why: Differs, told: &ContextParts) -> String {
    match why {
        Differs::Room(room) => format!(
            "The bar tells the share of the {} tokens that the model you chose for the next \
             message has room for.",
            grouped(room.into())
        ),
        Differs::WentOn => "The thread went on since, which the bar tells. Open this again for \
                            what fills it now."
            .to_owned(),
        Differs::Counted(share) => format!(
            "The bar says {share}%, by what the last request read and wrote. {}",
            told.counts
        ),
    }
}

fn rows(told: &ContextParts) -> View {
    let parts = told.parts.iter();
    let parts = parts.map(|(name, tokens)| (Row::Part, name.clone(), *tokens));
    let left = [("Free", told.free()), ("Kept free", told.kept_free)];
    let left = left.into_iter().filter(|(_, tokens)| *tokens > 0);
    let sum = (Row::Sum, "Used".into(), told.used());
    let rows = [sum]
        .into_iter()
        .chain(parts)
        .chain(left.map(|(name, tokens)| (Row::Left, name.into(), tokens)));
    view()
        .w_full()
        .py(px(ROWS_PADDING))
        .children(rows.map(|(kind, name, tokens)| row(kind, name, tokens, told.room)))
}

fn row(kind: Row, name: SharedString, tokens: u32, room: u32) -> View {
    let share = share(tokens, room);
    let line = |says: Text| {
        says.text_size(px(TEXT_SIZE))
            .number_of_lines(1)
            .text_color(move || match kind {
                Row::Sum => theme().popover_foreground,
                Row::Part => theme().muted_foreground,
                Row::Left => tokens::text_faint(),
            })
    };
    let figure = |says: String, width: f32| {
        line(text(says))
            .w(px(width))
            .flex_shrink_0()
            .text_right()
            .tabular_nums()
    };
    let count = grouped(tokens.into());
    view()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .px(px(PADDING))
        .role(AccessibilityRole::Text)
        .label(format!("{name}: {count} tokens, {share}"))
        .child(line(text(name)).flex_1().min_w(px(0.0)))
        .child(figure(count, TOKENS_WIDTH))
        .child(figure(share, SHARE_WIDTH))
}

/// The share of all the room, to a tenth where it is small.
fn share(tokens: u32, room: u32) -> String {
    let percent = f64::from(tokens) * 100.0 / f64::from(room.max(1));
    if percent < 0.05 {
        "<0.1%".to_owned()
    } else if percent < 9.95 {
        format!("{percent:.1}%")
    } else {
        format!("{percent:.0}%")
    }
}

#[cfg(test)]
mod tests {
    use super::share;

    #[test]
    fn a_small_share_is_told_to_a_tenth() {
        let of = |tokens| share(tokens, 1_048_576);
        assert_eq!(of(200), "<0.1%");
        assert_eq!(of(3_023), "0.3%");
        assert_eq!(of(104_000), "9.9%");
        assert_eq!(of(358_576), "34%");
    }
}
