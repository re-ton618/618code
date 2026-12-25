//! A panel over the window: in its middle over a backdrop, clear of the
//! window's edges, closed by Escape and by a press outside it.

use nsh_base::{button, dialog, theme};
use nsh_core::prelude::*;

use super::keyboard::back_after_dialog;

/// How far a panel stays from the window's edges; less in a narrow one.
const PANEL_MARGIN: f32 = 32.0;
const NARROW_PANEL_MARGIN: f32 = 8.0;
const NARROW_WINDOW: f32 = 600.0;
/// What the window shows through the backdrop.
const BACKDROP_OPACITY: f32 = 0.6;

/// A panel in the window's middle, over a backdrop. `content` makes it,
/// told how wide it is and how tall it may be: `most` (across, then down)
/// or, once the window is laid out, what that has room for where it is
/// less. Escape and a press outside it `close` it.
pub(crate) fn window_panel(
    label: &'static str,
    close: impl Fn() + Copy + 'static,
    most: (f32, f32),
    content: impl FnOnce(Memo<f32>, Memo<f32>) -> View,
) -> impl IntoElement {
    back_after_dialog();
    // The room the window has, once it is laid out.
    let room = signal((0.0f32, 0.0f32));
    let width = computed(move || {
        let (across, _) = room.get();
        fit(across, across, most.0)
    });
    let height = computed(move || {
        let (across, down) = room.get();
        fit(down, across, most.1)
    });
    let panel = content(width, height);

    dialog()
        .animation(ModalAnimation::Fade)
        .label(label)
        .on_cancel(close)
        .child(
            view()
                .flex_1()
                .w_full()
                .h_full()
                .items_center()
                .justify_center()
                .on_layout(move |frame: &Bounds<Points>| {
                    room.set((frame.size.width.0, frame.size.height.0));
                })
                .child(
                    button()
                        .absolute()
                        .top(px(0.0))
                        .bottom(px(0.0))
                        .left(px(0.0))
                        .right(px(0.0))
                        .bg(move || theme().background.opacity(BACKDROP_OPACITY))
                        .accessibility_label("Close")
                        .on_press(close),
                )
                .child(panel),
        )
}

/// How far a panel stays from the edges of a window this wide.
fn margin(across: f32) -> f32 {
    if across < NARROW_WINDOW {
        NARROW_PANEL_MARGIN
    } else {
        PANEL_MARGIN
    }
}

/// What a panel has of the `room` of a window `across` wide, along one
/// side of it: all but its margins and no more than `most`, which it has
/// while the window is not laid out.
fn fit(room: f32, across: f32, most: f32) -> f32 {
    if room <= 0.0 {
        return most;
    }
    (room - 2.0 * margin(across)).clamp(0.0, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_panel_has_what_the_window_leaves_it_and_no_more_than_its_most() {
        // Not laid out: the most.
        assert_eq!(fit(0.0, 0.0, 920.0), 920.0);
        assert_eq!(fit(1280.0, 1280.0, 920.0), 920.0);
        assert_eq!(fit(900.0, 900.0, 920.0), 836.0);
        // A narrow window's margins are less, down as across.
        assert_eq!(fit(599.0, 599.0, 920.0), 583.0);
        assert_eq!(fit(700.0, 599.0, 720.0), 684.0);
        assert_eq!(fit(700.0, 600.0, 720.0), 636.0);
        // No room for the margins themselves.
        assert_eq!(fit(40.0, 800.0, 720.0), 0.0);
    }
}
