//! A picture of an answer over all of the screen: as large as that has room
//! for, larger between two fingers or by two taps. Back closes it.

use std::cell::Cell;
use std::time::{Duration, Instant};

use nsh_base::theme;
use nsh_core::ResizeMode;
use nsh_core::prelude::*;

use super::bar::{bar, icon_cell, title};
use super::under;
use crate::model::Message;
use crate::model::pictures::{self, Large, Message as PictureMessage};
use crate::shell::{Here, here};
use crate::ui::Icon;

/// How much larger than the screen two fingers make it, and two taps.
const MOST: f32 = 8.0;
const TAPPED: f32 = 3.0;
/// Two taps this near one another are one press.
const TAPS_WITHIN: Duration = Duration::from_millis(300);

/// The picture that is open, if one is.
pub(super) fn picture() -> impl IntoElement {
    let Here { store, window } = here();
    let large = store.select(move |model| pictures::large(model, window));
    dynamic(move || {
        let large = large.get()?;
        Some(untracked(|| shown(&large)))
    })
}

fn shown(of: &Large) -> View {
    let Here { store, .. } = here();
    let close = move || store.dispatch(Message::Pictures(PictureMessage::Closed));
    on_back_press(move || {
        close();
        true
    });
    // The room there is under the bar.
    let room = signal((0.0f32, 0.0f32));
    let own = (of.width as f32, of.height as f32);
    let scale = computed(move || {
        let (across, down) = room.get();
        (across / own.0).min(down / own.1)
    });
    let reach = element_ref();
    let is_large = stored(false);
    let tapped = Cell::new(None::<Instant>);
    let tap = move |at: &PressEvent| {
        let now = nsh_core::time::now();
        let before = tapped.replace(Some(now));
        if before.is_none_or(|before| now.saturating_duration_since(before) > TAPS_WITHIN) {
            return;
        }
        tapped.set(None);
        let to = if is_large.get() { 1.0 } else { TAPPED };
        reach.zoom_to(to, Some(at.position), true);
    };
    // As wide as the room, or a tall one would be at its left.
    let image = view().w_full().items_center().on_press(tap).child(
        image(of.file.clone())
            .label(of.says.clone())
            .w(move || px(own.0 * scale.get()))
            .h(move || px(own.1 * scale.get()))
            .object_fit(ResizeMode::Contain),
    );
    view()
        .absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .bg(move || theme().background)
        .pt(|| safe_area().top)
        .pl(|| safe_area().left)
        .pr(|| safe_area().right)
        .pb(|| px(under()))
        .child(
            bar()
                .child(title(of.says.clone()))
                .child(icon_cell(Icon::Close, "Close", close)),
        )
        .child(
            scroll()
                .element_ref(&reach)
                .zoom_range(1.0, MOST)
                .center_content(true)
                .on_scroll(move |event: &ScrollEvent| {
                    is_large.replace(event.zoom_scale > 1.01);
                })
                .on_layout(move |frame: &Bounds<Points>| {
                    room.set((frame.size.width.0, frame.size.height.0));
                })
                .flex_1()
                .min_h(px(0.0))
                .child(image),
        )
}
