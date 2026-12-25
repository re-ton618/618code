//! The Settings tab: the column of categories and the page of the chosen
//! one, each page in its own module. In a narrow pane the column lies down
//! over the page.

mod about;
mod appearance;
mod background;
mod bar;
mod capri;
mod keybinds;
mod layout;
pub(super) mod notifications;
pub(super) mod phone;
mod picker;
mod profiles;
mod skills;
mod subagents;
mod voice;

use nsh_base::{ButtonElement, button, theme};
use nsh_core::prelude::*;

use super::{Here, here};
use crate::model::Message;
use crate::model::chrome::{self, Category, Message as ChromeMessage};
use crate::theme::{self as tokens, CHROME_BORDER_WIDTH};
use crate::ui::pressable;

/// The category list, its right edge included: as wide as a tab, so its
/// edge runs on from the first tab's.
const CATEGORY_COLUMN_WIDTH: f32 = 160.0;
const CATEGORY_ROW_HEIGHT: f32 = 36.0 + CHROME_BORDER_WIDTH;
const CATEGORY_PADDING: f32 = 12.0;
const CATEGORY_TEXT_SIZE: f32 = 11.0;
/// From this width on the page has room beside the column.
const COLUMN_FROM: f32 = 520.0;
/// How many categories lie beside one another over the page.
const LYING: usize = 3;

// Shared by the pages.
const CELL_PADDING: f32 = 10.0;
const TEXT_SIZE: f32 = 11.0;

/// A strip with the line under it that a block of a page owns.
fn lined(strip: View) -> View {
    strip.border_b_1().border_color(move || theme().border)
}

/// The categories, and the chosen one's page, a column of sections that
/// scrolls on its own. Every block of a page owns the line under it.
pub(super) fn settings() -> impl IntoElement {
    let Here { store, .. } = here();
    let category = store.select(chrome::category);
    let width = signal(COLUMN_FROM);
    let beside = computed(move || width.get() >= COLUMN_FROM);
    let page = view()
        .flex_1()
        .min_w(px(0.0))
        .min_h(px(0.0))
        .child(dynamic(move || {
            let category = category.get();
            let page = untracked(|| match category {
                Category::Appearance => appearance::page(),
                Category::Layout => layout::page(),
                Category::Profiles => profiles::page(),
                Category::Subagents => subagents::page(),
                Category::Voice => voice::page(),
                Category::Capri => capri::page(),
                Category::Keybinds => keybinds::page(),
                Category::About => about::page(),
                Category::Background => background::page(),
                Category::Notifications => notifications::page(),
                Category::Skills => skills::page(),
                Category::Phone => phone::page(),
            });
            scroll().flex_1().min_h(px(0.0)).child(page).into_element()
        }));
    view()
        .flex_1()
        .min_h(px(0.0))
        .style_when(beside, |s| s.flex_row())
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(when(beside, column).otherwise(lying))
        .child(page)
}

/// The column of categories on `card`, with its right edge where it meets
/// the page; it scrolls when there are more than it can show.
fn column() -> View {
    categories()
        .w(px(CATEGORY_COLUMN_WIDTH))
        .h_full()
        .border_r_1()
        .border_color(move || theme().border)
        .child(
            scroll()
                .flex_1()
                .min_h(px(0.0))
                .child(view().w_full().child(each(
                    here().store.select(chrome::categories),
                    |of| of.label(),
                    |of, _| category(of.get_untracked()).w_full(),
                ))),
        )
}

/// The categories a few to a line, where a column would take the page's
/// room.
fn lying() -> View {
    let all = here().store.select(chrome::categories);
    let line = |line: &[Category]| {
        view()
            .w_full()
            .flex_row()
            .children(line.iter().enumerate().map(|(at, of)| {
                let edge = if at == 0 { 0.0 } else { CHROME_BORDER_WIDTH };
                category(*of).flex_1().min_w(px(0.0)).border_l(px(edge))
            }))
    };
    categories().w_full().child(dynamic(move || {
        let all = all.get();
        untracked(|| {
            view()
                .w_full()
                .children(all.chunks(LYING).map(line))
                .into_element()
        })
    }))
}

fn categories() -> View {
    view()
        .flex_shrink_0()
        .bg(move || theme().card)
        .role(AccessibilityRole::Tablist)
        .label("Settings categories")
}

/// A category: `background` on hover as the bars' cells are; chosen, the
/// accent on a tint of it.
fn category(of: Category) -> ButtonElement {
    let Here { store, .. } = here();
    let chosen = store.select(move |model| chrome::category(model) == of);
    let cell = button()
        .group()
        .h(px(CATEGORY_ROW_HEIGHT))
        .flex_shrink_0()
        .flex_row()
        .items_center()
        .px(px(CATEGORY_PADDING))
        .border_b_1()
        .border_color(move || theme().border)
        .style_when(chosen, |s| s.bg(tokens::chosen_tint));
    pressable!(cell, background)
        .selected(chosen)
        .accessibility_label(of.label())
        .on_press(move || store.dispatch(Message::Chrome(ChromeMessage::CategoryPressed(of))))
        .child(
            text(of.label())
                .text_size(px(CATEGORY_TEXT_SIZE))
                .number_of_lines(1)
                .text_color(move || {
                    if chosen.get() {
                        theme().primary
                    } else {
                        theme().muted_foreground
                    }
                })
                .group_hover(move |s| {
                    s.text_color(move || {
                        if chosen.get() {
                            theme().primary
                        } else {
                            theme().foreground
                        }
                    })
                }),
        )
}
