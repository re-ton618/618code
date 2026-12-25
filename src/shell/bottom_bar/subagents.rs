//! The agents that the current thread's own handed work to: how many there
//! are, and how many of them work. Pressed, the list of them, each of which
//! opens in a tab of its own. The cell is there only while there are some.

use nsh_base::theme;
use nsh_core::prelude::*;

use super::Side;
use super::current_thread::row;
use crate::model::tabs::Kind;
use crate::model::{ThreadId, subagents};
use crate::shell::parts::{BAR_ICON_SIZE, INFO_WIDTH, info};
use crate::shell::{Here, here};
use crate::ui::{
    Icon, Popup, SECTION_TITLE_HEIGHT, Tone, bar_popup, chrome_cell, glyph, hint, section_title,
};

/// An icon and a number, the cell's edge included.
const ICON_WIDTH: f32 = 50.0;
const ICON_GAP: f32 = 6.0;
const COUNT_SIZE: f32 = 11.0;
const POPUP_WIDTH: f32 = 340.0;
/// What the list may take of a tall window; it scrolls past that, and where
/// the popup has less room.
const MAX_HEIGHT: f32 = 400.0;

/// How wide the cell is, in words or not.
pub(super) const fn width(spoken: bool) -> f32 {
    if spoken { INFO_WIDTH } else { ICON_WIDTH }
}

/// The cell: how many `handed` tells of, and how many
/// of those work.
pub(super) fn subagents(
    side: Side,
    current: Memo<Option<ThreadId>>,
    handed: Memo<(usize, usize)>,
    spoken: Memo<bool>,
) -> impl IntoElement {
    let says = computed(move || {
        let (count, work) = handed.get();
        let over = match count {
            1 => "1 subagent".into(),
            count => SharedString::from(format!("{count} subagents")),
        };
        let under = match work {
            0 => "none running".into(),
            work => SharedString::from(format!("{work} running")),
        };
        (over, under)
    });
    dynamic(move || {
        let spoken = spoken.get();
        untracked(|| {
            let popup = Popup::new();
            let cell = side
                .edge(chrome_cell("Subagents"))
                .w(px(width(spoken)))
                .style_when(
                    move || popup.is_open(),
                    |s| s.bg(move || theme().background),
                );
            let cell = if spoken {
                info(cell.flex_col().items_stretch(), says)
            } else {
                cell.gap(px(ICON_GAP))
                    .tooltip(hint(move || {
                        says.with(|(over, under)| {
                            SharedString::from(format!("{over} \u{b7} {under}"))
                        })
                    }))
                    .child(glyph(Icon::Subagents, BAR_ICON_SIZE, Tone::Quiet))
                    .child(
                        text(move || SharedString::from(handed.get().0.to_string()))
                            .text_size(px(COUNT_SIZE))
                            .tabular_nums()
                            .text_color(move || {
                                if handed.get().1 > 0 {
                                    theme().foreground
                                } else {
                                    theme().muted_foreground
                                }
                            }),
                    )
            };
            bar_popup(popup, POPUP_WIDTH, cell, move || {
                list(popup, current).into_element()
            })
            .into_element()
        })
    })
}

/// Those that work first. The one whose tab is in front is the chosen one.
fn list(popup: Popup, current: Memo<Option<ThreadId>>) -> impl IntoElement {
    let here = here();
    let Here { store, .. } = here;
    let focused = here.focused();
    let all = store.select(move |model| {
        let current = current.get();
        current.map_or_else(Vec::new, |thread| subagents::of(model, thread))
    });
    let most = move || px(MAX_HEIGHT.min(popup.room() - SECTION_TITLE_HEIGHT));
    view()
        .w_full()
        .child(section_title("Subagents"))
        .child(scroll().w_full().max_h(most).child(each(
            all,
            |id| *id,
            move |id, _| {
                let id = id.get_untracked();
                let task = store.select(move |model| subagents::task_line(model, id));
                let chosen = move || focused.get() == Some(Kind::Thread(id));
                row(popup, id, chosen, move || task.get())
            },
        )))
}
