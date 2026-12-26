//! The cell of a newer release of the app, there only while there is something
//! to do about one, and its panel: what is new in it, how far it is, and what
//! the user can say to it. The rest is on the About page of Settings.

use nsh_base::theme;
use nsh_core::prelude::*;

use crate::model::updates::{self, Step};
use crate::shell::chat::news_prose;
use crate::shell::parts::{BAR_CELL_WIDTH, BAR_ICON_SIZE};
use crate::shell::{Here, here, release};
use crate::ui::{
    Icon, Popup, ROW_HEIGHT, Tone, bar_popup, chrome_cell, glyph, hint, progress, section_title,
    strip, warning_strip,
};

const POPUP_WIDTH: f32 = 380.0;
/// What is new scrolls from here on.
const NEWS_MOST: f32 = 280.0;
const PADDING_X: f32 = 10.0;
const PADDING_Y: f32 = 8.0;

pub(super) fn cell() -> impl IntoElement {
    let Here { store, .. } = here();
    let there = store.select(|model| updates::told(model).is_some());
    let says = store.select(release::says);
    when(there, move || {
        let popup = Popup::new();
        let trigger = chrome_cell(move || says.get())
            .w(px(BAR_CELL_WIDTH))
            .border_l_1()
            .border_color(move || theme().border)
            .tooltip(dynamic(move || {
                (!popup.is_open()).then(|| hint(move || says.get()))
            }))
            .style_when(
                move || popup.is_open(),
                |s| s.bg(move || theme().background),
            )
            .child(glyph(Icon::Update, BAR_ICON_SIZE, Tone::Accent));
        bar_popup(popup, POPUP_WIDTH, trigger, || panel().into_element())
    })
}

fn panel() -> View {
    let Here { store, .. } = here();
    let border = move || theme().border;
    let of = store.select(|model| updates::told(model).cloned());
    let comes = store.select(|model| matches!(model.updates.step, Step::Coming { .. }));
    let share = store.select(updates::share);
    let answers = store.select(|model| !updates::answers(model).is_empty());
    let says = store.select(release::says);
    let cuts_short = store.select(release::cuts_short);
    view()
        .w_full()
        .child(dynamic(move || {
            let of = of.get()?;
            Some(untracked(|| {
                let news = (!of.news.trim().is_empty()).then(|| {
                    scroll()
                        .w_full()
                        .max_h(px(NEWS_MOST))
                        .border_b_1()
                        .border_color(border)
                        .child(
                            view()
                                .w_full()
                                .px(px(PADDING_X))
                                .py(px(PADDING_Y))
                                .child(news_prose(of.news.clone())),
                        )
                });
                view()
                    .w_full()
                    .child(section_title(format!("Version {}", of.version)))
                    .children(news)
                    .into_element()
            }))
        }))
        .child(when(comes, move || progress(share, computed(|| false))))
        .child(strip(move || says.get()))
        .child(dynamic(move || {
            let says = cuts_short.get()?;
            Some(untracked(|| warning_strip(says).into_element()))
        }))
        .child(when(answers, move || {
            view()
                .w_full()
                .h(px(ROW_HEIGHT))
                .flex_shrink_0()
                .flex_row()
                .border_t_1()
                .border_color(border)
                .child(view().flex_1())
                .child(release::cells())
        }))
}
