//! The menu over a composer while an `@` or a `/` is typed in it: files or
//! commands, the chosen one in the accent. The keyboard stays in the field:
//! while the menu is open its keys are bound over the field's own. What it
//! offers and does is in [`crate::model::hints`]. On a phone it takes room of its
//! own over the field and binds no keys: Enter is a new line there.

use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_base::{button, theme};
use nsh_core::EllipsizeMode;
use nsh_core::element::KeyboardTaps;
use nsh_core::keymap::When;
use nsh_core::prelude::*;

use super::field::give_up;
use crate::model::commands::Kind;
use crate::model::field::Message as FieldMessage;
use crate::model::hints::{self, Message as HintMessage, Row, What};
use crate::model::{Message, ThreadId, recall};
use crate::shell::chat::row::whole;
use crate::shell::{Here, here, phone};
use crate::theme as tokens;
use crate::ui::Icon;

/// As the rows of the app's menus are.
fn row_height() -> f32 {
    phone::size(30.0, phone::CELL_HEIGHT)
}

fn padding() -> f32 {
    phone::size(10.0, phone::PADDING)
}

const GAP: f32 = 8.0;

fn text_size() -> f32 {
    phone::size(11.0, 14.0)
}

fn about_size() -> f32 {
    phone::size(10.0, 12.0)
}

fn icon_size() -> f32 {
    phone::size(12.0, 16.0)
}

/// The most rows in sight.
const MOST_ROWS: usize = 8;
/// The most where it takes room from what waits for the user.
const MOST_ROWS_WAITING: usize = 4;
/// As wide as its room, up to this.
const MOST_WIDTH: f32 = 560.0;
/// The least of a row that what is said at its right leaves its name.
const NAME_SHARE: f32 = 0.35;
/// How long an Enter that took something may be held before its repeats are
/// told apart by their pace: longer than a keyboard waits with the first.
const HELD_FOR: Duration = Duration::from_secs(1);
const REPEATS_WITHIN: Duration = Duration::from_millis(80);

/// Where the menu goes, and the menu while there is one: over the top of
/// what it is put in, from `left` on. What waits to be allowed is not to be
/// covered: then it is the first of what it is put in.
pub(in crate::shell) fn hints(thread: ThreadId, left: Signal<f32>) -> [AnyElement; 2] {
    let Here { store, .. } = here();
    let rows = store.select(move |model| hints::rows(model, thread));
    let open = computed(move || rows.with(|rows| !rows.is_empty()));
    let takes_room =
        store.select(move |model| phone::is_drawn() || hints::takes_room(model, thread));
    if !phone::is_drawn() {
        bind(thread, open);
    }
    let place = element_ref();
    let width = signal(MOST_WIDTH);
    // How many rows there is room for.
    let most = signal(MOST_ROWS);
    let border = move || theme().border;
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
    let menu = dynamic(move || {
        if !open.get() {
            return None;
        }
        if takes_room.get() {
            let menu = untracked(|| menu(thread, rows, || MOST_ROWS_WAITING));
            let menu = menu.w_full().border_b_1().border_color(border);
            return Some(menu.into_element());
        }
        let menu = untracked(|| menu(thread, rows, move || most.get()))
            .w(move || px(width.get().min(MOST_WIDTH)))
            .border_1()
            .border_color(border);
        let over = overlay()
            .anchor(&place)
            .placement(Placement::Top)
            .align(Align::Start)
            .offset(px(0.0))
            .on_position(move |at: &OverlayPosition| {
                let room = at.available.height.0 - 2.0 * tokens::CHROME_BORDER_WIDTH;
                let fit = match at.placement {
                    Placement::Top => (room / row_height()) as usize,
                    // Too tall, it went over the field: a shorter one is
                    // told what room there is above.
                    _ => most.get_untracked() / 2,
                };
                most.set(fit.clamp(1, MOST_ROWS));
            })
            // Another window that takes the keyboard is told of so, too.
            .on_press_outside(move |_: &Point<Points>| {
                store.dispatch(Message::Hints(HintMessage::Left));
            })
            .child(menu);
        Some(over.into_element())
    });
    [anchor.into_element(), menu]
}

