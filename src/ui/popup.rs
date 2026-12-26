//! What hangs at a cell of a bar, a composer or the sidebar: a `popover` panel
//! with one line around it. It stays in the window: on the side of its cell
//! that has the room, it ends with the bar, and scrolls where the window has
//! no room for all of it.

use nsh_base::{PopoverElement, PopoverEvent, popover, theme};
use nsh_core::element::watch_measure;
use nsh_core::prelude::*;

use super::keyboard::Back;
use crate::theme::CHROME_BORDER_WIDTH;

/// Clears the bar's line over the trigger.
const OFFSET: f32 = 1.0;
/// What a popup stays from the window's edges: as far as the bar does.
const MARGIN: f32 = 8.0;
/// The room that is enough to stay on the side that was asked for: what the
/// panel of a composer takes.
const ENOUGH: f32 = 340.0;
/// The room of a window that is not laid out yet.
const ANY_ROOM: f32 = 4_000.0;

/// Whether a [`bar_popup`] is up, for its trigger to show and for what is
/// in it to close it, and the room it has.
#[derive(Clone, Copy)]
pub(crate) struct Popup {
    open: Signal<bool>,
    room: Signal<f32>,
}

impl Popup {
    /// One that is not up yet.
    pub(crate) fn new() -> Self {
        Self {
            open: signal(false),
            room: signal(ANY_ROOM),
        }
    }

    pub(crate) fn is_open(self) -> bool {
        self.open.get()
    }

    pub(crate) fn open(self) {
        self.open.set(true);
    }

    pub(crate) fn close(self) {
        self.open.set(false);
    }

    /// How tall what is in it can be before the popup scrolls as a whole: for
    /// a list in it that scrolls by itself, so that what is under that stays.
    pub(crate) fn room(self) -> f32 {
        self.room.get()
    }
}

/// A popup `width` wide that opens upward from `trigger`, or downward from one
/// at the top of the window, their left edges in line where the window has the
/// room. `content` makes what is in it each time it opens. A press outside,
/// Escape and the trigger close it.
pub(crate) fn bar_popup(
    popup: Popup,
    width: f32,
    trigger: impl IntoElement,
    content: impl Fn() -> AnyElement + 'static,
) -> View {
    let around = element_ref();
    let (spot, panel) = hanging(popup, width, Placement::Top, around, content);
    view()
        .element_ref(&around)
        .h_full()
        .flex_shrink_0()
        .flex_row()
        .child(spot)
        .child(panel.trigger(trigger))
}

/// The same at the `placement` side of what it is put in, for a cell whose
/// press does something else: what opens it is [`Popup::open`].
pub(crate) fn anchored_popup(
    popup: Popup,
    width: f32,
    placement: Placement,
    content: impl Fn() -> AnyElement + 'static,
) -> View {
    let around = element_ref();
    let (spot, panel) = hanging(popup, width, placement, around, content);
    view()
        .element_ref(&around)
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .w(px(0.0))
        .child(spot)
        .child(panel)
}

/// The spot the popup hangs at, beside its cell, and the popup. `around` is
/// what both are in.
fn hanging(
    popup: Popup,
    width: f32,
    placement: Placement,
    around: ElementRef,
    content: impl Fn() -> AnyElement + 'static,
) -> (View, PopoverElement) {
    // How far before its cell it begins, to end with the bar, and on which side
    // of it: Linux places a popup by the screen, and knows nothing of the
    // window's edges.
    let before = signal(0.0f32);
    let on = signal(placement);
    effect(move || {
        if !popup.is_open() {
            return;
        }
        watch_measure(
            move || around.node(),
            move |at: &Measurement, window: Size<Points>| {
                let (left, top) = (at.page.x.0, at.page.y.0);
                let under = window.height.0 - top - at.frame.size.height.0;
                let (side, space) = side(placement, top, under);
                becomes(before, shift(left, width, window.width.0));
                becomes(on, side);
                becomes(popup.room, room(space));
            },
        );
    });

    Back::new(around).follows(move || popup.is_open());

    let spot = element_ref();
    let panel = popover()
        .anchor(spot)
        .open(move || Some(popup.is_open()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(open, _) = event {
                popup.open.set(*open);
            }
        })
        .placement(move || on.get())
        .align(Align::Start)
        .offset(px(OFFSET))
        .margin(px(MARGIN))
        .popup_style(move |s| {
            s.w(px(width))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
        })
        .child(
            scroll()
                .w_full()
                .max_h(move || px(popup.room()))
                .child(dynamic(move || untracked(&content))),
        );
    let spot = view()
        .element_ref(&spot)
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(move || px(-before.get()))
        .w(px(1.0))
        .pointer_events(PointerEvents::None);
    (spot, panel)
}

/// Sets `signal` where that changes it: the popup is placed anew each time.
fn becomes<T: Copy + PartialEq + 'static>(signal: Signal<T>, to: T) {
    if signal.get_untracked() != to {
        signal.set(to);
    }
}

/// How far before a cell at `left` a popup `width` wide begins, to end where
/// the bar does in a window `window` wide.
fn shift(left: f32, width: f32, window: f32) -> f32 {
    let over = left + width - (window - MARGIN);
    over.min(left - MARGIN).max(0.0)
}

/// The side a popup goes to of a cell with this much of the window `over` and
/// `under` it, and how much that is: the side `asked` for, unless there is
/// little and the other has more.
fn side(asked: Placement, over: f32, under: f32) -> (Placement, f32) {
    let (over, under) = ((Placement::Top, over), (Placement::Bottom, under));
    let (first, other) = match asked {
        Placement::Top => (over, under),
        _ => (under, over),
    };
    if first.1 >= ENOUGH || first.1 >= other.1 {
        first
    } else {
        other
    }
}

/// How tall what is in a popup can be, inside its line, on a side of its cell
/// with this much `space`.
fn room(space: f32) -> f32 {
    (space - OFFSET - MARGIN - 2.0 * CHROME_BORDER_WIDTH).max(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_popup_begins_with_its_cell_and_ends_with_the_bar() {
        assert_eq!(shift(100.0, 320.0, 700.0), 0.0);
        // It would end at 900 of 700.
        assert_eq!(shift(580.0, 320.0, 700.0), 208.0);
        // One that has no room at all begins with the bar.
        assert_eq!(shift(50.0, 720.0, 700.0), 42.0);
    }

    #[test]
    fn a_popup_goes_where_it_is_asked_to_unless_the_other_side_has_more_room() {
        use Placement::{Bottom, Top};
        // From the bottom bar, and from the top one.
        assert_eq!(side(Top, 852.0, 8.0), (Top, 852.0));
        assert_eq!(side(Top, 8.0, 852.0), (Bottom, 852.0));
        // It is less, but enough.
        assert_eq!(side(Top, 400.0, 500.0), (Top, 400.0));
        assert_eq!(side(Top, 200.0, 500.0), (Bottom, 500.0));
        // Little on both sides.
        assert_eq!(side(Bottom, 100.0, 120.0), (Bottom, 120.0));
        assert_eq!(side(Bottom, 120.0, 100.0), (Top, 120.0));
    }

    #[test]
    fn what_is_in_a_popup_ends_before_the_window_does() {
        assert_eq!(room(452.0), 441.0);
        assert_eq!(room(4.0), 0.0);
    }
}
