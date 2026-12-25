//! The app on the screen of a phone: one page at a time, laid out for a finger.
//! What shows is the tab in front of the main window, as the model has it
//! ([`crate::model::tabs`]), so whatever shows a tab shows a page here: the list
//! of threads, which every way back ends at, a thread, the settings.
//!
//! The 618 style holds: everything is a block, a line has one owner, nothing
//! floats. On a phone, also:
//!
//! - A finger presses it: a bar's cell is [`BAR_HEIGHT`] tall and wide, a row
//!   [`ROW_HEIGHT`], any other cell [`CELL_HEIGHT`] at least.
//! - One column. Nothing is beside what it opens.
//! - Nothing is told by pointing at it: there is no hover.
//! - What is pressed most is at the bottom, where the thumb is.
//!
//! A computer draws it too, to try it at the desk: `CODE618_LAYOUT=phone` has
//! the computer's own app in it, `CODE618_PHONE=1` the phone's
//! ([`crate::remote::Side`]).

use std::sync::OnceLock;

use nsh_base::theme;
#[cfg(not(target_os = "android"))]
use nsh_core::element::desktop::window as app_window;
use nsh_core::prelude::*;

use super::{TEXT_SIZE, chat, here, settings, sidebar};
use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::{WindowId, windows};
use crate::remote::Side;
use crate::store::Store;
use crate::ui::accent_button;

/// The bar over a page, its line included; its cells are squares.
pub(super) const BAR_HEIGHT: f32 = 52.0;
/// A row of a list, its line included.
#[allow(dead_code)] // Not all of the phone's app is joined yet.
pub(super) const ROW_HEIGHT: f32 = 62.0;
/// The least any other cell has.
#[allow(dead_code)] // Not all of the phone's app is joined yet.
pub(super) const CELL_HEIGHT: f32 = 44.0;
/// The size it is tried at on a computer: that of a Galaxy S Ultra, in points.
#[cfg(not(target_os = "android"))]
const SCREEN: (f32, f32) = (412.0, 915.0);

/// Has a computer draw it.
const LAYOUT: &str = "CODE618_LAYOUT";

#[cfg(test)]
thread_local! {
    /// Each app of the tests is on a thread of its own.
    static DRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Has the test's app on this thread be drawn so.
#[cfg(test)]
pub(crate) fn draw_here() {
    DRAWN.set(true);
}

/// Whether the app is drawn so.
pub(crate) fn is_drawn() -> bool {
    #[cfg(test)]
    if DRAWN.get() {
        return true;
    }
    static IS: OnceLock<bool> = OnceLock::new();
    *IS.get_or_init(|| {
        let asked = std::env::var(LAYOUT).is_ok_and(|layout| layout == "phone");
        asked || Side::of_this_app() == Side::Phone
    })
}

/// A size of what both draw.
pub(crate) fn size(at_desk: f32, on_phone: f32) -> f32 {
    if is_drawn() { on_phone } else { at_desk }
}

/// The app on a phone: all of the screen or, tried on a computer, a window as
/// large as one.
pub(crate) fn app(_store: Store) -> impl IntoElement {
    #[cfg(target_os = "android")]
    let app = screen(WindowId::MAIN);
    #[cfg(not(target_os = "android"))]
    let app = app_window()
        .id("phone")
        .title(crate::TITLE)
        .default_size(nsh_core::prelude::size(px(SCREEN.0), px(SCREEN.1)))
        .content(|| screen(WindowId::MAIN));
    app
}

/// What is on the screen, clear of the system's bars.
pub(super) fn screen(id: WindowId) -> impl IntoElement {
    provide_context(id);
    let here = here();
    let front = here
        .store
        .select(move |model| select::focused(model, id).unwrap_or(Kind::Agents));
    view()
        .flex_1()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .text_size(px(TEXT_SIZE))
        .p_safe_area()
        .child(dynamic(move || {
            let front = front.get();
            untracked(|| match front {
                Kind::Thread(thread) => page(chat::chat(thread)).into_element(),
                Kind::Settings => page(settings::settings()).into_element(),
                _ => sidebar::sidebar().into_element(),
            })
        }))
}

fn page(what: impl IntoElement) -> View {
    let here = here();
    let back = move || {
        let to_list = windows::Message::Show(here.window, Kind::Agents);
        here.dispatch(crate::model::Message::Windows(to_list));
    };
    view()
        .flex_1()
        .min_h(px(0.0))
        .child(accent_button("Back", back).h(px(BAR_HEIGHT)))
        .child(what)
}
