//! The menu over a composer while an `@` or a `/` is typed in it: files or
//! commands, the chosen one in the accent. The keyboard stays in the field:
//! while the menu is open its keys are bound over the field's own. What it
//! offers and does is in [`crate::model::hints`].

use std::ops::Range;

use nsh_base::{button, theme};
use nsh_core::EllipsizeMode;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use crate::model::commands::Kind;
use crate::model::hints::{self, Message as HintMessage, Row, What};
use crate::model::{Message, ThreadId};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::Icon;

/// As the rows of the app's menus are.
const ROW_HEIGHT: f32 = 30.0;
const PADDING: f32 = 10.0;
const GAP: f32 = 8.0;
const TEXT_SIZE: f32 = 11.0;
const ABOUT_SIZE: f32 = 10.0;
const ICON_SIZE: f32 = 12.0;
/// The most rows in sight.
const MOST_ROWS: usize = 8;
/// As wide as its room, up to this.
const MOST_WIDTH: f32 = 560.0;
/// The least of a row that what is said at its right leaves its name.
const NAME_SHARE: f32 = 0.35;

/// Where the menu goes, and the menu while there is one: over the top of
/// what it is put in, from `left` on.
pub(super) fn hints(thread: ThreadId, left: Signal<f32>) -> [AnyElement; 2] {
    let Here { store, .. } = here();
    let rows = store.select(move |model| hints::rows(model, thread));
    let open = computed(move || rows.with(|rows| !rows.is_empty()));
    bind(thread, open);
    let place = element_ref();
    let width = signal(MOST_WIDTH);
    let anchor = view()
        .element_ref(&place)
        .absolute()
        // Its last line is the composer's own first.
        .top(px(0.0))
        .left(move || px(left.get()))
        .right(px(0.0))
        .h(px(0.0))
        .pointer_events(PointerEvents::None)
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0));
    let menu = when(open, move || {
        overlay()
            .anchor(&place)
            .placement(Placement::Top)
            .align(Align::Start)
            .offset(px(0.0))
            .child(menu(thread, rows, width))
    });
    [anchor.into_element(), menu.into_element()]
}

/// Has the keys work the menu while it is `open`: before the field hears
/// them, and not while an input method composes in it.
fn bind(thread: ThreadId, open: Memo<bool>) {
    let Here { store, .. } = here();
    let takes = store.select(move |model| hints::enter_takes(model, thread));
    let on = move |key: &str, message: HintMessage| {
        let options = KeyOptions {
            when: When::Always,
            repeat: matches!(message, HintMessage::Moved(_)),
            for_focus: true,
            ..KeyOptions::default()
        };
        on_key_with(key, options, move |_| {
            store.dispatch(Message::Hints(message.clone()));
        });
    };
    effect(move || {
        if open.get() {
            on("up", HintMessage::Moved(-1));
            on("down", HintMessage::Moved(1));
            on("tab", HintMessage::Taken(None));
            on("escape", HintMessage::Closed);
        }
    });
    effect(move || {
        if open.get() && takes.get() {
            on("enter", HintMessage::Taken(None));
        }
    });
}

type Rows = Memo<std::rc::Rc<[Row]>>;