/// Has the keys work the menu while it is `open`: before the field hears
/// them, and not while an input method composes in it. The arrows bring back
/// earlier messages where there is none and the field is empty
/// ([`crate::model::recall`]).
///
/// Enter is bound for as long as the field has the keyboard, and sends where it
/// takes nothing. NSH passes over the repeats of a held key only until some
/// binding comes or goes. So what Enter closed keeps its keys until that is
/// surely let go; and what comes just as they go is still a repeat.
fn bind(thread: ThreadId, open: Memo<bool>) {
    let Here { store, .. } = here();
    let on = move |key: &str, repeat: bool, press: Rc<dyn Fn()>| {
        let options = KeyOptions {
            when: When::Always,
            repeat,
            for_focus: true,
            ..KeyOptions::default()
        };
        on_key_with(key, options, move |_| press());
    };
    // Enter was pressed in the menu, how many times, and when its keys went.
    let entered = signal(false);
    let enters = stored(0u32);
    let let_go = stored(None::<Instant>);
    let bound = computed(move || open.get() || entered.get());
    let recalls = store.select(move |model| recall::takes_arrows(model, thread));
    let arrows = computed(move || bound.get() || recalls.get());
    effect(move || {
        if !arrows.get() {
            return;
        }
        for (key, by) in [("up", -1), ("down", 1)] {
            let press = move || {
                entered.set(false);
                if open.get_untracked() {
                    store.dispatch(Message::Hints(HintMessage::Moved(by)));
                } else if recalls.get_untracked() {
                    store.dispatch(Message::Field(FieldMessage::Recalled(thread, by)));
                }
            };
            on(key, true, Rc::new(press));
        }
    });
    effect(move || {
        if !bound.get() {
            return;
        }
        for (key, message) in [
            ("tab", HintMessage::Taken(None)),
            ("escape", HintMessage::Closed),
        ] {
            let press = move || {
                // Another key: Enter is no longer held.
                entered.set(false);
                if open.get_untracked() {
                    store.dispatch(Message::Hints(message.clone()));
                } else if matches!(message, HintMessage::Closed) {
                    give_up(store, thread);
                }
            };
            on(key, false, Rc::new(press));
        }
    });

    let owner = Owner::current();
    let enter = move || {
        let now = nsh_core::time::now();
        let went = let_go.get();
        if went.is_some_and(|at| now.saturating_duration_since(at) < REPEATS_WITHIN) {
            return;
        }
        if open.get_untracked() {
            let press = enters.with(|enters| {
                *enters += 1;
                *enters
            });
            entered.set(true);
            owner.run(|| {
                set_timeout(HELD_FOR, move || {
                    if enters.get() == press && entered.get_untracked() {
                        entered.set(false);
                        let_go.replace(Some(nsh_core::time::now()));
                    }
                });
            });
        }
        store.dispatch(Message::Hints(HintMessage::Entered(thread)));
    };
    let focused = store.select(move |model| model.field.of(thread).focused);
    effect(move || {
        if focused.get() {
            on("enter", false, Rc::new(enter));
        }
    });
}

type Rows = Memo<Rc<[Row]>>;

/// The rows, of which no more than `most` are in sight.
fn menu(thread: ThreadId, rows: Rows, most: impl Fn() -> usize + 'static) -> View {
    let Here { store, .. } = here();
    let chosen = store.select(move |model| hints::chosen(model, thread));
    let count = computed(move || rows.with(|rows| rows.len()));
    let in_sight = computed(move || count.get().min(most()));
    let reach = element_ref();
    let offset = stored(0.0_f32);
    // The chosen row comes into view by the shortest way.
    effect(move || {
        let top = chosen.get() as f32 * row_height();
        let height = in_sight.get() as f32 * row_height();
        let at = offset.get();
        let to = at.clamp((top + row_height() - height).max(0.0), top);
        if to != at {
            offset.replace(to);
            reach.scroll_to(point(px(0.0), px(to)), false);
        }
    });
    let list = list(count, move |at| {
        let row = computed(move || rows.with(|rows| rows.get(at.index()).cloned()));
        // Only the keys choose one, and a phone has none.
        let is_chosen = move || !phone::is_drawn() && chosen.get() == at.index();
        line(row, computed(is_chosen))
    })
    .element_ref(&reach)
    .keyboard_taps(KeyboardTaps::Always)
    .estimated_item_size(px(row_height()))
    .on_scroll(move |event: &ScrollEvent| {
        offset.replace(event.offset.y.0);
    })
    .w_full()
    .h(move || px(in_sight.get() as f32 * row_height()));
    view()
        .bg(move || theme().popover)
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
        .h(px(row_height()))
        .flex_row()
        .items_center()
        .gap(px(GAP))
        .px(px(padding()))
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
            let one_line = |text: Text| whole(text).number_of_lines(1);
            let name = one_line(marked(name).text_size(px(text_size())).text_color(color));
            let cut = match what {
                What::File | What::Folder => EllipsizeMode::Head,
                What::Command(_) => EllipsizeMode::Tail,
            };
            let about = one_line(marked(about).text_size(px(about_size())))
                .text_overflow(cut)
                .flex_1()
                .min_w(px(0.0))
                .text_right()
                .text_color(tokens::text_faint);
            let mut shown = vec![
                icon(what)
                    .view(icon_size())
                    .text_color(quiet)
                    .into_element(),
                name.min_w(relative(NAME_SHARE)).into_element(),
            ];
            if !takes.is_empty() {
                let takes = one_line(text(takes).text_size(px(about_size())))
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
