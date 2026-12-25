//! The windows, and what is in them: their handles, the keyboard, and the
//! panes of the tabs.

use nsh_base::DockArea;
use nsh_base::dock::DockAreaApi;
use nsh_core::element::create_root;
use nsh_core::element::desktop::WindowRef;
use nsh_core::prelude::*;

use super::{Composer, Handles, PANE_LIT, PANES_SETTLE, Pane, Store, Typed};
use crate::model::keybinds::Action;
use crate::model::tabs::{Kind, Message as TabMessage};
use crate::model::windows::Message as WindowMessage;
use crate::model::{self, Message, ThreadId, WindowId, input};
use crate::ui::Popup;

impl Store {
    pub(super) fn handles(&self, window: WindowId) -> Handles {
        let owner = self.owner;
        self.windows.with(|windows| {
            *windows.entry(window).or_insert_with(|| {
                owner.run(|| Handles {
                    dock: component_ref(),
                    search: element_ref(),
                    area: stored(Size::default()),
                    window: stored(None),
                    lit: signal(None),
                    lights: stored(0),
                    keyed: stored(None),
                    has_keyboard: stored(false),
                    typed: stored(None),
                    types: stored(false),
                    searched: stored(None),
                })
            })
        })
    }

    /// The window is open: `opened` reaches it.
    pub(crate) fn opened(&self, window: WindowId, opened: WindowRef) {
        self.handles(window).window.replace(Some(opened));
        // Closed with a pane that filled it, it opens so: its dock area is
        // another one, and there on the next frame.
        let zoomed = self.peek(|model| model.windows.get(window)?.tabs.zoomed());
        if zoomed.is_some() {
            let store = *self;
            request_animation_frame(move |_| {
                if let Some(dock) = store.dock(window).api::<DockAreaApi>() {
                    dock.toggle_zoom(zoomed);
                }
            });
        }
    }

    /// The handle of the window's dock area.
    pub(crate) fn dock(&self, window: WindowId) -> ComponentRef<DockArea> {
        self.handles(window).dock
    }

    /// The handle of the search field of the window's top bar.
    pub(crate) fn search(&self, window: WindowId) -> ElementRef {
        self.handles(window).search
    }

    /// The handle of the body of a tab.
    pub(crate) fn pane(&self, window: WindowId, kind: Kind) -> ElementRef {
        let known = self
            .panes
            .with(|panes| panes.get(&(window, kind)).map(|pane| pane.body));
        if let Some(body) = known {
            return body;
        }
        let (owner, body) = self.owner.run(|| create_root(element_ref));
        self.panes.with(|panes| {
            // Those of tabs that were closed go: every file has its own.
            panes.retain(|&(window, kind), pane| {
                let open = self.peek(|model| {
                    let window = model.windows.get(window);
                    window.is_some_and(|window| window.tabs.is_open(kind))
                });
                if !open {
                    pane.owner.dispose();
                }
                open
            });
            panes.insert((window, kind), Pane { owner, body });
        });
        body
    }

    /// The handle of the thread's composer.
    pub(crate) fn composer(&self, thread: ThreadId) -> Composer {
        let owner = self.owner;
        self.composers.with(|composers| {
            *composers.entry(thread).or_insert_with(|| {
                owner.run(|| Composer {
                    field: element_ref(),
                    written: signal(false),
                    setup: Popup::new(),
                    commanded: stored(false),
                    permissions: signal(false),
                })
            })
        })
    }

    /// The window's workspace was laid out as large as `area`.
    pub(crate) fn laid_out(&self, window: WindowId, area: Size<Points>) {
        self.handles(window).area.replace(area);
    }

    /// How large the window's workspace is.
    pub(crate) fn area(&self, window: WindowId) -> Size<Points> {
        self.handles(window).area.get()
    }

    /// A key of `action` was pressed in the window.
    pub(crate) fn press(&self, window: WindowId, action: Action) {
        let handles = self.handles(window);
        handles.keyed.replace(Some(nsh_core::time::now()));
        let area = handles.area.get();
        self.dispatch(Message::Key {
            window,
            action,
            area,
        });
    }

    /// `pick` was picked from the list a key opened over the window, or the
    /// list was closed.
    pub(crate) fn pick(&self, window: WindowId, pick: Option<input::Pick>) {
        let handles = self.handles(window);
        handles.keyed.replace(Some(nsh_core::time::now()));
        let area = handles.area.get();
        self.dispatch(Message::Picked { pick, area });
    }

    /// The tab whose pane has a bright line in the window.
    pub(crate) fn pane_lit(&self, window: WindowId) -> ReadSignal<Option<Kind>> {
        self.handles(window).lit.read_only()
    }

    pub(super) fn light_pane(&self, window: WindowId, kind: Kind) {
        let Handles { lit, lights, .. } = self.handles(window);
        let light = lights.with(|lights| {
            *lights += 1;
            *lights
        });
        lit.set(Some(kind));
        set_timeout(PANE_LIT, move || {
            if lights.get() == light {
                lit.set(None);
            }
        });
    }

