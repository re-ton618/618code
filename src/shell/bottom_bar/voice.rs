//! The cell that tells that the microphone is open where its composer is
//! not in sight: a microphone never listens unseen. Pressed, it shows the
//! thread that is spoken to.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::{ThreadId, voice};
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here};
use crate::theme as tokens;
use crate::ui::{Icon, Tone, chrome_button, hint};

/// A workspace narrower than this shows one pane at a time: NSH's own.
const ONE_PANE: f32 = 600.0;

/// The thread it is open for, where this window does not show that.
pub(super) fn unseen() -> Memo<Option<ThreadId>> {
    let Here { store, window } = here();
    let clock = store.clock();
    store.select(move |model| {
        // How wide the workspace is tells no one of its changes.
        clock.get();
        let narrow = store.area(window).width.0 < ONE_PANE;
        voice::listens_unseen(model, window, narrow)
    })
}

pub(super) fn listens(thread: Memo<Option<ThreadId>>) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    dynamic(move || {
        let thread = thread.get()?;
        let title = store.select(move |model| select::tab_title(model, Kind::Thread(thread)));
        let cell = chrome_button(
            Icon::Microphone,
            BAR_ICON_SIZE,
            "Listening elsewhere",
            Tone::Accent,
            move || here.show(Kind::Thread(thread)),
        );
        let cell = cell
            .w(px(BAR_CELL_WIDTH))
            .bg(tokens::chosen_tint)
            .border_l_1()
            .border_color(move || theme().border)
            .tooltip(hint(move || {
                SharedString::from(format!("The microphone is open for {}", title.get()))
            }));
        Some(cell)
    })
}
