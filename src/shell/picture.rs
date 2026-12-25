//! A picture of an answer, large over the window: as large as it is or as the
//! window has room for, under a bar with what it shows and the ways to its
//! file. Escape and a press outside close it.
//!
//! ```text
//! ┌───────────────────────────┬───────────┬───────────┐
//! │ The sign-in page          │ Copy path │ Open file │  36
//! ├───────────────────────────┴───────────┴───────────┤
//! │                                                   │
//! └───────────────────────────────────────────────────┘
//! ```

use nsh_base::theme;
use nsh_core::ResizeMode;
use nsh_core::prelude::*;

use super::chat::copy_path_cell;
use super::{Here, here};
use crate::model::Message;
use crate::model::pictures::{self, Large, Message as PictureMessage};
use crate::pictures::is_called_one;
use crate::theme::CHROME_BORDER_WIDTH;
use crate::ui::{ROW_HEIGHT, caption, hint, window_panel};

/// What the bar needs, however small the picture is.
const LEAST_WIDTH: f32 = 360.0;
const BAR_HEIGHT: f32 = ROW_HEIGHT + CHROME_BORDER_WIDTH;
const EDGES: f32 = 2.0 * CHROME_BORDER_WIDTH;
const PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;

/// The panel, while the model has a picture open over this window.
pub(super) fn picture() -> impl IntoElement {
    let Here { store, window } = here();
    let large = store.select(move |model| pictures::large(model, window));
    dynamic(move || {
        let large = large.get()?;
        Some(untracked(|| panel(large).into_element()))
    })
}

fn panel(of: Large) -> impl IntoElement {
    let Here { store, .. } = here();
    let close = move || store.dispatch(Message::Pictures(PictureMessage::Closed));
    let own = (of.width as f32, of.height as f32);
    let most = (own.0.max(LEAST_WIDTH) + EDGES, own.1 + BAR_HEIGHT + EDGES);
    window_panel("Picture", close, most, move |width, height| {
        let scale = computed(move || {
            let across = (width.get() - EDGES) / own.0;
            let down = (height.get() - EDGES - BAR_HEIGHT) / own.1;
            across.min(down).clamp(0.0, 1.0)
        });
        let across = move || (own.0 * scale.get()).max(LEAST_WIDTH) + EDGES;
        view()
            .w(move || px(across().min(width.get())))
            .bg(move || theme().background)
            .border_1()
            .border_color(move || theme().border)
            .child(bar(&of))
            .child(
                view().w_full().items_center().child(
                    image(of.file.clone())
                        .label(of.says.clone())
                        .w(move || px(own.0 * scale.get()))
                        .h(move || px(own.1 * scale.get()))
                        .object_fit(ResizeMode::Contain),
                ),
            )
    })
}

fn bar(of: &Large) -> View {
    let (file, path) = (of.named.clone(), of.named.clone());
    // The system goes by the name of a file: by any other it could be run.
    let opens = is_called_one(&file);
    let open = move || {
        let opened = open_path(file.to_string());
        spawn(async move {
            if let Err(error) = opened.await {
                log::warn!("618code: a picture is not opened: {error}");
            }
        });
    };
    view()
        .w_full()
        .h(px(BAR_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .bg(move || theme().card)
        .border_b_1()
        .border_color(move || theme().border)
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .h_full()
                .justify_center()
                .px(px(PADDING))
                .tooltip(hint(of.says.clone()))
                .child(caption(of.says.clone(), TEXT_SIZE).text_color(move || theme().foreground)),
        )
        .child(copy_path_cell(move || path.to_string()))
        .when(opens, |bar| {
            bar.child(super::chat::bar_text_cell("Open file", open))
        })
}
