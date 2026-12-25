//! The tab groups of a window. The model has their layout
//! ([`crate::model::tabs`]); the dock area draws it and tells what the user
//! drags it into.

use nsh_base::dock::{DockAreaLayout, DockPanel, DockPlacement, DockTab, PanelId};
use nsh_base::{DockAreaEvent, dock_area, theme};
use nsh_core::element::{StyleRefinement, watch_measure};
use nsh_core::prelude::*;

use super::parts::STRIP_HEIGHT;
use super::{
    Here, REGION_GAP, add_tab_menu, agents, capri, chat, file, here, settings, tab_strip, usage,
};
use crate::model::Message;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::voice::Message as VoiceMessage;
use crate::model::windows::Message as WindowMessage;
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::strip;

/// The room between two tab groups, as between the window's regions. A
/// drag in it moves what the groups on its two sides take.
const GROUP_GAP: f32 = REGION_GAP;
/// The tint over where a dragged tab would land: 15% of the accent.
const DROP_TINT: f32 = 0.15;
/// How much the line of the pane in use stands out: 15% of the way from
/// the line's own lightness to the text's.
const LIT: f32 = 0.15;
/// How long that line takes to come and to go, in milliseconds.
const LIGHT_MS: f32 = 120.0;
const FADE_MS: f32 = 250.0;

/// The tab groups: each a bordered region of its own, a header of tabs over
/// the body of the one it shows. A tab dragged out of its header shows
/// where it would land: on a header, at that place in it; on the middle of
/// a body, in that group; on a side of one, in a new group that takes that
/// half; out of the window, in one of its own. Groups share the room with
/// only the regions' gap between them: a drag in the gap moves what each
/// takes, and a group that loses its last tab gives its room to what was
/// beside it.
///
/// Narrower than 600, one group shows at a time, every tab in its header;
/// nothing splits there.
pub(super) fn workspace() -> impl IntoElement {
    let here = here();
    let Here { store, window } = here;
    let layout = store.select(move |model| {
        model
            .windows
            .get(window)
            .map(|of| of.tabs.layout())
            .unwrap_or_default()
    });
    let windows = move |message| here.dispatch(Message::Windows(message));

    dock_area()
        .component_ref(&store.dock(window))
        .layout(move || layout.get())
        .on_layout_change(move |next: &DockAreaLayout| {
            let arranged = TabMessage::Arranged(next.center.clone());
            windows(WindowMessage::Tabs(window, arranged));
        })
        // The layout stays as it is: the tab goes to a window of its own.
        // Linux tells no place for it, so the system chooses one.
        .on_panel_drop_outside(move |event: &DockAreaEvent| {
            if let DockAreaEvent::PanelDropOutside(panel, _) = event
                && let Some(kind) = Kind::of(panel)
            {
                windows(WindowMessage::Moved(kind, None));
            }
        })
        .group_style(group)
        .tab_bar_style(tab_strip::tab_bar)
        .handle_accessibility_label("Resize tab groups")
        .drop_indicator_style(|s| {
            s.bg(move || theme().primary.opacity(DROP_TINT))
                .border_1()
                .border_color(move || theme().primary)
        })
        .render_tab(move |tab: &DockTab| {
            of_panel(&tab.panel, |kind| tab_strip::tab(here, kind, tab.active))
        })
        .render_toolbar(move |tab: &DockTab| {
            let zoomed = tab.zoomed;
            of_panel(&tab.panel, |kind| {
                view()
                    .flex_row()
                    .child(add_tab_menu::add_tab_menu(Some(kind)))
                    .when(zoomed, |bar| bar.child(tab_strip::unzoom(here)))
            })
        })
        .render_drag_preview(move |tab: &DockTab| {
            of_panel(&tab.panel, |kind| tab_strip::drag_preview(here, kind))
        })
        .render_panel(move |panel: &DockPanel| of_panel(&panel.id, |kind| body(here, kind)))
        .render_empty(|_: &DockPlacement| empty())
        .flex_1()
        .min_h(px(0.0))
        .on_layout(move |frame: &Bounds<Points>| store.laid_out(window, frame.size))
}

/// A tab group's frame: a region like the bars, on `background` with its
/// line around it and half the gap clear on every side.
fn group(style: StyleRefinement) -> StyleRefinement {
    style
        .m(px(GROUP_GAP / 2.0))
        .bg(move || theme().background)
        .border_1()
        .border_color(move || theme().border)
}

/// The line of the pane a key worked, brighter over its own for a moment
/// ([`crate::store::Store::pane_lit`]): the panes' own lines are all of one
/// style. It covers the window, in whose coordinates the panes are
/// measured, and takes no presses. A lone pane has none.
pub(super) fn outlines() -> impl IntoElement {
    let here = here();
    let Here { store, window } = here;
    let panes = store.select(move |model| {
        let panes = model
            .windows
            .get(window)
            .map(|of| of.tabs.panes())
            .unwrap_or_default();
        if panes.len() > 1 { panes } else { Vec::new() }
    });
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .pointer_events(PointerEvents::None)
        .child(each(
            panes,
            |&(pane, _): &(u64, Kind)| pane,
            move |pane, _| {
                let shown = computed(move || pane.get().1);
                outline(here, shown)
            },
        ))
}

