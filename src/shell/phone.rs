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

mod bar;
mod composer;
mod folder;
mod limit;
mod link;
mod list;
pub(super) mod menu;
mod new;
mod newer;
mod over;
mod pair;
mod picture;
mod rows;
mod settings;
pub(super) mod setup;
mod thread;

use std::sync::OnceLock;

use nsh_base::theme;
#[cfg(not(target_os = "android"))]
use nsh_core::element::desktop::window as app_window;
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;

pub(super) use self::bar::is_away;
use super::{Here, here};
use crate::device;
use crate::model::computer::{self, Message as ComputerMessage};
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::thread::Known;
use crate::model::windows::Message as WindowMessage;
use crate::model::{Message, Model, ThreadId, WindowId, select};
use crate::remote::Side;
use crate::store::Store;

/// The bar over a page, its line included; its cells are squares.
pub(super) const BAR_HEIGHT: f32 = 52.0;
/// A row of a list, its line included.
pub(super) const ROW_HEIGHT: f32 = 62.0;
/// The least any other cell has.
pub(super) const CELL_HEIGHT: f32 = 44.0;
/// A page's name; what a row is of, and what is said under that.
pub(super) const NAME_SIZE: f32 = 17.0;
pub(super) const TEXT_SIZE: f32 = 15.0;
pub(super) const SMALL_SIZE: f32 = 13.0;
/// How far what is said is from the edges of its cell.
pub(crate) const PADDING: f32 = 14.0;
/// A bar is as tall however large the system's text is: its own grows no
/// further than this. That of the pages does, and their rows with it.
pub(super) const BAR_TEXT_MOST: f32 = 1.3;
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

/// A page of the app.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    /// A link wants it to know another.
    Link,
    /// It knows no computer yet.
    Pair,
    List,
    /// A thread nothing was said in yet.
    New(ThreadId),
    Thread(ThreadId),
    Settings,
}

fn page(model: &Model, window: WindowId) -> Page {
    if computer::followed(model).is_some() {
        return Page::Link;
    }
    let of = model.computer.as_ref();
    if of.is_some_and(|of| of.paired.is_none()) {
        return Page::Pair;
    }
    match select::focused(model, window) {
        Some(Kind::Settings) => Page::Settings,
        Some(Kind::Thread(id)) => match model.threads.get(&id) {
            Some(thread) if !thread.begun() && thread.known == Known::Whole => Page::New(id),
            Some(_) => Page::Thread(id),
            None => Page::List,
        },
        _ => Page::List,
    }
}

/// What is on the screen, clear of the system's bars and of the keyboard.
pub(super) fn screen(id: WindowId) -> impl IntoElement {
    provide_context(id);
    let here = here();
    let sheet = menu::Sheet::new();
    provide_context(sheet);
    let over = over::Over::new();
    provide_context(over);
    // Where the list was scrolled to: its page is made anew each time.
    let scrolled = stored(0.0f32);
    let shown = here.store.select(move |model| page(model, id));
    // Whatever is open over a page or in it listens after this, and is asked
    // before.
    on_back_press(move || {
        match shown.get_untracked() {
            Page::Link => {
                let no = ComputerMessage::LinkAnswered(false);
                here.dispatch(Message::Computer(no));
            }
            Page::Pair | Page::List => device::leave_screen(),
            Page::New(_) | Page::Thread(_) | Page::Settings => to_list(here),
        }
        true
    });
    // The user looks at it, or not: what is in front is read then.
    let in_front = computed(|| lifecycle() == Lifecycle::Active);
    effect(move || {
        let message = if in_front.get() {
            WindowMessage::Focused(id)
        } else {
            WindowMessage::Blurred(id)
        };
        untracked(|| here.dispatch(Message::Windows(message)));
    });
    // Asked once it is of use: as the first computer is there.
    let paired = computed(move || !matches!(shown.get(), Page::Link | Page::Pair));
    let was_paired = stored(paired.get_untracked());
    effect(move || {
        if paired.get() && !was_paired.replace(paired.get_untracked()) {
            drop(request_notification_permission());
        }
    });
    stay_in_touch(here);
    view()
        .flex_1()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .text_size(px(TEXT_SIZE))
        .child(
            clear(view())
                .flex_1()
                .min_h(px(0.0))
                .child(dynamic(move || {
                    let shown = shown.get();
                    untracked(|| {
                        sheet.close();
                        over.close();
                        match shown {
                            Page::Link => link::page(),
                            Page::Pair => pair::page(),
                            Page::List => list::page(scrolled),
                            Page::New(thread) => new::page(thread),
                            Page::Thread(thread) => thread::page(thread),
                            Page::Settings => settings::page(),
                        }
                        .into_element()
                    })
                })),
        )
        .child(picture::picture())
        .child(over.view())
        .child(sheet.view())
}

/// Has the phone go on in the background, and the line with it, for as long as
/// Settings has it so.
fn stay_in_touch(Here { store, .. }: Here) {
    let at_work = store.stays_in_touch();
    let name = store.select(bar::computers_name);
    effect(move || {
        let stays = at_work.get().map(|count| device::Stays {
            title: match count {
                0 => "Nothing running".to_owned(),
                count => format!("{count} working"),
            },
            text: format!("In touch with {}", name.get()),
        });
        store.keeps_in_touch(stays.is_some());
        device::stay(stays.as_ref());
    });
}

/// `of` over all of the screen.
fn fill<T: Styled>(of: T) -> T {
    of.absolute()
        .top(px(0.0))
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
}

/// `page` clear of the system's bars and of the keyboard.
fn clear(page: View) -> View {
    page.pt(|| safe_area().top)
        .pl(|| safe_area().left)
        .pr(|| safe_area().right)
        .pb(|| px(under()))
}

/// What the system has at the bottom of the screen: its own bar, or the
/// keyboard over that. As that slides, NSH lays out what is over it once and has
/// the system move it along, for `keyboard_duration`: a change of
/// `keyboard_height` is all it takes.
fn under() -> f32 {
    safe_area().bottom.0.max(keyboard_height().0)
}

/// Goes to the list.
pub(super) fn to_list(here: Here) {
    go(here, Kind::Agents);
}

/// Goes from the page that shows to another, and closes it: a thread in which
/// nothing was said or typed goes with it.
fn go(here: Here, to: Kind) {
    let Here { store, window } = here;
    let front = store.peek(|model| select::focused(model, window));
    here.show(to);
    if let Some(front) = front.filter(|front| *front != to && *front != Kind::Agents) {
        let close = WindowMessage::Tabs(window, TabMessage::Close(front));
        here.dispatch(Message::Windows(close));
    }
}
