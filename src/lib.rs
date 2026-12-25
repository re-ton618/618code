//! 618code: drives several coding agents at once, in the 618 style, each of
//! them OMP or Pi ([`agents`]). One Rust UI, which `nsh run`, `nsh package`
//! and `cargo run` mount: `nsh.json`'s `"root"` names [`App`].

mod agent;
mod agents;
pub mod app;
mod awake;
mod editors;
mod files;
mod format;
mod git;
mod instance;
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

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;

/// What the app is called.
pub(crate) const TITLE: &str = "618code";

#[native_module("618code/native")]
fn native(registry: &mut Registry) {
    registry.register::<App>();
}

/// What the app has of the computer it runs on; the tests have stand-ins.
pub(crate) struct Computer {
    pub(crate) editors: Arc<dyn editors::Editors>,
    pub(crate) shells: Arc<dyn terminals::Shells>,
    pub(crate) awake: Arc<dyn awake::Awake>,
    /// Where the agents keep what they used.
    pub(crate) places: ledger::Places,
}

/// The app's root, as the last run left it. Where one runs on the same data
/// already, that one opens its window and this one ends.
#[component]
pub fn App() -> impl IntoElement {
    // Before anything is read: what the one before it keeps last is there
    // once that is gone.
    let claim = match data_dir() {
        Some(data) => {
            let claim = instance::claim(&data);
            if awake::CAN && matches!(claim, instance::Claim::Ours(_)) {
                omp::power::leave_to_app(&data);
            }
            claim
        }
        None => instance::Claim::Ours(tokio::sync::mpsc::unbounded_channel().1),
    };
    let calls = match claim {
        instance::Claim::Ours(calls) => calls,
        instance::Claim::Theirs => {
            quit();
            return view().into_element();
        }
        instance::Claim::Stuck => {
            log::error!("618code: it runs already, and does not answer");
            quit();
            return view().into_element();
        }
    };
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
        Computer {
            editors: Arc::new(editors::Installed),
            shells: Arc::new(terminals::Installed),
            awake: Arc::new(awake::Installed),
            places: ledger::Places {
                home: std::env::home_dir(),
                data: data_dir(),
            },
        },
        calls,
    )
    .into_element()
}

/// The store, which draws the app in its theme, and a window for each that
/// `model` has. They share the store and nothing else. The app started at
/// `epoch`, in milliseconds of the system's clock.
fn root(
    model: model::Model,
    epoch: agent::Millis,
    reached: agents::Reached,
    computer: Computer,
    calls: instance::Calls,
) -> impl IntoElement {
    // Before any scroll view is drawn.
    ui::use_app_scrollbars();
    let store = store::Store::new(model, epoch, reached, computer, calls);
    provide_context(store);
    shell::tray(store);
    let windows = store.select(model::background::windows);
    each(
        windows,
        |window| *window,
        move |window, _| shell::window(store, window.get_untracked()),
    )
}