    /// The pointer came over the pane that shows the tab: it gets the
    /// focus, so that the keys work the pane that is pointed at. Not a pane
    /// that a key put under a pointer at rest.
    pub(crate) fn pane_hovered(&self, window: WindowId, kind: Kind) {
        let keyed = self.handles(window).keyed.get();
        let now = nsh_core::time::now();
        if keyed.is_some_and(|at| now.saturating_duration_since(at) < PANES_SETTLE) {
            return;
        }
        self.dispatch(Message::Windows(WindowMessage::Tabs(
            window,
            TabMessage::Focus(kind),
        )));
    }

    /// Follows whether anything in the window has the keyboard: all of it is
    /// in `root`, what hangs over it too.
    pub(crate) fn follow_keyboard(&self, window: WindowId, root: ElementRef) {
        let has = self.handles(window).has_keyboard;
        root.on_focus_in(move || {
            has.replace(true);
        });
        root.on_focus_out(move || {
            has.replace(false);
        });
    }

    /// Whether anything in the window has the keyboard.
    pub(crate) fn has_keyboard(&self, window: WindowId) -> bool {
        self.handles(window).has_keyboard.get()
    }

    /// The field has the keyboard in the window; none where a pane itself
    /// does.
    pub(crate) fn types(&self, window: WindowId, typed: Option<Typed>) {
        let handles = self.handles(window);
        let searched = typed.filter(|typed| typed.tab.is_none());
        handles.types.replace(typed.is_some());
        handles.searched.replace(searched);
        // What was typed in before the search has it back after.
        if searched.is_none() {
            handles.typed.replace(typed);
        }
    }

    /// The field has the keyboard no more.
    pub(crate) fn typed(&self, window: WindowId, typed: Typed) {
        // Another one may have told first that it has it.
        if self.last_typed(window) == Some(typed) {
            self.handles(window).types.replace(false);
        }
    }

    /// Whether a field has the window's keyboard.
    pub(crate) fn is_typed_in(&self, window: WindowId) -> bool {
        self.handles(window).types.get()
    }

    fn last_typed(&self, window: WindowId) -> Option<Typed> {
        let handles = self.handles(window);
        handles.searched.get().or_else(|| handles.typed.get())
    }

    /// The field that has the window's keyboard or had it before a cell or
    /// something over the window took it, where one can type in it: it is in
    /// the tab in front, and no terminal is over that.
    pub(crate) fn field_in_sight(&self, window: WindowId) -> Option<Typed> {
        let typed = self.last_typed(window)?;
        let in_front = self.peek(|model| {
            let is = |tab| model::select::focused(model, window) == Some(tab);
            typed.tab.is_none_or(is) && model::terminals::shown(model, window).is_none()
        });
        (in_front && typed.field.node().is_some()).then_some(typed)
    }

    /// The search is left: the keyboard goes back to where it was before.
    pub(crate) fn leave_search(&self, window: WindowId) {
        self.handles(window).searched.replace(None);
        self.give_back(window);
    }

    /// Something that had the window's keyboard is over: it goes back to where
    /// it was, a field or the pane.
    pub(super) fn give_back(&self, window: WindowId) {
        if let Some(typed) = self.field_in_sight(window) {
            self.give_back_to(window, typed, || true);
            return;
        }
        let front = self.peek(|model| model::select::focused(model, window));
        if let Some(kind) = front {
            self.owner.run(|| self.focus_pane(window, kind));
        }
    }

    /// Gives the field the keyboard on the next frame, if it is still the
    /// last that had it and nothing else has it by then: `is_free` says so.
    /// What had it meanwhile may be gone before that.
    pub(crate) fn give_back_to(
        &self,
        window: WindowId,
        typed: Typed,
        is_free: impl Fn() -> bool + 'static,
    ) {
        let store = *self;
        self.owner.run(|| {
            request_animation_frame(move |_| {
                if is_free() && store.field_in_sight(window) == Some(typed) {
                    let left = typed.left.replace(None);
                    if let (Some(text), Some((was, _))) = (typed.text, &left) {
                        text.set(was.clone());
                    }
                    typed.field.focus();
                    // Some select all that is in them, and the next letter
                    // would take its place.
                    if let Some((_, caret)) = left {
                        typed.field.set_selection(caret, caret);
                    }
                }
            });
        });
    }

    /// Gives the pane that shows the tab the keyboard, on the next frame:
    /// the pane may be made in this one, and the list it was picked from
    /// gives the keyboard back as it closes.
    pub(super) fn focus_pane(&self, window: WindowId, kind: Kind) {
        let store = *self;
        request_animation_frame(move |_| {
            let shown = store.peek(|model| {
                model
                    .windows
                    .get(window)
                    .is_some_and(|window| window.tabs.shows(kind))
            });
            if !shown {
                return;
            }
            // Where the workspace shows one pane at a time, that one.
            if let Some(dock) = store.dock(window).api::<DockAreaApi>() {
                dock.select_panel(kind.panel());
            }
            store.pane(window, kind).focus();
        });
    }

    /// Opens the thread's composer and gives it the keyboard.
    pub(crate) fn focus_composer(&self, thread: ThreadId) {
        let store = *self;
        request_animation_frame(move |_| {
            let Composer { field, written, .. } = store.composer(thread);
            written.set(true);
            field.focus();
        });
    }
}
