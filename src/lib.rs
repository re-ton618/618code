//! 618code: drives several coding agents at once, in the 618 style, each of
//! them OMP or Pi ([`agents`]). One Rust UI, which `nsh run`, `nsh package`
//! and `cargo run` mount: `nsh.json`'s `"root"` names [`App`].

mod agent;
mod agents;
#[cfg(target_os = "android")]
mod android;
pub mod app;
mod awake;
mod cli;
mod clock;
#[allow(dead_code)] // Not all of the phone's app is joined yet.
mod device;
mod editors;
mod files;
mod format;
mod git;
mod instance;
mod kept;
mod ledger;
mod markdown;
mod model;
mod omp;
mod pi;
mod pictures;
mod plain;
mod programs;
mod readable;
#[allow(dead_code)] // Not all of the phone's app is joined yet.
mod remote;
mod search;
mod shell;
mod speed;
mod storage;
mod store;
mod terminals;
#[cfg(test)]
mod testing;
mod theme;
mod ui;
mod words;

use std::sync::Arc;

use nsh_core::element::desktop::quit;
use nsh_core::prelude::*;

/// What the app is called.
pub(crate) const TITLE: &str = "618code";

#[native_module("618code/native")]
fn native(registry: &mut Registry) {
    // The first of the app's own that the `main` of NSH calls. The tests have
    // arguments of their own.
    #[cfg(not(test))]
    cli::run_if_asked();
    #[cfg(target_os = "android")]
    android::log_panics();
    registry.register::<App>();
}

/// What the app has of the computer it runs on; the tests have stand-ins.
pub(crate) struct Computer {
    pub(crate) editors: Arc<dyn editors::Editors>,
    pub(crate) shells: Arc<dyn terminals::Shells>,
    pub(crate) awake: Arc<dyn awake::Awake>,
    /// Where the agents keep what they used.
    pub(crate) places: ledger::Places,
    /// What runs the line to the user's phones, or to the computer.
    pub(crate) carrier: Arc<dyn remote::link::Carrier>,
}

impl Computer {
    /// This one.
    fn installed() -> Self {
        Self {
            editors: Arc::new(editors::Installed),
            shells: Arc::new(terminals::Installed),
            awake: Arc::new(awake::Installed),
            places: ledger::Places {
                home: std::env::home_dir(),
                data: data_dir(),
            },
            carrier: Arc::new(remote::link::Iroh),
        }
    }
}

/// The app's root, as the last run left it. Where one runs on the same data
/// already, that one opens its window and this one ends, or is asked about
/// if the other hangs.
#[component]
pub fn App() -> impl IntoElement {
    if remote::Side::of_this_app() == remote::Side::Phone {
        return on_a_phone().into_element();
    }
    // Before anything is read: what the one before it keeps last is there
    // once that is gone.
    let Some(data) = data_dir() else {
        return begin(instance::Ours::unreached()).into_element();
    };
    match instance::claim(&data) {
        instance::Claim::Ours(ours) => begin(ours).into_element(),
        instance::Claim::Theirs => {
            quit();
            view().into_element()
        }
        instance::Claim::Stuck => {
            log::error!("618code: it runs already, and does not answer");
            let ours = stored(None);
            let taken = signal(false);
            let stuck = move || {
                shell::stuck(data.clone(), move |of| {
                    ours.replace(Some(of));
                    taken.set(true);
                })
            };
            when(taken, move || ours.replace(None).map(begin))
                .otherwise(stuck)
                .into_element()
        }
    }
}

/// The app on a phone: a copy of the one on the user's computer, as the last run
/// left it until that is there.
fn on_a_phone() -> impl IntoElement {
    let epoch = store::Store::epoch();
    let settings = storage::load_settings();
    let mut model = model::Model::new(settings, &storage::load_work(), epoch, None);
    // Both hear and speak at the computer only.
    (model.settings.voice.on, model.settings.capri.on) = (false, false);
    model.restore_computer(storage::load_computer(), storage::load_copy(), epoch);
    let calls = instance::Ours::unreached().calls;
    let reached = agents::Reached::installed();
    let store = provided(model, epoch, reached, Computer::installed(), calls);
    shell::phone::app(store)
}

/// The app, once its data is its own.
fn begin(ours: instance::Ours) -> impl IntoElement {
    if let Some(data) = data_dir() {
        omp::own::keep_in(&data);
        omp::power::see_to(awake::CAN);
        omp::titles::tidy(&data);
    }
    let layout = storage::load_layout();
    let epoch = store::Store::epoch();
    let mut model = model::Model::new(
        storage::load_settings(),
        &storage::load_work(),
        epoch,
        layout.as_ref(),
    );
    model.capri.talk = storage::load_talk(epoch);
    model.phones.paired = storage::load_phones();
    model.background.unreached = !ours.reached;
    root(
        model,
        epoch,
        agents::Reached::installed(),
        Computer::installed(),
        ours.calls,
    )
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
    let store = provided(model, epoch, reached, computer, calls);
    shell::tray(store);
    let windows = store.select(model::background::windows);
    each(
        windows,
        |window| *window,
        move |window, _| shell::window(store, window.get_untracked()),
    )
}

/// The store, for every view under the one this is called in.
fn provided(
    model: model::Model,
    epoch: agent::Millis,
    reached: agents::Reached,
    computer: Computer,
    calls: instance::Calls,
) -> store::Store {
    // Before any scroll view is drawn.
    ui::use_app_scrollbars();
    let store = store::Store::new(model, epoch, reached, computer, calls);
    provide_context(store);
    provide_context(shell::Beat::begin());
    store
}
