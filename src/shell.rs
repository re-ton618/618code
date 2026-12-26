//! What is in a window: the bars over and under the workspace, and beside
//! it the thread sidebar and, at the right, the one of the folder. Every
//! window is the same, but that an extra one opens without them.
//!
//! ```text
//! ┌──────┬───┬──────────────┬──────────────────────────┬───┬───┬───┐
//! │ File │ ☰ │ New thread   │      Search threads      │ ▤ │ ⚙ │ × │  40  top_bar
//! └──────┴───┴──────────────┴──────────────────────────┴───┴───┴───┘
//!   8
//! ┌─────────────┐ ┌──────────────┬──────────┬───┬────┐ ┌───────────┐
//! │ harbor      │ │ ■ Fix login  │ Agents   │ + │    │ │ Files│Git │  32  workspace
//! │ ■ Fix login │ ├──────────────┴──────────┴───┴────┤ ├───────────┤
//! │ ! Rate lim… │8│ chat, settings, agents, a file … │8│ > src     │
//! │   sidebar   │ │                                  │ │  folder   │
//! └─────────────┘ └──────────────────────────────────┘ └───────────┘
//!   8
//! ┌───────┬───────────┬────────┬────┬───┬────┬───┬─────────┬────────┐
//! │ 3 run │ Fix login │ harbor │ <> │ ⌄ │ >_ │ ▶ │ Editing │ 23% 7d │  40  bottom_bar
//! └───────┴───────────┴────────┴────┴───┴────┴───┴─────────┴────────┘
//! ```
//!
//! A terminal shows in a panel over all of it, while it is asked for
//! ([`terminals`]). Under the top bar a strip says that what changes cannot be
//! kept, while that is so ([`unkept`]).
//!
//! A view is a function that finds the store and its window by [`here`] and
//! reads what it shows through selects.

mod add_tab_menu;
mod agent_models;
mod agents;
mod beat;
mod bottom_bar;
mod capri;
mod chat;
mod file;
mod folder;
mod keys;
mod leaving;
mod limits;
mod model_list;
mod open_tab;
mod parts;
pub(crate) mod phone;
mod picture;
mod release;
mod run_command;
mod settings;
mod sidebar;
mod snooze;
mod stuck;
mod tab_strip;
mod terminals;
#[cfg(test)]
mod tests;
mod thread_menu;
mod top_bar;
mod tray;
mod unkept;
mod usage;
#[cfg(not(target_os = "macos"))]
mod window_frame;
mod workspace;

pub(crate) use beat::Beat;
pub(crate) use stuck::stuck;
pub(crate) use tray::tray;

use nsh_base::{ResizablePanelElement, h_resizable, resizable_panel, theme};
use nsh_core::desktop::{WindowAttributes, WindowFrameStyle};
use nsh_core::element::desktop::{current_window, window as app_window};
use nsh_core::prelude::*;

use crate::TITLE;
use crate::model::background::Message as BackgroundMessage;
use crate::model::select;
use crate::model::tabs::Kind;
use crate::model::windows::{Message as WindowMessage, Region, Sidebar};
use crate::model::{Message, ThreadId, WindowId};
use crate::store::{Store, store};

/// The main window's size on the first launch; an extra window's.
pub(crate) const DEFAULT_SIZE: (i32, i32) = (1280, 800);
const EXTRA_SIZE: (f32, f32) = (900.0, 680.0);
/// Small enough for a half of a screen under a tiling window manager.
const MIN_SIZE: (f32, f32) = (560.0, 360.0);

/// The window's padding, and the room between regions: the bars, the
/// sidebar and the workspace's tab groups.
const WINDOW_PADDING: f32 = 8.0;
pub(crate) const REGION_GAP: f32 = 8.0;
/// The default text of the app.
const TEXT_SIZE: f32 = 11.0;
/// A window under this begins without the sidebar.
const NARROW_WINDOW: f32 = 760.0;

/// Where a view is: the store, and the window it is drawn in.
#[derive(Clone, Copy)]
pub(crate) struct Here {
    pub(crate) store: Store,
    pub(crate) window: WindowId,
}

/// Where the view is that is being made. Call it in the view's body, and
/// keep what it returns for the closures.
pub(crate) fn here() -> Here {
    Here {
        store: store(),
        window: use_context().expect("every window tells its views which it is"),
    }
}

impl Here {
    pub(crate) fn dispatch(self, message: Message) {
        self.store.dispatch(message);
    }

    /// Shows a tab where it is open, or opens it here.
    pub(crate) fn show(self, kind: Kind) {
        self.dispatch(Message::Windows(WindowMessage::Show(self.window, kind)));
    }

    /// Shows a tab in a pane of its own here, on that side of the focused
    /// one.
    pub(crate) fn open_aside(self, kind: Kind, side: Placement) {
        self.dispatch(Message::Windows(WindowMessage::OpenAside {
            window: self.window,
            kind,
            side,
            area: self.store.area(self.window),
        }));
    }

    /// The tab in front in this window.
    pub(crate) fn focused(self) -> Memo<Option<Kind>> {
        self.store
            .select(move |model| select::focused(model, self.window))
    }

    /// The thread this window's bottom bar speaks of.
    pub(crate) fn current(self) -> Memo<Option<ThreadId>> {
        self.store
            .select(move |model| select::current(model, self.window))
    }
}

