//! What hangs over a cell of the bottom bar or of a composer: a `popover`
//! panel with one line around it, its bottom on the bar's own.

use nsh_base::{PopoverElement, PopoverEvent, popover, theme};
use nsh_core::prelude::*;

/// Clears the bar's line over the trigger.
const OFFSET: f32 = 1.0;
/// The room a tall popup leaves at the top of the window; past that its
/// content is to scroll.
const MARGIN: f32 = 8.0;

/// Whether a [`bar_popup`] is up, for its trigger to show and for what is
/// in it to close it.
#[derive(Clone, Copy)]
pub(crate) struct Popup(Signal<bool>);

impl Popup {
    /// One that is not up yet.
    pub(crate) fn new() -> Self {
        Self(signal(false))
    }

    pub(crate) fn is_open(self) -> bool {
        self.0.get()
    }

    pub(crate) fn open(self) {
        self.0.set(true);
    }

    pub(crate) fn close(self) {
        self.0.set(false);
    }
}

/// A popup `width` wide that opens upward from `trigger`, a cell of the
/// bar, their left edges in line. `content` makes what is in it each
/// time it opens. A press outside, Escape and the trigger close it.
pub(crate) fn bar_popup(
    popup: Popup,
    width: f32,
    trigger: impl IntoElement,
    content: impl Fn() -> AnyElement + 'static,
) -> PopoverElement {
    panel(popup, width, Placement::Top, content).trigger(trigger)
}

/// The same at the `placement` side of `anchor`, for a cell whose press does
/// something else: what opens it is [`Popup::open`].
pub(crate) fn anchored_popup(
    popup: Popup,
    width: f32,
    placement: Placement,
    anchor: ElementRef,
    content: impl Fn() -> AnyElement + 'static,
) -> PopoverElement {
    panel(popup, width, placement, content).anchor(anchor)
}

fn panel(
    popup: Popup,
    width: f32,
    placement: Placement,
    content: impl Fn() -> AnyElement + 'static,
) -> PopoverElement {
    popover()
        .open(move || Some(popup.0.get()))
        .on_open_change(move |event: &PopoverEvent| {
            if let PopoverEvent::OpenChange(open, _) = event {
                popup.0.set(*open);
            }
        })
        .placement(placement)
        .align(Align::Start)
        .offset(px(OFFSET))
        .margin(px(MARGIN))
        .popup_style(move |s| {
            s.w(px(width))
                .bg(move || theme().popover)
                .border_1()
                .border_color(move || theme().border)
        })
        .child(dynamic(move || untracked(&content)))
}
