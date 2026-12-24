//! 618code: drives several coding agents at once, in the 618 style, each of
//! them OMP or Pi ([`agents`]). One Rust UI, which `nsh run`, `nsh package`
//! and `cargo run` mount: `nsh.json`'s `"root"` names [`App`].

mod agent;
mod agents;
pub mod app;
mod editors;
mod files;
mod format;
mod git;
mod ledger;
mod model;
mod omp;
mod pi;
mod plain;
mod programs;
mod shell;
mod storage;
mod store;
mod terminals;
#[cfg(test)]
mod testing;
mod theme;
mod ui;

use std::sync::Arc;

use nsh_core::prelude::*;

/// What the app is called.
pub(crate) const TITLE: &str = "618code";

#[native_module("618code/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// The app's root, as the last run left it.
#[component]
pub fn App() -> impl IntoElement {
    let layout = storage::load_layout();
    let epoch = store::Store::epoch();
    let mut model = model::Model::new(
        storage::load_settings(),
        &storage::load_work(),
        epoch,
        layout.as_ref(),
    );
    model.capri.talk = storage::load_talk(epoch);
    root(
        model,
        epoch,
        agents::Reached::installed(),
        Arc::new(editors::Installed),
        Arc::new(terminals::Installed),
        ledger::Places {
            home: std::env::home_dir(),
            data: data_dir(),
        },
    )
}

/// The store, which draws the app in its theme, and a window for each that
/// `model` has. They share the store and nothing else. The app started at
/// `epoch`, in milliseconds of the system's clock.
fn root(
    model: model::Model,
    epoch: agent::Millis,
    reached: agents::Reached,
    editors: Arc<dyn editors::Editors>,
    shells: Arc<dyn terminals::Shells>,
    places: ledger::Places,
) -> impl IntoElement {
    // Before any scroll view is drawn.
    ui::use_app_scrollbars();
    let store = store::Store::new(model, epoch, reached, editors, shells, places);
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