fn menu(thread: ThreadId, rows: Rows, width: Signal<f32>) -> View {
    let Here { store, .. } = here();
    let chosen = store.select(move |model| hints::chosen(model, thread));
    let count = computed(move || rows.with(|rows| rows.len()));
    let in_sight = computed(move || count.get().min(MOST_ROWS));
    let reach = element_ref();
    let offset = stored(0.0_f32);
    // The chosen row comes into view by the shortest way.
    effect(move || {
        let top = chosen.get() as f32 * ROW_HEIGHT;
        let height = in_sight.get() as f32 * ROW_HEIGHT;
        let at = offset.get();
        let to = at.clamp((top + ROW_HEIGHT - height).max(0.0), top);
        if to != at {
            offset.replace(to);
            reach.scroll_to(point(px(0.0), px(to)), false);
        }
    });
    let list = list(count, move |at| {
        let row = computed(move || rows.with(|rows| rows.get(at.index()).cloned()));
        line(row, computed(move || chosen.get() == at.index()))
    })
    .element_ref(&reach)
    .estimated_item_size(px(ROW_HEIGHT))
    .on_scroll(move |event: &ScrollEvent| {
        offset.replace(event.offset.y.0);
    })
    .w_full()
    .h(move || px(in_sight.get() as f32 * ROW_HEIGHT));
    view()
        .w(move || px(width.get().min(MOST_WIDTH)))
        .bg(move || theme().popover)
        .border_1()
        .border_color(move || theme().border)
        .role(AccessibilityRole::List)
        .label("Suggestions")
        .child(list)
}

/// A row, which goes from one thing to another as more is typed.
fn line(row: Memo<Option<Row>>, chosen: Memo<bool>) -> impl IntoElement {
    let Here { store, .. } = here();
    let take = move || {
        if let Some(row) = row.get_untracked() {
            store.dispatch(Message::Hints(HintMessage::Taken(Some(row.key))));
        }
    };
    let color = move || {
        if chosen.get() {
            theme().primary
        } else {
            theme().popover_foreground
        }
    };
    let quiet = move || {
        if chosen.get() {
            theme().primary
        } else {
            theme().muted_foreground
        }
    };
    button()
        .w_full()
        .h(px(ROW_HEIGHT))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(PADDING))
        // The keyboard stays in the field.
        .focusable(false)
        .accessibility_label(move || {
            row.with(|row| row.as_ref().map(|row| row.key.clone()).unwrap_or_default())
        })
        .selected(chosen)
        .hover(|s| s.bg(move || theme().card))
        .active(|s| s.bg(move || theme().border))
        .style_when(chosen, |s| s.bg(tokens::chosen_tint))
        .on_press(take)
        .child(dynamic(move || {
            let Some(row) = row.get() else {
                return Vec::new();
            };
            let Row {
                what,
                name,
                takes,
                about,
                ..
            } = row;
            let one_line = |text: Text| text.number_of_lines(1);
            let name = one_line(marked(name).text_size(px(TEXT_SIZE)).text_color(color));
            let cut = match what {
                What::File | What::Folder => EllipsizeMode::Head,
                What::Command(_) => EllipsizeMode::Tail,
            };
            let about = one_line(marked(about).text_size(px(ABOUT_SIZE)))
                .text_overflow(cut)
                .flex_1()
                .min_w(px(0.0))
                .text_right()
                .text_color(tokens::text_faint);
            let mut shown = vec![
                icon(what).view(ICON_SIZE).text_color(quiet).into_element(),
                name.min_w(relative(NAME_SHARE)).into_element(),
            ];
            if !takes.is_empty() {
                let takes = one_line(text(takes).text_size(px(ABOUT_SIZE)))
                    .flex_shrink_0()
                    .text_color(tokens::text_faint);
                shown.push(takes.into_element());
            }
            shown.push(about.into_element());
            shown
        }))
}

const fn icon(what: What) -> Icon {
    match what {
        What::Command(Kind::App) => Icon::Settings,
        What::Command(Kind::Agent) => Icon::Terminal,
        What::Command(Kind::Skill) => Icon::Thinking,
        What::File => Icon::File,
        What::Folder => Icon::Folder,
    }
}

/// The text, what was typed of it in the accent.
fn marked((says, marks): (SharedString, Vec<Range<usize>>)) -> Text {
    let mut parts = Vec::new();
    let mut from = 0;
    for mark in marks {
        parts.push(text(says[from..mark.start].to_owned()));
        parts.push(
            text(says[mark.clone()].to_owned())
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(move || theme().primary),
        );
        from = mark.end;
    }
    parts.push(text(says[from..].to_owned()));
    text("").children(parts)
}