/// The window of `id`. As the main one is closed the model says what becomes
/// of the app; another gives its tabs back.
pub(crate) fn window(store: Store, id: WindowId) -> impl IntoElement {
    let title = store.select(move |model| match select::focused(model, id) {
        Some(kind) if !id.is_main() => format!("{} \u{b7} {TITLE}", select::tab_title(model, kind)),
        _ => TITLE.to_owned(),
    });
    let (width, height) = if id.is_main() {
        (DEFAULT_SIZE.0 as f32, DEFAULT_SIZE.1 as f32)
    } else {
        EXTRA_SIZE
    };
    let mut attributes = WindowAttributes::default();
    #[cfg(target_os = "macos")]
    {
        attributes.title_bar = Some(top_bar::traffic_lights_title_bar());
    }
    #[cfg(not(target_os = "macos"))]
    {
        attributes.frame = Some(WindowFrameStyle::None);
    }
    attributes.close_on_press = Some(!id.is_main());
    let least = phone::size(MIN_SIZE.0, 0.0);
    attributes.min_size = Some(Some(size(px(least), px(MIN_SIZE.1))));

    app_window()
        .id(id.name())
        .title(move || title.get())
        .default_size(size(px(width), px(height)))
        // Opens where, as large as and in the mode (maximized or not) it
        // was left; the default size only the first time.
        .restore_bounds(true)
        .attributes(attributes)
        .on_close_press(move |_| {
            if id.is_main() {
                store.dispatch(Message::Background(BackgroundMessage::Closing));
            }
        })
        .on_open_change(move |change| {
            if !change.open && !id.is_main() {
                store.closed(id);
            }
        })
        .content(move || {
            if phone::is_drawn() {
                phone::screen(id).into_element()
            } else {
                root(id).into_element()
            }
        })
}

/// A window's content, over the edges that resize the frameless window.
fn root(id: WindowId) -> impl IntoElement {
    provide_context(id);
    let store = store();
    let window = current_window();
    store.opened(id, window.clone());
    let focused = computed(move || window.state().is_some_and(|state| state.focused));
    effect(move || {
        let message = if focused.get() {
            WindowMessage::Focused(id)
        } else {
            WindowMessage::Blurred(id)
        };
        untracked(|| store.dispatch(Message::Windows(message)));
    });
    keys::bind(here());

    let width = signal(DEFAULT_SIZE.0 as f32);
    let all = element_ref();
    store.follow_keyboard(id, all);
    let root = view()
        .element_ref(&all)
        .flex_1()
        .bg(move || theme().background)
        .text_color(move || theme().foreground)
        .text_size(px(TEXT_SIZE))
        .on_layout(move |frame: &Bounds<Points>| width.set(frame.size.width.0))
        .child(
            view()
                .flex_1()
                .p(px(WINDOW_PADDING))
                .gap(px(REGION_GAP))
                .child(top_bar::top_bar())
                .child(unkept::unkept())
                .child(middle(width))
                .child(bottom_bar::bottom_bar()),
        )
        .child(workspace::outlines())
        .child(terminals::panel());
    #[cfg(not(target_os = "macos"))]
    let root = root.child(window_frame::resize_edges());
    root.child(open_tab::open_tab())
        .child(picture::picture())
        .child(leaving::leaving())
        .child(snooze::picker())
}

/// The workspace between the sidebars that are shown. A drag in the gap
/// between two moves what each takes, as in the gaps of the workspace; a
/// sidebar keeps its share of a window (`width` wide) that is resized
/// ([`Sidebar::width`]). A narrow window begins without them, and has room
/// for one.
fn middle(width: Signal<f32>) -> impl IntoElement {
    let Here { store, window } = here();
    // The window's own width: what is shown in it does not change it.
    let narrow = computed(move || width.get() < NARROW_WINDOW);
    effect(move || {
        let message = WindowMessage::SidebarsNarrowed(window, narrow.get());
        untracked(|| store.dispatch(Message::Windows(message)));
    });

    h_resizable()
        .handle_accessibility_label("Resize the sidebar")
        .child(beside(Region::Threads, width, || {
            sidebar::sidebar().into_element()
        }))
        .child(resizable_panel().child(workspace::workspace()))
        .child(beside(Region::Folder, width, || {
            folder::folder().into_element()
        }))
        .flex_1()
        .min_h(px(0.0))
        // As wide as the bars and the margins, not as the bars alone.
        .w(auto())
        // Every region in it keeps half the gap clear around it: at the
        // outside that half is taken back, so they end where the bars do.
        .m(px(-REGION_GAP / 2.0))
}

/// A sidebar, in a window `width` wide: a region like the tab groups, made
/// as it is shown, so that a window that has none pays nothing.
fn beside(region: Region, width: Signal<f32>, what: fn() -> AnyElement) -> ResizablePanelElement {
    let Here { store, window } = here();
    let shown = store.select(move |model| select::shows_sidebar(model, window, region));
    let sidebar = store.select(move |model| {
        let window = model.windows.get(window);
        window.map(|of| *of.sidebar(region))
    });
    let part = move || sidebar.get().map(|sidebar| px(sidebar.width(width.get())));
    resizable_panel()
        .size(part)
        .min_size(move || px(Sidebar::range(width.get()).0))
        .max_size(move || Some(px(Sidebar::range(width.get()).1)))
        .fixed(true)
        .visible(shown)
        .on_resize(move |size: &Points| {
            store.dispatch(Message::Windows(WindowMessage::SidebarSized {
                window,
                region,
                width: size.0,
                of: width.get_untracked(),
            }));
        })
        .child(when(shown, move || {
            view()
                .flex_1()
                .m(px(REGION_GAP / 2.0))
                .min_h(px(0.0))
                .bg(move || theme().background)
                .border_1()
                .border_color(move || theme().border)
                .child(what())
        }))
}