/// The bright line of the pane that shows the tab of `shown`.
fn outline(Here { store, window }: Here, shown: Memo<Kind>) -> View {
    let lit_tab = store.pane_lit(window);
    let lit = computed(move || lit_tab.get() == Some(shown.get()));
    // Left, top, width and height of the pane: its body, the header over
    // it and the line around both.
    let frame = signal((0.0f32, 0.0f32, 0.0f32, 0.0f32));
    watch_measure(
        move || store.pane(window, shown.get()).node(),
        move |body: &Measurement, _| {
            let header = STRIP_HEIGHT + CHROME_BORDER_WIDTH;
            let next = (
                body.page.x.0 - CHROME_BORDER_WIDTH,
                body.page.y.0 - header - CHROME_BORDER_WIDTH,
                body.frame.size.width.0 + 2.0 * CHROME_BORDER_WIDTH,
                body.frame.size.height.0 + header + 2.0 * CHROME_BORDER_WIDTH,
            );
            if frame.get_untracked() != next {
                frame.set(next);
            }
        },
    );
    view()
        .absolute()
        .left(move || px(frame.get().0))
        .top(move || px(frame.get().1))
        .w(move || px(frame.get().2))
        .h(move || px(frame.get().3))
        .pointer_events(PointerEvents::None)
        .border_1()
        .border_color(lit_line)
        .opacity(move || if lit.get() { 1.0_f32 } else { 0.0 })
        .transition_opacity()
        .duration(move || if lit.get() { LIGHT_MS } else { FADE_MS })
        .ease_out()
}

/// The color of the line of the pane in use: the theme's own line, lighter
/// in a dark theme and darker in a light one. Its hue stays, as a blend
/// with the text, near white in every dark theme, would gray it.
fn lit_line() -> Hsla {
    let line = color(theme().border);
    let text = color(theme().foreground);
    Hsla {
        l: line.l + (text.l - line.l) * LIT,
        ..line
    }
}

/// What `draw` makes of the tab that a panel of the dock area is.
fn of_panel<E: IntoElement>(panel: &PanelId, draw: impl FnOnce(Kind) -> E) -> AnyElement {
    match Kind::of(panel) {
        Some(kind) => draw(kind).into_element(),
        None => view().into_element(),
    }
}

/// The body of a tab, which fills its group under the header. A press in it
/// gives its group the focus, and so do the pointer coming over it and Tab
/// reaching it: it is a stop of the keyboard's, from which Tab goes on to
/// what it holds.
///
/// What it holds is made as the tab is first shown and goes as it is
/// hidden: a hidden chat follows no stream. Its scroll place, its unfolded
/// rows and its draft are the thread's.
fn body(here: Here, kind: Kind) -> impl IntoElement {
    let Here { store, window } = here;
    let shown = store.select(move |model| {
        model
            .windows
            .get(window)
            .is_some_and(|of| of.tabs.shows(kind))
    });
    let focus = move || {
        here.dispatch(Message::Windows(WindowMessage::Tabs(
            window,
            TabMessage::Focus(kind),
        )));
    };
    // It has the keyboard while the key to speak with is held.
    let held = move |message: VoiceMessage| {
        if store.peek(|model| model.voice.key_is_down()) {
            here.dispatch(Message::Voice(message));
        }
    };
    view()
        .element_ref(&store.pane(window, kind))
        .focusable(shown)
        .on_focus(move || {
            store.types(window, None);
            focus();
        })
        .on_key_down(move |event: &KeyEvent| {
            held(match (kind, event.key.as_str()) {
                (Kind::Thread(thread), "Escape") => VoiceMessage::Discarded(thread),
                _ => VoiceMessage::Tapped,
            });
        })
        .on_key_up(move |_: &KeyEvent| held(VoiceMessage::Released))
        .on_blur(move || held(VoiceMessage::Released))
        .on_mouse_enter(move |event: &MouseEvent| {
            // Not while a tab or a split is dragged over it.
            if event.pressed_button.is_none() {
                store.pane_hovered(window, kind);
            }
        })
        .on_mouse_up(move |_: &MouseEvent| focus())
        .min_w(px(0.0))
        .min_h(px(0.0))
        .overflow_hidden()
        .child(when(
            move || shown.get(),
            move || {
                // For its fields ([`crate::ui::Typing`]).
                provide_context(kind);
                match kind {
                    Kind::Thread(thread)
                        if store.peek(|model| model.unread.title(thread).is_some()) =>
                    {
                        strip("This thread was made by a newer 618code. It is kept for that one.")
                            .border_b_1()
                            .border_color(move || theme().border)
                            .into_element()
                    }
                    Kind::Thread(thread) => chat::chat(thread).into_element(),
                    Kind::Settings => settings::settings().into_element(),
                    Kind::Agents => agents::agents().into_element(),
                    Kind::File(id) => file::file(id).into_element(),
                    Kind::Usage => usage::usage().into_element(),
                    Kind::Capri => capri::capri().into_element(),
                }
            },
        ))
}

/// The region with no tab open: a header with only the menu that opens
/// them, over one plain strip that says so.
fn empty() -> View {
    view()
        .flex_1()
        .style_with(group)
        .child(
            view()
                .style_with(tab_strip::tab_bar)
                .child(add_tab_menu::add_tab_menu(None)),
        )
        .child(
            strip("No tabs open. Use + to open one.")
                .border_b_1()
                .border_color(move || theme().border),
        )
}
