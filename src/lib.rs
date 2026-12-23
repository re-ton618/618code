//! 618code: a prototype for driving several coding agents, in the 618
//! style. The agents are simulated. One Rust UI, which `nsh run`,
//! `nsh package` and `cargo run` mount: `nsh.json`'s `"root"` names
//! [`App`].

mod agent;
pub mod app;
mod format;
mod model;
mod plain;
mod shell;
mod simulator;
mod storage;
mod store;
mod theme;
mod ui;

use nsh_core::prelude::*;

/// What the app is called.
pub(crate) const TITLE: &str = "618code";

#[native_module("618code/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app's root: the store (which draws the app in its saved theme), and
/// a window for each the model has. They share the store and nothing else.
#[component]
pub fn App() -> impl IntoElement {
    // Before any scroll view is drawn.
    ui::use_app_scrollbars();
    let store = store::Store::new();
    provide_context(store);
    let windows = store.select(|model| {
        model
            .windows
            .iter()
            .map(|window| window.id)
            .collect::<Vec<_>>()
    });
    each(
        windows,
        |window| *window,
        move |window, _| shell::window(store, window.get_untracked()),
    )
}
